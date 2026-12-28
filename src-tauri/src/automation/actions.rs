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
    template: &ActionType,
    action: &ActionType,
    trusted: bool,
    allow_confirmation_dialog: bool,
    approved_apps: Option<&AppRevisions>,
) -> Result<StepOutput, String> {
    let runtime = automation_runtime_settings(app_handle);
    // A variable can resolve to a desktop entry, but only a literal desktop
    // entry in the saved draft is eligible to skip the application prompt.
    if super::preview::requires_confirmation(template, trusted, runtime.confirm_apps)
        || super::preview::requires_confirmation(action, trusted, runtime.confirm_apps)
    {
        if !allow_confirmation_dialog {
            return Err("Confirmation required; workflow blocked".to_string());
        }
        confirm_action(app_handle, action).await?;
    }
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
            confirm_before_run: _,
        } => {
            execute_shell(
                command,
                cwd.as_deref(),
                effective_shell_timeout(
                    *timeout_ms,
                    runtime.default_shell_timeout_ms,
                    runtime.max_shell_timeout_ms,
                ),
            )
            .await
        }
        ActionType::Open {
            target,
            target_type,
        } => execute_open(target, target_type, approved_apps).await,
        ActionType::ClipboardSet { text } => {
            // A previous step may have moved or removed the download after
            // the run captured its path. Preserve the existing clipboard.
            check_download_source(template, text)?;
            execute_clipboard_set(text).await
        }
        ActionType::ClipboardAppend { text } => execute_clipboard_append(text).await,
        ActionType::Hud { title } => execute_hud(app_handle, title).await,
        ActionType::FlareCommand { command_id, args } => {
            execute_flare_command(app_handle, command_id, args.as_ref()).await
        }
        ActionType::Window { command } => execute_window_command(command).await,
        ActionType::Process { command } => execute_process_command(command).await,
    }
}

pub fn action_requires_confirmation(
    app_handle: &tauri::AppHandle,
    action: &ActionType,
    trusted: bool,
) -> bool {
    let runtime = automation_runtime_settings(app_handle);
    super::preview::requires_confirmation(action, trusted, runtime.confirm_apps)
}

pub async fn confirm_shell_variables(
    app_handle: &tauri::AppHandle,
    commands: &[String],
) -> Result<(), String> {
    if commands.is_empty() {
        return Ok(());
    }
    let app = app_handle.clone();
    let listed = commands
        .iter()
        .map(|command| format!("• {}", command))
        .collect::<Vec<_>>()
        .join("\n");
    let proceed = tokio::task::spawn_blocking(move || {
        app.dialog()
            .message(format!(
                "This workflow needs to run these shell commands to resolve values:\n\n{}\n\nContinue?",
                listed
            ))
            .title("Confirm Shell Variable Resolution")
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom(
                "Resolve".to_string(),
                "Cancel".to_string(),
            ))
            .blocking_show()
    })
    .await
    .map_err(|_| "Confirmation prompt failed; workflow blocked".to_string())?;
    confirmation_result(proceed)
}

async fn confirm_action(app_handle: &tauri::AppHandle, action: &ActionType) -> Result<(), String> {
    let effect = super::preview::effect(action);
    let details = action_review_details(action);
    let app = app_handle.clone();
    let proceed = tokio::task::spawn_blocking(move || {
        app.dialog()
            .message(format!(
                "This workflow will {}.\n\n{}\n\nContinue?",
                effect, details
            ))
            .title("Confirm Automation Action")
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom(
                "Continue".to_string(),
                "Cancel".to_string(),
            ))
            .blocking_show()
    })
    .await
    .map_err(|_| "Confirmation prompt failed; workflow blocked".to_string())?;
    confirmation_result(proceed)
}

fn confirmation_result(proceed: bool) -> Result<(), String> {
    if proceed {
        Ok(())
    } else {
        Err("Confirmation declined; workflow blocked".to_string())
    }
}

fn action_review_details(action: &ActionType) -> String {
    match action {
        ActionType::TypeText { text } => format!("Text:\n{}", text),
        ActionType::KeyCombo { keys } => format!("Keys: {}", keys.join(" + ")),
        ActionType::Shell {
            command,
            cwd,
            timeout_ms,
            ..
        } => format!(
            "Command:\n{}\n\nWorking directory: {}\nTimeout: {} ms",
            command,
            cwd.as_deref().unwrap_or("default"),
            timeout_ms
        ),
        ActionType::Open {
            target,
            target_type,
        } => format!(
            "Target type: {}\nTarget: {}",
            target_type_name(target_type),
            target
        ),
        ActionType::Process { command } => match command {
            ProcessCommand::KillProcessByPid { pid } => format!("Process ID: {pid}"),
            ProcessCommand::KillProcessOnPort { port } => format!("Port: {port}"),
        },
        ActionType::ClipboardSet { text } | ActionType::ClipboardAppend { text } => {
            format!("Text:\n{}", text)
        }
        ActionType::FlareCommand { command_id, args } => format!(
            "Command: {command_id}\nArguments: {}",
            args.as_ref()
                .map(|args| serde_json::to_string_pretty(args).unwrap_or_default())
                .unwrap_or_else(|| "none".into())
        ),
        ActionType::Hud { title } => format!("Title: {}", title),
        ActionType::Delay { milliseconds } => format!("Delay: {milliseconds} ms"),
        ActionType::Window { command } => format!("Command: {command:?}"),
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

async fn execute_shell(
    command: &str,
    cwd: Option<&str>,
    timeout_ms: u32,
) -> Result<StepOutput, String> {
    tracing::debug!(target: "automation", timeout_ms, has_cwd = cwd.is_some(), "Starting shell automation action");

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
                "Shell automation action timed out"
            );
            Err("Shell command timed out".to_string())
        }
    }
}

async fn execute_open(
    target: &str,
    target_type: &TargetType,
    approved_apps: Option<&AppRevisions>,
) -> Result<StepOutput, String> {
    let start = Instant::now();
    tracing::debug!(target: "automation", target_type = %target_type_name(target_type), "Starting open automation action");
    match target_type {
        TargetType::Url => open_url(target, None::<String>).map_err(|_| {
            "Could not open the URL. Check the address and default browser.".to_string()
        })?,
        TargetType::Folder => {
            if !Path::new(target).is_dir() {
                return Err("Folder unavailable. Check the folder path in this step.".into());
            }
            open_path(target, None::<String>).map_err(|_| {
                "Could not open the folder. Check the folder path and file manager.".to_string()
            })?
        }
        TargetType::File => open_path(target, None::<String>).map_err(|e| e.to_string())?,
        TargetType::App => {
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

fn check_download_source(template: &ActionType, resolved: &str) -> Result<(), String> {
    if matches!(template, ActionType::ClipboardSet { text } if text == "{download.latest.path}")
        && !Path::new(resolved).is_file()
    {
        return Err("Latest download is no longer available. Clipboard unchanged.".into());
    }
    Ok(())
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
    tracing::debug!(target: "automation", "Showing automation HUD");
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

async fn execute_process_command(command: &ProcessCommand) -> Result<StepOutput, String> {
    let start = Instant::now();
    tracing::debug!(target: "automation", "Executing automation process command");

    match command {
        ProcessCommand::KillProcessByPid { pid } => {
            if *pid == 0 || *pid > i32::MAX as u32 {
                return Err("Invalid process ID".into());
            }
            process_management::process_kill(*pid, KillSignal::Soft).await?
        }
        ProcessCommand::KillProcessOnPort { port } => {
            let port = u16::try_from(*port)
                .ok()
                .filter(|value| *value > 0)
                .ok_or("Invalid port")?;
            process_management::port_kill_process(port, KillSignal::Soft).await?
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
    confirm_apps: bool,
}

fn automation_runtime_settings(app_handle: &tauri::AppHandle) -> AutomationRuntimeSettings {
    if let Some(manager) = app_handle.try_state::<SettingsManager>() {
        if let Ok(settings) = manager.get_settings() {
            return AutomationRuntimeSettings {
                default_shell_timeout_ms: settings.automation_default_shell_timeout_ms.max(1)
                    as u32,
                max_shell_timeout_ms: settings.automation_max_shell_timeout_ms.max(1) as u32,
                confirm_apps: settings.automation_confirm_process_by_default,
            };
        }
    }

    AutomationRuntimeSettings {
        default_shell_timeout_ms: 30_000,
        max_shell_timeout_ms: 600_000,
        confirm_apps: true,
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

#[cfg(test)]
mod tests {
    use super::{
        check_download_source, confirmation_result, execute_open, truncate_64k, ActionType,
        TargetType,
    };

    #[test]
    fn download_starter_rechecks_the_file_before_copying() {
        let template = ActionType::ClipboardSet {
            text: "{download.latest.path}".into(),
        };
        assert!(check_download_source(&template, file!()).is_ok());
        assert!(check_download_source(&template, "").is_err());
        assert!(check_download_source(&template, ".").is_err());
        let ordinary = ActionType::ClipboardSet {
            text: "Sample".into(),
        };
        assert!(check_download_source(&ordinary, "Sample").is_ok());
    }

    #[tokio::test]
    async fn project_starter_reports_a_missing_folder_without_opening_it() {
        let missing = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let message = execute_open(missing.to_str().unwrap(), &TargetType::Folder, None)
            .await
            .unwrap_err();
        assert!(message.contains("Folder unavailable"));
        assert!(!message.contains(missing.to_str().unwrap()));
    }

    #[test]
    fn truncate_64k_preserves_utf8_boundaries() {
        let value = "a".repeat(65_535) + "étail";
        let truncated = truncate_64k(value);
        assert!(truncated.is_char_boundary(truncated.len()));
        assert_eq!(truncated.len(), 65_535);
    }

    #[test]
    fn declined_confirmation_returns_a_blocking_error() {
        assert_eq!(
            confirmation_result(false),
            Err("Confirmation declined; workflow blocked".to_string())
        );
        assert_eq!(confirmation_result(true), Ok(()));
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
