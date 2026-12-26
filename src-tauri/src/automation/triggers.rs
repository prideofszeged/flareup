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
    revision: &str,
) -> Result<(), String> {
    let manager = app_handle.state::<HotkeyManager>();
    let command_id = automation_command_id(automation_id);
    if !(1..=15).contains(&modifiers) {
        return Err("Invalid hotkey modifiers".into());
    }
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

    let config = HotkeyConfig {
        command_id: command_id.clone(),
        hotkey: hotkey_display,
        modifiers,
        key: key.to_string(),
    };

    // The manager detaches the previous revision before editing. On a failed
    // detach, never leave two callbacks owning a single workflow ID.
    manager.unregister_shortcut(app_handle, &command_id)?;
    let saved_revision = revision.to_owned();
    let saved_id = automation_id.to_owned();
    hotkey_manager::replace_binding_with(
        || {
            manager.register_shortcut_with_handler(app_handle, command_id.clone(), shortcut,
            move |app, _| {
                let app = app.clone();
                let id = saved_id.clone();
                let revision = saved_revision.clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(manager) = app.try_state::<crate::AutomationManager>() {
                        if let Err(error) = manager.run_hotkey(id.clone(), revision).await {
                            tracing::warn!(target: "automation", automation_id = %id, %error, "Hotkey-triggered automation failed");
                        }
                    }
                });
            })
        },
        || manager.save_hotkey(&config),
        |()| manager.unregister_shortcut(app_handle, &command_id),
    )?;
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
    if let Err(error) = manager.remove_hotkey(&command_id) {
        return Err(format!(
            "Hotkey was unregistered but its saved configuration could not be removed: {error}"
        ));
    }
    tracing::info!(
        target: "automation",
        automation_id = %automation_id,
        "Automation hotkey unregistered"
    );
    Ok(())
}
