use crate::automation::actions::execute_action;
use crate::automation::models::*;
use crate::automation::variables::resolve_variables;
use rusqlite::{params, Connection};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tauri::Emitter;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

pub fn resolve_initial_context(
    automation_id: &str,
    run_id: &str,
    trigger_source: &str,
    trusted: bool,
    input: Option<String>,
    clipboard: Option<String>,
    selection: Option<String>,
    latest_download_path: Option<String>,
) -> AutomationRunContext {
    let now = chrono::Local::now();
    AutomationRunContext {
        automation_id: automation_id.to_string(),
        run_id: run_id.to_string(),
        trigger_source: trigger_source.to_string(),
        trusted,
        input,
        clipboard,
        selection,
        latest_download_path,
        date: now.format("%Y-%m-%d").to_string(),
        time: now.format("%H:%M:%S").to_string(),
        step_outputs: HashMap::new(),
    }
}

/// An interrupted process cannot have live tasks. Mark only unfinished work
/// failed on restart, never replay a partially executed workflow.
pub fn recover_interrupted_runs(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    let now = chrono::Utc::now().to_rfc3339();
    tx.execute(
        "UPDATE automation_run_steps SET status='Failed',finished_at=?1,
        error_message='Interrupted by restart' WHERE status='Running'
        AND run_id IN (SELECT id FROM automation_runs WHERE status='Running')",
        params![now],
    )?;
    tx.execute(
        "UPDATE automations SET last_run_status='Failed',last_run_at=?1
        WHERE id IN (SELECT automation_id FROM automation_runs WHERE status='Running')",
        params![now],
    )?;
    tx.execute(
        "UPDATE automation_runs SET status='Failed',finished_at=?1,
        duration_ms=CAST((julianday(?1)-julianday(started_at))*86400000 AS INTEGER),
        error_message='Interrupted by restart' WHERE status='Running'",
        params![now],
    )?;
    tx.commit()
}

pub fn create_run_record(
    conn: &Connection,
    automation_id: &str,
    run_id: &str,
    trigger_source: &str,
) -> Result<(), String> {
    let started_at = chrono::Utc::now().to_rfc3339();
    conn.execute(
        r#"INSERT INTO automation_runs (id, automation_id, trigger_source, status, started_at)
           VALUES (?1, ?2, ?3, 'Running', ?4)"#,
        params![run_id, automation_id, trigger_source, started_at],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn create_step_record(
    conn: &Connection,
    run_id: &str,
    action: &AutomationAction,
    action_index: i32,
    status: &str,
) -> Result<String, String> {
    let step_id = uuid::Uuid::new_v4().to_string();
    let started_at = chrono::Utc::now().to_rfc3339();
    // Persist the type only. Serialized actions contain commands, paths and text.
    let action_type_str = super::actions::action_type_name(&action.action_type);
    let inserted = conn.execute(
        r#"INSERT INTO automation_run_steps (id, run_id, action_id, action_index, action_type, status, started_at)
           SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7 WHERE EXISTS
           (SELECT 1 FROM automation_runs WHERE id=?2 AND status='Running')"#,
        params![step_id, run_id, action.id, action_index, action_type_str, status, started_at],
    )
    .map_err(|e| e.to_string())?;
    if inserted == 0 {
        return Err("Run is no longer active".into());
    }
    Ok(step_id)
}

pub fn update_step_record(
    conn: &Connection,
    step_id: &str,
    status: &str,
    duration_ms: Option<i64>,
    stdout: Option<&str>,
    stderr: Option<&str>,
    exit_code: Option<u32>,
    error_msg: Option<&str>,
) -> Result<(), String> {
    let finished_at = chrono::Utc::now().to_rfc3339();
    let result = exit_code.map(|code| serde_json::json!({"exitCode":code}).to_string());
    conn.execute(
        r#"UPDATE automation_run_steps
           SET status = ?1, finished_at = ?2, duration_ms = ?3, stdout = ?4, stderr = ?5, error_message = ?6, result_json = ?8
           WHERE id = ?7 AND status='Running'"#,
        params![status, finished_at, duration_ms, stdout, stderr, error_msg, step_id, result],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn finish_run_record(
    conn: &Connection,
    run_id: &str,
    status: &str,
    error_msg: Option<&str>,
) -> Result<bool, String> {
    let finished_at = chrono::Utc::now().to_rfc3339();
    let updated = conn
        .execute(
            r#"UPDATE automation_runs
           SET status = ?1,
               finished_at = ?2,
               duration_ms = CAST((julianday(?2) - julianday(started_at)) * 86400000 AS INTEGER),
               error_message = ?3
           WHERE id = ?4 AND status = 'Running'"#,
            params![status, finished_at, error_msg, run_id],
        )
        .map_err(|e| e.to_string())?;
    Ok(updated > 0)
}

pub fn cancel_run_record(conn: &Connection, run_id: &str) -> Result<bool, String> {
    let finished_at = chrono::Utc::now().to_rfc3339();
    let updated = conn
        .execute(
            r#"UPDATE automation_runs
           SET status = 'Cancelled',
               finished_at = ?1,
               duration_ms = CAST((julianday(?1) - julianday(started_at)) * 86400000 AS INTEGER),
               error_message = 'Run cancelled'
           WHERE id = ?2 AND status = 'Running'"#,
            params![finished_at, run_id],
        )
        .map_err(|e| e.to_string())?;
    if updated == 0 {
        return Ok(false);
    }
    conn.execute(
        r#"UPDATE automation_run_steps
           SET status = 'Cancelled', finished_at = ?1
           WHERE run_id = ?2 AND status = 'Running'"#,
        params![finished_at, run_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(true)
}

pub fn update_automation_last_run(
    conn: &Connection,
    automation_id: &str,
    status: &str,
) -> Result<(), String> {
    let now = chrono::Utc::now().to_rfc3339();
    conn.execute(
        r#"UPDATE automations SET last_run_at = ?1, last_run_status = ?2 WHERE id = ?3"#,
        params![now, status, automation_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub async fn execute_run(
    app_handle: tauri::AppHandle,
    db: Arc<Mutex<Connection>>,
    automation: Automation,
    context: AutomationRunContext,
    approved_apps: Option<crate::local_commands::AppRevisions>,
) {
    let automation_id = automation.id.clone();
    let run_id = context.run_id.clone();
    let mut current_context = context;
    let mut failed_steps = 0;
    let mut last_error = None;
    tracing::info!(
        target: "automation",
        automation_id = %automation_id,
        run_id = %run_id,
        trigger_source = %current_context.trigger_source,
        action_count = automation.actions.len(),
        trusted = current_context.trusted,
        "Starting automation run"
    );

    // Check every step before an unattended run can have any effects.
    let interactive = !matches!(
        current_context.trigger_source.as_str(),
        "schedule" | "command"
    );
    if !interactive {
        for (idx, action) in automation.actions.iter().enumerate() {
            let shell_commands = match super::preview::shell_variables(&action.action_type) {
                Ok(commands) => commands,
                Err(error) => {
                    block_run_at_step(
                        &app_handle,
                        &db,
                        &automation_id,
                        &run_id,
                        action,
                        idx,
                        &error,
                    );
                    return;
                }
            };
            if !shell_commands.is_empty()
                || super::actions::action_requires_confirmation(
                    &app_handle,
                    &action.action_type,
                    current_context.trusted,
                )
            {
                let error = if current_context.trigger_source == "schedule" {
                    "Scheduled workflow blocked: this step requires user confirmation"
                } else {
                    "Command workflow blocked: this step requires user confirmation"
                };
                block_run_at_step(
                    &app_handle,
                    &db,
                    &automation_id,
                    &run_id,
                    action,
                    idx,
                    error,
                );
                return;
            }
        }
    }

    for (idx, action) in automation.actions.iter().enumerate() {
        tracing::debug!(
            target: "automation",
            automation_id = %automation_id,
            run_id = %run_id,
            action_id = %action.id,
            action_index = idx,
            "Starting automation step"
        );
        let step_id = match db.lock() {
            Ok(conn) => create_step_record(&conn, &run_id, action, idx as i32, "Running").ok(),
            Err(_) => None,
        };

        if step_id.is_none() {
            if let Ok(conn) = db.lock() {
                if let Ok(true) =
                    finish_run_record(&conn, &run_id, "Failed", Some("Could not record step"))
                {
                    let _ = update_automation_last_run(&conn, &automation_id, "Failed");
                    emit_run_status(
                        &app_handle,
                        &automation_id,
                        &run_id,
                        RunStatus::Failed,
                        Some("Could not record step".into()),
                    );
                }
            }
            return;
        }
        let shell_commands = match super::preview::shell_variables(&action.action_type) {
            Ok(commands) => commands,
            Err(error) => {
                block_run_at_step(
                    &app_handle,
                    &db,
                    &automation_id,
                    &run_id,
                    action,
                    idx,
                    &error,
                );
                return;
            }
        };
        if !shell_commands.is_empty() {
            if !current_context.trusted || !interactive {
                let error = if !current_context.trusted {
                    "Workflow blocked: untrusted workflows cannot resolve shell variables"
                } else {
                    "Unattended workflow blocked: shell variables require confirmation"
                };
                block_run_at_step(
                    &app_handle,
                    &db,
                    &automation_id,
                    &run_id,
                    action,
                    idx,
                    error,
                );
                return;
            }
            if let Err(error) =
                super::actions::confirm_shell_variables(&app_handle, &shell_commands).await
            {
                block_run_at_step(
                    &app_handle,
                    &db,
                    &automation_id,
                    &run_id,
                    action,
                    idx,
                    &error,
                );
                return;
            }
        }
        let resolved_action = match resolve_action_fields(&action.action_type, &current_context)
            .await
        {
            Ok(resolved) => resolved,
            Err(error) => {
                failed_steps += 1;
                last_error = Some(error.clone());
                tracing::warn!(
                    target: "automation",
                    automation_id = %automation_id,
                    run_id = %run_id,
                    action_id = %action.id,
                    "Failed to resolve automation action fields"
                );
                if let Some(step_id) = &step_id {
                    if let Ok(conn) = db.lock() {
                        let _ = update_step_record(
                            &conn,
                            step_id,
                            "Failed",
                            None,
                            None,
                            None,
                            None,
                            Some(&error),
                        );
                    }
                }
                match &automation.failure_policy {
                    FailurePolicy::Continue => continue,
                    FailurePolicy::Ask => {
                        if interactive
                            && should_continue_after_failure(
                                &app_handle,
                                &automation.name,
                                &action.id,
                                &error,
                            )
                            .await
                        {
                            continue;
                        }
                    }
                    FailurePolicy::Stop => {}
                }

                let mut transitioned = false;
                if let Ok(conn) = db.lock() {
                    if let Ok(true) = finish_run_record(&conn, &run_id, "Failed", Some(&error)) {
                        let _ = update_automation_last_run(&conn, &automation_id, "Failed");
                        transitioned = true;
                    }
                }
                if transitioned {
                    tracing::info!(
                        target: "automation",
                        automation_id = %automation_id,
                        run_id = %run_id,
                        action_id = %action.id,
                        "Automation run failed during action resolution"
                    );
                    emit_run_status(
                        &app_handle,
                        &automation_id,
                        &run_id,
                        RunStatus::Failed,
                        Some(error.clone()),
                    );
                }
                return;
            }
        };

        // Cancellation can race an asynchronous variable lookup. Do not execute
        // the next step if the terminal record has already been committed.
        let active = db
            .lock()
            .ok()
            .and_then(|conn| {
                conn.query_row(
                    "SELECT status='Running' FROM automation_runs WHERE id=?1",
                    params![run_id],
                    |row| row.get::<_, bool>(0),
                )
                .ok()
            })
            .unwrap_or(false);
        if !active {
            return;
        }
        let result = execute_action(
            &app_handle,
            &action.action_type,
            &resolved_action,
            current_context.trusted,
            interactive,
            approved_apps.as_ref(),
        )
        .await;

        if let Some(error) = action_failure(&result) {
            failed_steps += 1;
            last_error = Some(error.clone());
            tracing::warn!(
                target: "automation",
                automation_id = %automation_id,
                run_id = %run_id,
                action_id = %action.id,
                "Automation step failed"
            );
            if let Some(step_id) = &step_id {
                if let Ok(conn) = db.lock() {
                    let output = result.as_ref().ok();
                    let _ = update_step_record(
                        &conn,
                        step_id,
                        "Failed",
                        output.and_then(|out| out.duration_ms.map(|duration| duration as i64)),
                        output.and_then(|out| out.stdout.as_deref()),
                        output.and_then(|out| out.stderr.as_deref()),
                        output.and_then(|out| out.exit_code),
                        Some(&error),
                    );
                }
            }

            if is_confirmation_failure(&error) {
                finish_blocked_run(&app_handle, &db, &automation_id, &run_id, &error);
                return;
            }

            match &automation.failure_policy {
                FailurePolicy::Continue => continue,
                FailurePolicy::Ask => {
                    if interactive
                        && should_continue_after_failure(
                            &app_handle,
                            &automation.name,
                            &action.id,
                            &error,
                        )
                        .await
                    {
                        continue;
                    }
                }
                FailurePolicy::Stop => {}
            }

            let mut transitioned = false;
            if let Ok(conn) = db.lock() {
                if let Ok(true) = finish_run_record(&conn, &run_id, "Failed", Some(&error)) {
                    let _ = update_automation_last_run(&conn, &automation_id, "Failed");
                    transitioned = true;
                }
            }
            if transitioned {
                emit_run_status(
                    &app_handle,
                    &automation_id,
                    &run_id,
                    RunStatus::Failed,
                    Some(error),
                );
            }
            return;
        }

        if let Ok(output) = &result {
            tracing::debug!(
                target: "automation",
                automation_id = %automation_id,
                run_id = %run_id,
                action_id = %action.id,
                duration_ms = output.duration_ms.unwrap_or_default(),
                stdout_len = output.stdout.as_ref().map(|s| s.len()).unwrap_or(0),
                stderr_len = output.stderr.as_ref().map(|s| s.len()).unwrap_or(0),
                "Automation step completed"
            );
            current_context
                .step_outputs
                .insert(action.id.clone(), output.clone());
            if let Some(step_id) = &step_id {
                if let Ok(conn) = db.lock() {
                    let _ = update_step_record(
                        &conn,
                        step_id,
                        "Succeeded",
                        output.duration_ms.map(|d| d as i64),
                        output.stdout.as_deref(),
                        output.stderr.as_deref(),
                        output.exit_code,
                        None,
                    );
                }
            }
        }
    }

    let (status, status_text) = if failed_steps > 0 {
        (RunStatus::Failed, "Failed")
    } else {
        (RunStatus::Succeeded, "Succeeded")
    };
    if let Ok(conn) = db.lock() {
        if let Ok(true) = finish_run_record(&conn, &run_id, status_text, last_error.as_deref()) {
            let _ = update_automation_last_run(&conn, &automation_id, status_text);
            tracing::info!(
                target: "automation",
                automation_id = %automation_id,
                run_id = %run_id,
                failed_steps,
                "Automation run completed"
            );
            emit_run_status(&app_handle, &automation_id, &run_id, status, last_error);
        }
    }
}

fn action_failure(result: &Result<StepOutput, String>) -> Option<String> {
    match result {
        Err(error) => Some(error.clone()),
        Ok(output) => output
            .exit_code
            .filter(|code| *code != 0)
            .map(|code| format!("Action exited with code {}", code)),
    }
}

fn is_confirmation_failure(error: &str) -> bool {
    error.starts_with("Confirmation declined")
        || error.starts_with("Confirmation prompt failed")
        || error.starts_with("Confirmation required")
}

fn block_run_at_step(
    app_handle: &tauri::AppHandle,
    db: &Arc<Mutex<Connection>>,
    automation_id: &str,
    run_id: &str,
    action: &AutomationAction,
    action_index: usize,
    error: &str,
) {
    if let Ok(conn) = db.lock() {
        let running_step = conn
            .query_row(
                "SELECT id FROM automation_run_steps WHERE run_id=?1 AND action_id=?2 AND status='Running' ORDER BY action_index DESC LIMIT 1",
                params![run_id, action.id],
                |row| row.get::<_, String>(0),
            )
            .ok();
        let step_id = running_step.or_else(|| {
            create_step_record(&conn, run_id, action, action_index as i32, "Running").ok()
        });
        if let Some(step_id) = step_id {
            let _ = update_step_record(
                &conn,
                &step_id,
                "Failed",
                None,
                None,
                None,
                None,
                Some(error),
            );
        }
        if finish_run_record(&conn, run_id, "Failed", Some(error)).unwrap_or(false) {
            let _ = update_automation_last_run(&conn, automation_id, "Failed");
            emit_run_status(
                app_handle,
                automation_id,
                run_id,
                RunStatus::Failed,
                Some(error.to_string()),
            );
        }
    }
}

fn finish_blocked_run(
    app_handle: &tauri::AppHandle,
    db: &Arc<Mutex<Connection>>,
    automation_id: &str,
    run_id: &str,
    error: &str,
) {
    if let Ok(conn) = db.lock() {
        if finish_run_record(&conn, run_id, "Failed", Some(error)).unwrap_or(false) {
            let _ = update_automation_last_run(&conn, automation_id, "Failed");
            emit_run_status(
                app_handle,
                automation_id,
                run_id,
                RunStatus::Failed,
                Some(error.to_string()),
            );
        }
    }
}

async fn should_continue_after_failure(
    app_handle: &tauri::AppHandle,
    automation_name: &str,
    action_id: &str,
    error: &str,
) -> bool {
    let app = app_handle.clone();
    let automation_name = automation_name.to_string();
    let action_id = action_id.to_string();
    let error_preview = if error.chars().count() > 220 {
        let shortened: String = error.chars().take(220).collect();
        format!("{}\n…", shortened)
    } else {
        error.to_string()
    };

    match tokio::task::spawn_blocking(move || {
        app.dialog()
            .message(format!(
                "Automation \"{}\" failed at step \"{}\".\n\n{}\n\nContinue with remaining steps?",
                automation_name, action_id, error_preview
            ))
            .title("Automation Step Failed")
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom(
                "Continue".to_string(),
                "Stop".to_string(),
            ))
            .blocking_show()
    })
    .await
    {
        Ok(choice) => choice,
        Err(error) => {
            tracing::error!(error = %error, "Failed to show continue-after-failure dialog");
            false
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct AutomationRunStatusEvent {
    automation_id: String,
    run_id: String,
    status: RunStatus,
    error_message: Option<String>,
}

fn emit_run_status(
    app_handle: &tauri::AppHandle,
    automation_id: &str,
    run_id: &str,
    status: RunStatus,
    error_message: Option<String>,
) {
    tracing::debug!(
        target: "automation",
        automation_id = %automation_id,
        run_id = %run_id,
        status = ?status,
        has_error = error_message.is_some(),
        "Emitting automation run status"
    );
    let _ = app_handle.emit(
        "automation-run-updated",
        AutomationRunStatusEvent {
            automation_id: automation_id.to_string(),
            run_id: run_id.to_string(),
            status,
            error_message,
        },
    );
}

pub async fn resolve_action_fields(
    action: &ActionType,
    context: &AutomationRunContext,
) -> Result<ActionType, String> {
    match action {
        ActionType::Shell {
            command,
            cwd,
            timeout_ms,
            confirm_before_run,
        } => Ok(ActionType::Shell {
            command: resolve_variables(command, context).await?,
            cwd: match cwd.as_ref() {
                Some(value) => Some(resolve_variables(value, context).await?),
                None => None,
            },
            timeout_ms: *timeout_ms,
            confirm_before_run: *confirm_before_run,
        }),
        ActionType::TypeText { text } => Ok(ActionType::TypeText {
            text: resolve_variables(text, context).await?,
        }),
        ActionType::ClipboardSet { text } => Ok(ActionType::ClipboardSet {
            text: resolve_variables(text, context).await?,
        }),
        ActionType::ClipboardAppend { text } => Ok(ActionType::ClipboardAppend {
            text: resolve_variables(text, context).await?,
        }),
        ActionType::Hud { title } => Ok(ActionType::Hud {
            title: resolve_variables(title, context).await?,
        }),
        ActionType::Open {
            target,
            target_type,
        } => Ok(ActionType::Open {
            target: resolve_variables(target, context).await?,
            target_type: target_type.clone(),
        }),
        ActionType::FlareCommand { command_id, args } => Ok(ActionType::FlareCommand {
            command_id: command_id.clone(),
            args: match args.as_ref() {
                Some(values) => {
                    let mut resolved = std::collections::HashMap::with_capacity(values.len());
                    for (key, value) in values {
                        let value = match value {
                            serde_json::Value::String(text) => {
                                serde_json::Value::String(resolve_variables(text, context).await?)
                            }
                            other => other.clone(),
                        };
                        resolved.insert(key.clone(), value);
                    }
                    Some(resolved)
                }
                None => None,
            },
        }),
        other => Ok(other.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nonzero_exit_is_a_failed_step() {
        let output = StepOutput {
            stdout: Some("before failure".into()),
            stderr: Some("problem".into()),
            exit_code: Some(7),
            duration_ms: Some(5),
        };
        assert_eq!(
            action_failure(&Ok(output)),
            Some("Action exited with code 7".into())
        );
    }

    #[test]
    fn zero_exit_is_a_successful_step() {
        let output = StepOutput {
            stdout: None,
            stderr: None,
            exit_code: Some(0),
            duration_ms: None,
        };
        assert_eq!(action_failure(&Ok(output)), None);
    }

    #[test]
    fn confirmation_declines_and_prompt_errors_are_terminal() {
        assert!(is_confirmation_failure(
            "Confirmation declined; workflow blocked"
        ));
        assert!(is_confirmation_failure(
            "Confirmation prompt failed; workflow blocked"
        ));
        assert!(!is_confirmation_failure("shell command exited with code 7"));
    }

    #[test]
    fn cancellation_cannot_be_overwritten_by_completion() {
        let conn = Connection::open_in_memory().expect("open database");
        conn.execute_batch(
            "CREATE TABLE automation_runs (id TEXT PRIMARY KEY, status TEXT, started_at TEXT, finished_at TEXT, duration_ms INTEGER, error_message TEXT);
             CREATE TABLE automation_run_steps (id TEXT PRIMARY KEY, run_id TEXT, status TEXT, finished_at TEXT);
             INSERT INTO automation_runs (id, status, started_at) VALUES ('run-1', 'Running', '2026-05-17T10:00:00Z');
             INSERT INTO automation_run_steps (id, run_id, status) VALUES ('step-1', 'run-1', 'Running');",
        )
        .expect("create run");

        assert!(cancel_run_record(&conn, "run-1").expect("cancel"));
        assert!(!finish_run_record(&conn, "run-1", "Succeeded", None).expect("finish"));
        assert!(!cancel_run_record(&conn, "run-1").expect("cancel again"));

        let status: String = conn
            .query_row(
                "SELECT status FROM automation_runs WHERE id = 'run-1'",
                [],
                |row| row.get(0),
            )
            .expect("run status");
        assert_eq!(status, "Cancelled");
    }
}
