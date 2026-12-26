use crate::hotkey_manager::{self, HotkeyConfig, HotkeyManager};
use tauri::Manager;

pub const AUTOMATION_COMMAND_PREFIX: &str = "automation:run:";

pub fn automation_command_id(automation_id: &str) -> String {
    format!("{}{}", AUTOMATION_COMMAND_PREFIX, automation_id)
}

pub fn register_hotkey(
    app_handle: &tauri::AppHandle,
    automation_id: &str,
    modifiers: u32,
    key: &str,
) -> Result<(), String> {
    let manager = app_handle.state::<HotkeyManager>();
    let command_id = automation_command_id(automation_id);
    let modifiers = modifiers as u8;
    tracing::debug!(
        target: "automation",
        automation_id = %automation_id,
        command_id = %command_id,
        modifiers,
        key = %key,
        "Registering automation hotkey"
    );

    if let Some(existing) = manager.detect_conflict(modifiers, key)? {
        if existing != command_id {
            tracing::warn!(
                target: "automation",
                automation_id = %automation_id,
                command_id = %command_id,
                existing = %existing,
                "Automation hotkey conflict detected"
            );
            return Err(format!("Hotkey already assigned to: {}", existing));
        }
    }

    let hotkey_display = hotkey_manager::format_hotkey(modifiers, key);
    let tauri_mods = hotkey_manager::modifiers_from_bits(modifiers).ok_or("Invalid modifiers")?;
    let tauri_key = hotkey_manager::string_to_code(key).ok_or("Invalid key")?;
    let shortcut = tauri_plugin_global_shortcut::Shortcut::new(Some(tauri_mods), tauri_key);

    manager.save_hotkey(&HotkeyConfig {
        command_id: command_id.clone(),
        hotkey: hotkey_display,
        modifiers,
        key: key.to_string(),
    })?;

    let _ = manager.unregister_shortcut(app_handle, &command_id);
    manager.register_shortcut(app_handle, command_id, shortcut)?;
    tracing::info!(
        target: "automation",
        automation_id = %automation_id,
        key = %key,
        modifiers,
        "Automation hotkey registered"
    );
    Ok(())
}

pub fn unregister_hotkey(app_handle: &tauri::AppHandle, automation_id: &str) -> Result<(), String> {
    let manager = app_handle.state::<HotkeyManager>();
    let command_id = automation_command_id(automation_id);
    tracing::debug!(
        target: "automation",
        automation_id = %automation_id,
        command_id = %command_id,
        "Unregistering automation hotkey"
    );
    manager.unregister_shortcut(app_handle, &command_id)?;
    manager.remove_hotkey(&command_id)?;
    tracing::info!(
        target: "automation",
        automation_id = %automation_id,
        "Automation hotkey unregistered"
    );
    Ok(())
}
