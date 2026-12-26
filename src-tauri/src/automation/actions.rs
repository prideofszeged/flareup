use crate::automation::models::*;
use crate::downloads;
use crate::local_commands::AppRevisions;
use crate::process_management::{self, KillSignal};
use crate::settings::SettingsManager;
use crate::snippets::input_manager::InputManager;
use crate::window_management::{self, SnapPosition};
use enigo::{Direction, Enigo, Key as EnigoKey, Keyboard};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;
use tauri::{Emitter, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_opener::{open_path, open_url};

pub async fn execute_action(
    app_handle: &tauri::AppHandle,
    action: &ActionType,
    approved_apps: Option<&AppRevisions>,
) -> Result<StepOutput, String> {
    let runtime = automation_runtime_settings(app_handle);
    tracing::debug!(
        target: "automation",
        action_type = %action_type_name(action),
        "Executing automation action"
    );
    match action {
        ActionType::TypeText { text } => execute_type_text(app_handle, text).await,
        ActionType::KeyCombo { keys } => execute_key_combo(keys).await,
        ActionType::Delay { milliseconds } => execute_delay(*milliseconds).await,
        ActionType::Shell {
            command,
            cwd,
            timeout_ms,
            confirm_before_run,
        } => {
            execute_shell(
                app_handle,
                command,
                cwd.as_deref(),
                effective_shell_timeout(
                    *timeout_ms,
                    runtime.default_shell_timeout_ms,
                    runtime.max_shell_timeout_ms,
                ),
                *confirm_before_run || runtime.confirm_shell_actions_by_default,
            )
            .await
        }
        ActionType::Open {
            target,
            target_type,
        } => {
            execute_open(
                app_handle,
                target,
                target_type,
                runtime.confirm_process_actions_by_default,
                approved_apps,
            )
            .await
        }
        ActionType::ClipboardSet { text } => execute_clipboard_set(text).await,
        ActionType::ClipboardAppend { text } => execute_clipboard_append(text).await,
        ActionType::Hud { title } => execute_hud(app_handle, title).await,
        ActionType::FlareCommand { command_id, args } => {
            execute_flare_command(app_handle, command_id, args.as_ref()).await
        }
        ActionType::Window { command } => execute_window_command(command).await,
        ActionType::Process { command } => {
            execute_process_command(
                app_handle,
                command,
                runtime.confirm_process_actions_by_default,
            )
            .await
        }
    }
}

async fn execute_type_text(
    app_handle: &tauri::AppHandle,
    text: &str,
) -> Result<StepOutput, String> {
    let start = Instant::now();
    let input_manager = app_handle.state::<Arc<dyn InputManager>>().inner().clone();

    input_manager
        .inject_text(text)
        .map_err(|e| format!("Failed to inject text: {}", e))?;

    Ok(StepOutput {
        stdout: Some(format!("Typed {} characters", text.chars().count())),
        stderr: None,
        exit_code: Some(0),
        duration_ms: Some(start.elapsed().as_millis() as u64),
    })
}

async fn execute_key_combo(keys: &[String]) -> Result<StepOutput, String> {
    if keys.is_empty() {
        return Err("KeyCombo requires at least one key".to_string());
    }

    let start = Instant::now();
    let mut enigo = Enigo::new(&enigo::Settings::default())
        .map_err(|e| format!("Failed to initialize keyboard injection: {}", e))?;

    let mut modifiers = Vec::new();
    let main_key = keys.last().cloned().unwrap_or_default();

    for key in &keys[..keys.len().saturating_sub(1)] {
        let parsed =
            parse_enigo_key(key).ok_or_else(|| format!("Unsupported modifier key '{}'", key))?;
        modifiers.push(parsed);
    }

    let final_key =
        parse_enigo_key(&main_key).ok_or_else(|| format!("Unsupported key '{}'", main_key))?;

    for modifier in &modifiers {
        enigo
            .key(modifier.clone(), Direction::Press)
            .map_err(|e| format!("Failed to press modifier: {}", e))?;
    }

    let click_result = enigo
        .key(final_key, Direction::Click)
        .map_err(|e| format!("Failed to send key combo: {}", e));

    for modifier in modifiers.iter().rev() {
        let _ = enigo.key(modifier.clone(), Direction::Release);
    }

    click_result?;

    Ok(StepOutput {
        stdout: Some(format!("Sent key combo {}", keys.join("+"))),
        stderr: None,
        exit_code: Some(0),
        duration_ms: Some(start.elapsed().as_millis() as u64),
    })
}

async fn execute_delay(milliseconds: u32) -> Result<StepOutput, String> {
    let start = Instant::now();
    tokio::time::sleep(tokio::time::Duration::from_millis(milliseconds as u64)).await;
    Ok(StepOutput {
        stdout: None,
        stderr: None,
        exit_code: Some(0),
        duration_ms: Some(start.elapsed().as_millis() as u64),
    })
}

pub async fn execute_shell(
    app_handle: &tauri::AppHandle,
    command: &str,
    cwd: Option<&str>,
    timeout_ms: u32,
    confirm_before_run: bool,
) -> Result<StepOutput, String> {
    tracing::debug!(
        target: "automation",
        timeout_ms,
        cwd = ?cwd,
        confirm_before_run,
        command_preview = %preview_text(command, 220),
        "Starting shell automation action"
    );
    if confirm_before_run {
        let confirmed = confirm_shell_command(app_handle, command).await?;
        if !confirmed {
            tracing::info!(
                target: "automation",
                command_preview = %preview_text(command, 220),
                "Shell automation action cancelled by user"
            );
            return Err("Shell command cancelled by user".to_string());
        }
    }

    let start = Instant::now();
    let mut cmd = tokio::process::Command::new("bash");
    cmd.arg("-lc");
    cmd.arg(command);
    cmd.kill_on_drop(true);

    if let Some(cwd_path) = cwd {
        if !Path::new(cwd_path).exists() {
            return Err(format!("Working directory does not exist: {}", cwd_path));
        }
        cmd.current_dir(cwd_path);
    }

    let timeout = tokio::time::Duration::from_millis(timeout_ms as u64);
    let output = tokio::time::timeout(timeout, cmd.output()).await;

    match output {
        Ok(Ok(out)) => {
            let duration_ms = start.elapsed().as_millis() as u64;
            let stdout = truncate_64k(String::from_utf8_lossy(&out.stdout).to_string());
            let stderr = truncate_64k(String::from_utf8_lossy(&out.stderr).to_string());
            let exit_code = out.status.code().unwrap_or(1);
            tracing::debug!(
                target: "automation",
                duration_ms,
                exit_code,
                stdout_len = stdout.len(),
                stderr_len = stderr.len(),
                "Shell automation action completed"
            );
            Ok(StepOutput {
                stdout: Some(stdout),
                stderr: Some(stderr),
                exit_code: Some(exit_code as u32),
                duration_ms: Some(duration_ms),
            })
        }
        Ok(Err(e)) => {
            tracing::error!(
                target: "automation",
                error = %e,
                "Shell automation action failed to start"
            );
            Err(format!("Failed to execute command: {}", e))
        }
        Err(_) => {
            tracing::warn!(
                target: "automation",
                timeout_ms,
                command_preview = %preview_text(command, 220),
                "Shell automation action timed out"
            );
            Err("Shell command timed out".to_string())
        }
    }
}

async fn confirm_shell_command(
    app_handle: &tauri::AppHandle,
    command: &str,
) -> Result<bool, String> {
    let app = app_handle.clone();
    let preview = if command.chars().count() > 220 {
        let shortened: String = command.chars().take(220).collect();
        format!("{}\n…", shortened)
    } else {
        command.to_string()
    };

    tokio::task::spawn_blocking(move || {
        app.dialog()
            .message(format!(
                "This automation is about to run a risky shell command:\n\n{}\n\nRun it?",
                preview
            ))
            .title("Confirm Shell Command")
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom(
                "Run".to_string(),
                "Cancel".to_string(),
            ))
            .blocking_show()
    })
    .await
    .map_err(|e| format!("Failed to show shell confirmation dialog: {}", e))
}

async fn execute_open(
    app_handle: &tauri::AppHandle,
    target: &str,
    target_type: &TargetType,
    confirm_app_launches: bool,
    approved_apps: Option<&AppRevisions>,
) -> Result<StepOutput, String> {
    let start = Instant::now();
    tracing::debug!(
        target: "automation",
        target = %target,
        target_type = %target_type_name(target_type),
        confirm_app_launches,
        "Starting open automation action"
    );
    match target_type {
        TargetType::Url => open_url(target, None::<String>).map_err(|e| e.to_string())?,
        TargetType::File | TargetType::Folder => {
            open_path(target, None::<String>).map_err(|e| e.to_string())?
        }
        TargetType::App => {
            if confirm_app_launches && !confirm_app_launch(app_handle, target).await? {
                tracing::info!(
                    target: "automation",
                    target = %target,
                    "App launch automation action cancelled by user"
                );
                return Err("App launch cancelled by user".to_string());
            }
            if let Some(apps) = approved_apps {
                let revision = apps
                    .get(target)
                    .ok_or("App is not part of this approval")?
                    .clone();
                let id = target.to_owned();
                tokio::task::spawn_blocking(move || {
                    crate::desktop::DesktopFileManager::launch_approved(&id, &revision)
                })
                .await
                .map_err(|e| e.to_string())??;
            } else if target.starts_with("desktop:") {
                crate::launch_app(target.into(), None).await?;
            } else {
                // Existing workflows may name a literal executable without a desktop entry.
                std::process::Command::new(target)
                    .spawn()
                    .map_err(|e| format!("Failed to launch app '{}': {}", target, e))?;
            }
        }
    }

    tracing::debug!(
        target: "automation",
        target = %target,
        target_type = %target_type_name(target_type),
        duration_ms = start.elapsed().as_millis() as u64,
        "Open automation action completed"
    );

    Ok(StepOutput {
        stdout: Some(format!("Opened {}", target)),
        stderr: None,
        exit_code: Some(0),
        duration_ms: Some(start.elapsed().as_millis() as u64),
    })
}

async fn confirm_app_launch(app_handle: &tauri::AppHandle, target: &str) -> Result<bool, String> {
    let app = app_handle.clone();
    let preview = if target.chars().count() > 220 {
        let shortened: String = target.chars().take(220).collect();
        format!("{}\n…", shortened)
    } else {
        target.to_string()
    };

    tokio::task::spawn_blocking(move || {
        app.dialog()
            .message(format!(
                "This automation is about to launch an application:\n\n{}\n\nRun it?",
                preview
            ))
            .title("Confirm App Launch")
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom(
                "Launch".to_string(),
                "Cancel".to_string(),
            ))
            .blocking_show()
    })
    .await
    .map_err(|e| format!("Failed to show app launch confirmation dialog: {}", e))
}

async fn execute_clipboard_set(text: &str) -> Result<StepOutput, String> {
    let start = Instant::now();
    tracing::debug!(
        target: "automation",
        text_len = text.len(),
        "Setting clipboard from automation"
    );
    let mut clip = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    clip.set_text(text).map_err(|e| e.to_string())?;
    Ok(StepOutput {
        stdout: Some(format!("Set clipboard: {} chars", text.len())),
        stderr: None,
        exit_code: Some(0),
        duration_ms: Some(start.elapsed().as_millis() as u64),
    })
}

async fn execute_clipboard_append(text: &str) -> Result<StepOutput, String> {
    let start = Instant::now();
    tracing::debug!(
        target: "automation",
        text_len = text.len(),
        "Appending clipboard from automation"
    );
    let mut clip = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    let current = clip.get_text().unwrap_or_default();
    let combined = format!("{}{}", current, text);
    clip.set_text(&combined).map_err(|e| e.to_string())?;
    Ok(StepOutput {
        stdout: Some(format!(
            "Appended to clipboard: {} chars total",
            combined.len()
        )),
        stderr: None,
        exit_code: Some(0),
        duration_ms: Some(start.elapsed().as_millis() as u64),
    })
}

async fn execute_hud(app_handle: &tauri::AppHandle, title: &str) -> Result<StepOutput, String> {
    let start = Instant::now();
    tracing::debug!(target: "automation", title = %title, "Showing automation HUD");
    show_hud_window(app_handle, title.to_string())?;

    Ok(StepOutput {
        stdout: Some(format!("HUD: {}", title)),
        stderr: None,
        exit_code: Some(0),
        duration_ms: Some(start.elapsed().as_millis() as u64),
    })
}

fn show_hud_window(app_handle: &tauri::AppHandle, title: String) -> Result<(), String> {
    let app = app_handle.clone();
    let (tx, rx) = std::sync::mpsc::channel();

    app_handle
        .run_on_main_thread(move || {
            let result: Result<(), String> = (|| {
                let hud_window = match app.get_webview_window("hud") {
                    Some(window) => window,
                    None => tauri::WebviewWindowBuilder::new(
                        &app,
                        "hud",
                        tauri::WebviewUrl::App("/hud".into()),
                    )
                    .decorations(false)
                    .transparent(true)
                    .always_on_top(true)
                    .skip_taskbar(true)
                    .center()
                    .min_inner_size(300.0, 80.0)
                    .max_inner_size(300.0, 80.0)
                    .inner_size(300.0, 80.0)
                    .build()
                    .map_err(|e| e.to_string())?,
                };

                hud_window.show().map_err(|e| e.to_string())?;
                hud_window
                    .emit("hud-message", &title)
                    .map_err(|e| e.to_string())?;
                hud_window
                    .set_ignore_cursor_events(true)
                    .map_err(|e| e.to_string())?;
                Ok(())
            })();
            let _ = tx.send(result);
        })
        .map_err(|e| format!("Failed to schedule HUD display on main thread: {}", e))?;

    rx.recv()
        .map_err(|e| format!("Failed to receive HUD display result: {}", e))??;

    let app_for_hide = app_handle.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let app_for_hide_clone = app_for_hide.clone();
        let _ = app_for_hide.run_on_main_thread(move || {
            if let Some(window) = app_for_hide_clone.get_webview_window("hud") {
                let _ = window.hide();
            }
        });
    });

    Ok(())
}

async fn execute_window_command(command: &WindowCommand) -> Result<StepOutput, String> {
    let start = Instant::now();
    tracing::debug!(
        target: "automation",
        command = ?command,
        "Executing automation window command"
    );
    match command {
        WindowCommand::SnapActiveWindow => {
            window_management::snap_active_window(SnapPosition::AlmostMaximize).await?
        }
    }

    Ok(StepOutput {
        stdout: Some("Window command completed".to_string()),
        stderr: None,
        exit_code: Some(0),
        duration_ms: Some(start.elapsed().as_millis() as u64),
    })
}

async fn execute_process_command(
    app_handle: &tauri::AppHandle,
    command: &ProcessCommand,
    confirm_before_run: bool,
) -> Result<StepOutput, String> {
    let start = Instant::now();
    tracing::debug!(
        target: "automation",
        command = ?command,
        confirm_before_run,
        "Executing automation process command"
    );
    if confirm_before_run {
        let confirmation = match command {
            ProcessCommand::KillProcessByPid { pid } => {
                format!("Kill process with PID {}?", pid)
            }
            ProcessCommand::KillProcessOnPort { port } => {
                format!("Kill process currently using port {}?", port)
            }
        };

        let app = app_handle.clone();
        let proceed = tokio::task::spawn_blocking(move || {
            app.dialog()
                .message(confirmation)
                .title("Confirm Process Action")
                .kind(MessageDialogKind::Warning)
                .buttons(MessageDialogButtons::OkCancelCustom(
                    "Kill".to_string(),
                    "Cancel".to_string(),
                ))
                .blocking_show()
        })
        .await
        .map_err(|e| format!("Failed to show process confirmation dialog: {}", e))?;
        if !proceed {
            tracing::info!(
                target: "automation",
                command = ?command,
                "Process automation action cancelled by user"
            );
            return Err("Process action cancelled by user".to_string());
        }
    }

    match command {
        ProcessCommand::KillProcessByPid { pid } => {
            process_management::process_kill(*pid, KillSignal::Soft).await?
        }
        ProcessCommand::KillProcessOnPort { port } => {
            process_management::port_kill_process(*port as u16, KillSignal::Soft).await?
        }
    }

    Ok(StepOutput {
        stdout: Some("Process command completed".to_string()),
        stderr: None,
        exit_code: Some(0),
        duration_ms: Some(start.elapsed().as_millis() as u64),
    })
}

#[derive(Debug, Clone, Copy)]
struct AutomationRuntimeSettings {
    default_shell_timeout_ms: u32,
    max_shell_timeout_ms: u32,
    confirm_shell_actions_by_default: bool,
    confirm_process_actions_by_default: bool,
}

fn automation_runtime_settings(app_handle: &tauri::AppHandle) -> AutomationRuntimeSettings {
    if let Some(manager) = app_handle.try_state::<SettingsManager>() {
        if let Ok(settings) = manager.get_settings() {
            return AutomationRuntimeSettings {
                default_shell_timeout_ms: settings.automation_default_shell_timeout_ms.max(1)
                    as u32,
                max_shell_timeout_ms: settings.automation_max_shell_timeout_ms.max(1) as u32,
                confirm_shell_actions_by_default: settings.automation_confirm_shell_by_default,
                confirm_process_actions_by_default: settings.automation_confirm_process_by_default,
            };
        }
    }

    AutomationRuntimeSettings {
        default_shell_timeout_ms: 30_000,
        max_shell_timeout_ms: 600_000,
        confirm_shell_actions_by_default: true,
        confirm_process_actions_by_default: true,
    }
}

fn effective_shell_timeout(
    action_timeout_ms: u32,
    default_timeout_ms: u32,
    max_timeout_ms: u32,
) -> u32 {
    let base = if action_timeout_ms == 0 {
        default_timeout_ms
    } else {
        action_timeout_ms
    };
    base.min(max_timeout_ms.max(1)).max(1)
}

async fn execute_flare_command(
    app_handle: &tauri::AppHandle,
    command_id: &str,
    _args: Option<&std::collections::HashMap<String, serde_json::Value>>,
) -> Result<StepOutput, String> {
    let start = Instant::now();
    tracing::debug!(
        target: "automation",
        command_id = %command_id,
        "Executing nested Flare command from automation"
    );
    match command_id {
        "builtin:open-latest-download" => {
            let latest = downloads::downloads_get_latest()?;
            let item = latest.ok_or_else(|| "No downloads found".to_string())?;
            downloads::downloads_open_file(item.path.clone())?;
        }
        "builtin:copy-latest-download" => {
            let path = downloads::downloads_copy_latest()?;
            let mut clip = arboard::Clipboard::new().map_err(|e| e.to_string())?;
            clip.set_text(path).map_err(|e| e.to_string())?;
        }
        "builtin:snap-left"
        | "builtin:snap-right"
        | "builtin:snap-top"
        | "builtin:snap-bottom"
        | "builtin:snap-top-left"
        | "builtin:snap-top-right"
        | "builtin:snap-bottom-left"
        | "builtin:snap-bottom-right"
        | "builtin:center-window"
        | "builtin:maximize-window"
        | "builtin:almost-maximize" => {
            let window = app_handle
                .get_webview_window("main")
                .ok_or_else(|| "Main window not found".to_string())?;
            window
                .emit("execute-command", command_id.to_string())
                .map_err(|e| format!("Failed to dispatch flare command '{}': {}", command_id, e))?;
        }
        _ => return Err(format!("Unsupported flare command: {}", command_id)),
    }

    Ok(StepOutput {
        stdout: Some(format!("Flare command: {}", command_id)),
        stderr: None,
        exit_code: Some(0),
        duration_ms: Some(start.elapsed().as_millis() as u64),
    })
}

fn truncate_64k(s: String) -> String {
    const MAX_BYTES: usize = 65_536;

    if s.len() <= MAX_BYTES {
        return s;
    }

    let truncate_at = s
        .char_indices()
        .map(|(index, _)| index)
        .take_while(|index| *index <= MAX_BYTES)
        .last()
        .unwrap_or(0);

    s[..truncate_at].to_string()
}

pub(super) fn action_type_name(action: &ActionType) -> &'static str {
    match action {
        ActionType::TypeText { .. } => "typeText",
        ActionType::KeyCombo { .. } => "keyCombo",
        ActionType::Delay { .. } => "delay",
        ActionType::Shell { .. } => "shell",
        ActionType::Open { .. } => "open",
        ActionType::ClipboardSet { .. } => "clipboardSet",
        ActionType::ClipboardAppend { .. } => "clipboardAppend",
        ActionType::Hud { .. } => "hud",
        ActionType::FlareCommand { .. } => "flareCommand",
        ActionType::Window { .. } => "window",
        ActionType::Process { .. } => "process",
    }
}

fn target_type_name(target_type: &TargetType) -> &'static str {
    match target_type {
        TargetType::Url => "url",
        TargetType::File => "file",
        TargetType::Folder => "folder",
        TargetType::App => "app",
    }
}

fn preview_text(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }

    let shortened: String = text.chars().take(max_chars).collect();
    format!("{}\n…", shortened)
}

#[cfg(test)]
mod tests {
    use super::truncate_64k;

    #[test]
    fn truncate_64k_preserves_utf8_boundaries() {
        let value = "a".repeat(65_535) + "étail";
        let truncated = truncate_64k(value);
        assert!(truncated.is_char_boundary(truncated.len()));
        assert_eq!(truncated.len(), 65_535);
    }
}

fn parse_enigo_key(key: &str) -> Option<EnigoKey> {
    match key {
        "Ctrl" | "Control" => Some(EnigoKey::Control),
        "Alt" => Some(EnigoKey::Alt),
        "Shift" => Some(EnigoKey::Shift),
        "Super" | "Meta" | "Cmd" | "Command" => Some(EnigoKey::Meta),
        "Enter" => Some(EnigoKey::Return),
        "Tab" => Some(EnigoKey::Tab),
        "Escape" => Some(EnigoKey::Escape),
        "Space" => Some(EnigoKey::Space),
        "Backspace" => Some(EnigoKey::Backspace),
        "ArrowLeft" | "Left" => Some(EnigoKey::LeftArrow),
        "ArrowRight" | "Right" => Some(EnigoKey::RightArrow),
        "ArrowUp" | "Up" => Some(EnigoKey::UpArrow),
        "ArrowDown" | "Down" => Some(EnigoKey::DownArrow),
        value if value.starts_with("Key") && value.len() == 4 => {
            value.chars().nth(3).map(EnigoKey::Unicode)
        }
        value if value.starts_with("Digit") && value.len() == 6 => {
            value.chars().nth(5).map(EnigoKey::Unicode)
        }
        value if value.len() == 1 => value.chars().next().map(EnigoKey::Unicode),
        _ => None,
    }
}
