use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

/// Hotkey configuration stored in database
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyConfig {
    pub command_id: String,
    pub hotkey: String, // Display format: "Ctrl+Alt+←"
    pub modifiers: u8,  // Bitmask: 1=Ctrl, 2=Alt, 4=Shift, 8=Super
    pub key: String,    // Key code: "ArrowLeft", "KeyV", etc.
}

/// Hotkey manager handles registration and persistence
pub struct HotkeyManager {
    store: Arc<Mutex<Connection>>,
    registered: Arc<Mutex<HashMap<String, Shortcut>>>,
}

impl HotkeyManager {
    /// Create new hotkey manager and initialize database
    pub fn new(app_handle: &AppHandle) -> Result<Self, String> {
        let app_dir = app_handle
            .path()
            .app_data_dir()
            .map_err(|e| format!("Failed to get app data dir: {}", e))?;

        std::fs::create_dir_all(&app_dir)
            .map_err(|e| format!("Failed to create app data dir: {}", e))?;

        let db_path = app_dir.join("hotkeys.db");
        let store = Connection::open(&db_path)
            .map_err(|e| format!("Failed to open hotkeys database: {}", e))?;

        // Create table if not exists
        store
            .execute(
                "CREATE TABLE IF NOT EXISTS hotkeys (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                command_id TEXT NOT NULL UNIQUE,
                hotkey TEXT NOT NULL,
                modifiers INTEGER NOT NULL,
                key TEXT NOT NULL,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            )",
                params![],
            )
            .map_err(|e| format!("Failed to create hotkeys table: {}", e))?;

        store
            .execute(
                "CREATE UNIQUE INDEX IF NOT EXISTS idx_hotkeys_command ON hotkeys(command_id)",
                params![],
            )
            .map_err(|e| e.to_string())?;

        store
            .execute(
                "CREATE INDEX IF NOT EXISTS idx_hotkeys_lookup ON hotkeys(modifiers, key)",
                params![],
            )
            .map_err(|e| e.to_string())?;

        // Auto-initialize defaults on first run
        let count: i64 = store
            .query_row("SELECT COUNT(*) FROM hotkeys", [], |row| row.get(0))
            .map_err(|e| format!("Failed to count hotkeys: {}", e))?;

        if count == 0 {
            tracing::info!("First run detected, initializing default hotkeys");
            let defaults = get_default_hotkeys();
            for config in defaults {
                store
                    .execute(
                        "INSERT INTO hotkeys (command_id, hotkey, modifiers, key)
                         VALUES (?1, ?2, ?3, ?4)",
                        params![
                            &config.command_id,
                            &config.hotkey,
                            config.modifiers,
                            &config.key
                        ],
                    )
                    .map_err(|e| format!("Failed to insert default hotkey: {}", e))?;
            }
            tracing::info!(
                "Initialized {} default hotkeys",
                get_default_hotkeys().len()
            );
        } else {
            tracing::info!("Found {} existing hotkeys", count);
        }

        tracing::info!("Hotkey manager initialized");

        Ok(Self {
            store: Arc::new(Mutex::new(store)),
            registered: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    /// Load all hotkeys from database
    pub fn get_all_hotkeys(&self) -> Result<Vec<HotkeyConfig>, String> {
        let store = self.store.lock().expect("hotkey store mutex poisoned");

        let mut stmt = store
            .prepare("SELECT command_id, hotkey, modifiers, key FROM hotkeys ORDER BY command_id")
            .map_err(|e| e.to_string())?;

        let hotkeys = stmt
            .query_map(params![], |row| {
                Ok(HotkeyConfig {
                    command_id: row.get(0)?,
                    hotkey: row.get(1)?,
                    modifiers: row.get(2)?,
                    key: row.get(3)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        Ok(hotkeys)
    }

    /// Save a hotkey configuration
    pub fn save_hotkey(&self, config: &HotkeyConfig) -> Result<(), String> {
        let store = self.store.lock().expect("hotkey store mutex poisoned");

        store
            .execute(
                "INSERT OR REPLACE INTO hotkeys (command_id, hotkey, modifiers, key, updated_at)
             VALUES (?1, ?2, ?3, ?4, CURRENT_TIMESTAMP)",
                params![
                    &config.command_id,
                    &config.hotkey,
                    config.modifiers,
                    &config.key
                ],
            )
            .map_err(|e| format!("Failed to save hotkey: {}", e))?;

        tracing::info!("Saved hotkey for {}: {}", config.command_id, config.hotkey);
        Ok(())
    }

    /// Remove a hotkey configuration
    pub fn remove_hotkey(&self, command_id: &str) -> Result<(), String> {
        let store = self.store.lock().expect("hotkey store mutex poisoned");

        store
            .execute(
                "DELETE FROM hotkeys WHERE command_id = ?1",
                params![command_id],
            )
            .map_err(|e| format!("Failed to remove hotkey: {}", e))?;

        tracing::info!("Removed hotkey for {}", command_id);
        Ok(())
    }

    /// Atomically replace all generic hotkeys while preserving automation-owned rows.
    fn replace_generic_hotkeys(&self, defaults: &[HotkeyConfig]) -> Result<(), String> {
        let mut store = self.store.lock().expect("hotkey store mutex poisoned");
        let tx = store.transaction().map_err(|e| e.to_string())?;
        tx.execute(
            "DELETE FROM hotkeys WHERE command_id NOT GLOB ?1 || '*'",
            params![crate::automation::triggers::AUTOMATION_COMMAND_PREFIX],
        )
        .map_err(|e| format!("Failed to replace generic hotkeys: {e}"))?;
        for config in defaults {
            tx.execute(
                "INSERT INTO hotkeys (command_id, hotkey, modifiers, key, updated_at)
                 VALUES (?1, ?2, ?3, ?4, CURRENT_TIMESTAMP)",
                params![
                    &config.command_id,
                    &config.hotkey,
                    config.modifiers,
                    &config.key
                ],
            )
            .map_err(|e| format!("Failed to replace generic hotkeys: {e}"))?;
        }
        tx.commit()
            .map_err(|e| format!("Failed to commit generic hotkeys: {e}"))
    }

    /// Check if a hotkey combination is already in use
    pub fn detect_conflict(&self, modifiers: u8, key: &str) -> Result<Option<String>, String> {
        let store = self.store.lock().expect("hotkey store mutex poisoned");

        let mut stmt = store
            .prepare("SELECT command_id FROM hotkeys WHERE modifiers = ?1 AND key = ?2")
            .map_err(|e| e.to_string())?;

        let result = stmt.query_row(params![modifiers, key], |row| row.get::<_, String>(0));

        match result {
            Ok(command_id) => Ok(Some(command_id)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    /// Register a hotkey with Tauri
    pub fn register_shortcut(
        &self,
        app: &AppHandle,
        command_id: String,
        shortcut: Shortcut,
    ) -> Result<(), String> {
        self.register_shortcut_with_handler(app, command_id, shortcut, |app, command_id| {
            let _ = app.emit_to(
                tauri::EventTarget::labeled("main"),
                "execute-command",
                command_id,
            );
        })
    }

    /// Register a shortcut with a callback. `on_shortcut` performs registration itself;
    /// calling `register` first attempts to claim the same shortcut twice.
    pub fn register_shortcut_with_handler<F>(
        &self,
        app: &AppHandle,
        command_id: String,
        shortcut: Shortcut,
        dispatch: F,
    ) -> Result<(), String>
    where
        F: Fn(&AppHandle, &str) + Send + Sync + 'static,
    {
        let command_id_clone = command_id.clone();
        app.global_shortcut()
            .on_shortcut(shortcut, move |app, _, event| {
                if event.state() == ShortcutState::Pressed {
                    tracing::debug!("Hotkey pressed for command: {}", command_id_clone);
                    dispatch(app, &command_id_clone);
                }
            })
            .map_err(|e| format!("Failed to set hotkey handler: {}", e))?;

        // Track registered shortcut
        let mut registered = self
            .registered
            .lock()
            .expect("registered hotkeys mutex poisoned");
        registered.insert(command_id.clone(), shortcut);

        tracing::info!("Registered hotkey for command: {}", command_id);
        Ok(())
    }

    /// Unregister a hotkey from Tauri
    pub fn unregister_shortcut(&self, app: &AppHandle, command_id: &str) -> Result<(), String> {
        let mut registered = self
            .registered
            .lock()
            .expect("registered hotkeys mutex poisoned");

        if let Some(shortcut) = registered.get(command_id).copied() {
            app.global_shortcut()
                .unregister(shortcut)
                .map_err(|e| format!("Failed to unregister hotkey: {}", e))?;
            registered.remove(command_id);

            tracing::info!("Unregistered hotkey for command: {}", command_id);
        }

        Ok(())
    }

    /// Get the command ID for a registered shortcut
    #[allow(dead_code)]
    pub fn get_command_for_shortcut(&self, shortcut: &Shortcut) -> Option<String> {
        let registered = self
            .registered
            .lock()
            .expect("registered hotkeys mutex poisoned");
        registered
            .iter()
            .find(|(_, s)| *s == shortcut)
            .map(|(cmd, _)| cmd.clone())
    }
}

/// Convert modifiers bitmask to Tauri Modifiers
pub fn modifiers_from_bits(bits: u8) -> Option<Modifiers> {
    let mut mods = Modifiers::empty();

    if bits & 1 != 0 {
        mods |= Modifiers::CONTROL;
    }
    if bits & 2 != 0 {
        mods |= Modifiers::ALT;
    }
    if bits & 4 != 0 {
        mods |= Modifiers::SHIFT;
    }
    if bits & 8 != 0 {
        mods |= Modifiers::SUPER;
    }

    if mods.is_empty() {
        None
    } else {
        Some(mods)
    }
}

/// Convert Tauri Modifiers to bitmask
#[allow(dead_code)]
pub fn modifiers_to_bits(mods: Modifiers) -> u8 {
    let mut bits = 0u8;

    if mods.contains(Modifiers::CONTROL) {
        bits |= 1;
    }
    if mods.contains(Modifiers::ALT) {
        bits |= 2;
    }
    if mods.contains(Modifiers::SHIFT) {
        bits |= 4;
    }
    if mods.contains(Modifiers::SUPER) {
        bits |= 8;
    }

    bits
}

/// Convert string to Code (key code)
pub fn string_to_code(key: &str) -> Option<Code> {
    match key {
        "ArrowLeft" => Some(Code::ArrowLeft),
        "ArrowRight" => Some(Code::ArrowRight),
        "ArrowUp" => Some(Code::ArrowUp),
        "ArrowDown" => Some(Code::ArrowDown),
        "Space" => Some(Code::Space),
        "Enter" => Some(Code::Enter),
        "Escape" => Some(Code::Escape),
        "Backspace" => Some(Code::Backspace),
        "Tab" => Some(Code::Tab),

        // Letters
        s if s.starts_with("Key") && s.len() == 4 => {
            let letter = s.chars().nth(3)?;
            match letter {
                'A' => Some(Code::KeyA),
                'B' => Some(Code::KeyB),
                'C' => Some(Code::KeyC),
                'D' => Some(Code::KeyD),
                'E' => Some(Code::KeyE),
                'F' => Some(Code::KeyF),
                'G' => Some(Code::KeyG),
                'H' => Some(Code::KeyH),
                'I' => Some(Code::KeyI),
                'J' => Some(Code::KeyJ),
                'K' => Some(Code::KeyK),
                'L' => Some(Code::KeyL),
                'M' => Some(Code::KeyM),
                'N' => Some(Code::KeyN),
                'O' => Some(Code::KeyO),
                'P' => Some(Code::KeyP),
                'Q' => Some(Code::KeyQ),
                'R' => Some(Code::KeyR),
                'S' => Some(Code::KeyS),
                'T' => Some(Code::KeyT),
                'U' => Some(Code::KeyU),
                'V' => Some(Code::KeyV),
                'W' => Some(Code::KeyW),
                'X' => Some(Code::KeyX),
                'Y' => Some(Code::KeyY),
                'Z' => Some(Code::KeyZ),
                _ => None,
            }
        }

        // Numbers
        "Digit0" => Some(Code::Digit0),
        "Digit1" => Some(Code::Digit1),
        "Digit2" => Some(Code::Digit2),
        "Digit3" => Some(Code::Digit3),
        "Digit4" => Some(Code::Digit4),
        "Digit5" => Some(Code::Digit5),
        "Digit6" => Some(Code::Digit6),
        "Digit7" => Some(Code::Digit7),
        "Digit8" => Some(Code::Digit8),
        "Digit9" => Some(Code::Digit9),

        // Symbols
        "Minus" => Some(Code::Minus),
        "Equal" => Some(Code::Equal),
        "BracketLeft" => Some(Code::BracketLeft),
        "BracketRight" => Some(Code::BracketRight),
        "Backslash" => Some(Code::Backslash),
        "Semicolon" => Some(Code::Semicolon),
        "Quote" => Some(Code::Quote),
        "Comma" => Some(Code::Comma),
        "Period" => Some(Code::Period),
        "Slash" => Some(Code::Slash),

        _ => None,
    }
}

/// Format modifiers and key as display string
pub fn format_hotkey(modifiers: u8, key: &str) -> String {
    let mut parts = Vec::new();

    if modifiers & 8 != 0 {
        parts.push("Super");
    }
    if modifiers & 1 != 0 {
        parts.push("Ctrl");
    }
    if modifiers & 2 != 0 {
        parts.push("Alt");
    }
    if modifiers & 4 != 0 {
        parts.push("Shift");
    }

    // Format key
    let key_display = match key {
        "ArrowLeft" => "←",
        "ArrowRight" => "→",
        "ArrowUp" => "↑",
        "ArrowDown" => "↓",
        s if s.starts_with("Key") => &s[3..],   // "KeyV" -> "V"
        s if s.starts_with("Digit") => &s[5..], // "Digit5" -> "5"
        s => s,
    };

    parts.push(key_display);
    parts.join("+")
}

pub fn is_automation_command_id(command_id: &str) -> bool {
    command_id.starts_with(crate::automation::triggers::AUTOMATION_COMMAND_PREFIX)
}

pub(crate) fn replace_binding_with<T, R, P, U>(
    register: R,
    persist: P,
    unregister: U,
) -> Result<(), String>
where
    R: FnOnce() -> Result<T, String>,
    P: FnOnce() -> Result<(), String>,
    U: FnOnce(T) -> Result<(), String>,
{
    let binding = register()?;
    if let Err(persist_error) = persist() {
        return match unregister(binding) {
            Ok(()) => Err(persist_error),
            Err(cleanup_error) => Err(format!(
                "{persist_error}; failed to roll back live hotkey: {cleanup_error}"
            )),
        };
    }
    Ok(())
}

fn reset_bindings_with<U, R, P>(
    previous: &[HotkeyConfig],
    defaults: &[HotkeyConfig],
    mut unregister: U,
    mut register: R,
    persist: P,
) -> Result<(), String>
where
    U: FnMut(&HotkeyConfig) -> Result<(), String>,
    R: FnMut(&HotkeyConfig) -> Result<(), String>,
    P: FnOnce() -> Result<(), String>,
{
    // Generic bindings are being replaced. Only automation-owned bindings
    // survive reset, so reject a collision with one before detaching anything.
    for saved in previous
        .iter()
        .filter(|c| is_automation_command_id(&c.command_id))
    {
        if defaults
            .iter()
            .any(|d| d.modifiers == saved.modifiers && d.key == saved.key)
        {
            return Err(format!("Hotkey already assigned to: {}", saved.command_id));
        }
    }

    let mut removed: Vec<&HotkeyConfig> = Vec::new();
    let mut installed: Vec<&HotkeyConfig> = Vec::new();
    let result = (|| {
        for config in previous
            .iter()
            .filter(|c| !is_automation_command_id(&c.command_id))
        {
            unregister(config).map_err(|e| {
                format!(
                    "Failed to unregister prior hotkey {}: {e}",
                    config.command_id
                )
            })?;
            removed.push(config);
        }
        for config in defaults {
            register(config).map_err(|e| {
                format!(
                    "Failed to register default hotkey {}: {e}",
                    config.command_id
                )
            })?;
            installed.push(config);
        }
        persist().map_err(|e| format!("Failed to persist default hotkeys: {e}"))
    })();
    if let Err(error) = result {
        let mut rollback_errors = installed
            .into_iter()
            .rev()
            .filter_map(|config| unregister(config).err())
            .collect::<Vec<_>>();
        rollback_errors.extend(
            removed
                .into_iter()
                .rev()
                .filter_map(|config| register(config).err()),
        );
        return Err(with_rollback_errors(error, rollback_errors));
    }
    Ok(())
}

fn with_rollback_errors(mut error: String, rollback_errors: Vec<String>) -> String {
    if !rollback_errors.is_empty() {
        error.push_str("; rollback errors: ");
        error.push_str(&rollback_errors.join("; "));
    }
    error
}

fn register_config(
    manager: &HotkeyManager,
    app: &AppHandle,
    config: &HotkeyConfig,
) -> Result<(), String> {
    let mods = modifiers_from_bits(config.modifiers).ok_or("Invalid modifiers")?;
    let code = string_to_code(&config.key).ok_or("Invalid key code")?;
    manager.register_shortcut(
        app,
        config.command_id.clone(),
        Shortcut::new(Some(mods), code),
    )
}

/// Get default hotkey configurations
pub fn get_default_hotkeys() -> Vec<HotkeyConfig> {
    vec![
        // System Commands
        HotkeyConfig {
            command_id: "builtin:lock-screen".to_string(),
            hotkey: "Ctrl+Alt+L".to_string(),
            modifiers: 1 | 2,
            key: "KeyL".to_string(),
        },
        // Built-in Features (using Ctrl+Super to avoid conflicts with terminals)
        HotkeyConfig {
            command_id: "builtin:history".to_string(),
            hotkey: "Ctrl+Super+V".to_string(),
            modifiers: 1 | 8, // Ctrl + Super
            key: "KeyV".to_string(),
        },
        HotkeyConfig {
            command_id: "builtin:search-snippets".to_string(),
            hotkey: "Ctrl+Super+S".to_string(),
            modifiers: 1 | 8, // Ctrl + Super
            key: "KeyS".to_string(),
        },
    ]
}

// Tauri commands

#[tauri::command]
pub async fn get_hotkey_config(app: AppHandle) -> Result<Vec<HotkeyConfig>, String> {
    let manager = app.state::<HotkeyManager>();
    manager.get_all_hotkeys()
}

#[tauri::command]
pub async fn set_command_hotkey(
    app: AppHandle,
    command_id: String,
    modifiers: u8,
    key: String,
) -> Result<(), String> {
    let manager = app.state::<HotkeyManager>();
    if is_automation_command_id(&command_id) {
        return Err("Automation hotkeys are managed by their automation".into());
    }

    // Check for conflicts
    if let Some(conflict) = manager.detect_conflict(modifiers, &key)? {
        if conflict != command_id {
            return Err(format!("Hotkey already assigned to: {}", conflict));
        }
    }

    // Create config
    let hotkey_display = format_hotkey(modifiers, &key);
    let config = HotkeyConfig {
        command_id: command_id.clone(),
        hotkey: hotkey_display,
        modifiers,
        key: key.clone(),
    };

    let previous = manager
        .get_all_hotkeys()?
        .into_iter()
        .find(|saved| saved.command_id == command_id);
    if previous.is_some() {
        manager.unregister_shortcut(&app, &command_id)?;
    }

    if let Err(register_error) = register_config(&manager, &app, &config) {
        if let Some(previous) = previous.as_ref() {
            if let Err(restore_error) = register_config(&manager, &app, previous) {
                return Err(format!(
                    "{register_error}; failed to restore prior hotkey: {restore_error}"
                ));
            }
        }
        return Err(register_error);
    }

    if let Err(persist_error) = manager.save_hotkey(&config) {
        let cleanup = manager.unregister_shortcut(&app, &command_id);
        let restore = previous
            .as_ref()
            .map(|old| register_config(&manager, &app, old));
        return match (cleanup, restore) {
            (Ok(()), Some(Err(restore_error))) => Err(format!(
                "{persist_error}; failed to restore prior hotkey: {restore_error}"
            )),
            (Err(cleanup_error), _) => Err(format!(
                "{persist_error}; failed to roll back live hotkey: {cleanup_error}"
            )),
            _ => Err(persist_error),
        };
    }
    Ok(())
}

#[tauri::command]
pub async fn remove_command_hotkey(app: AppHandle, command_id: String) -> Result<(), String> {
    let manager = app.state::<HotkeyManager>();
    if is_automation_command_id(&command_id) {
        return Err("Automation hotkeys are managed by their automation".into());
    }

    let saved = manager
        .get_all_hotkeys()?
        .into_iter()
        .find(|config| config.command_id == command_id);

    // Unregister from Tauri before removing persisted state.
    manager.unregister_shortcut(&app, &command_id)?;

    if let Err(error) = manager.remove_hotkey(&command_id) {
        if let Some(saved) = saved {
            if let Err(restore_error) = register_config(&manager, &app, &saved) {
                return Err(format!(
                    "{error}; failed to restore live hotkey: {restore_error}"
                ));
            }
        }
        return Err(error);
    }

    Ok(())
}

#[tauri::command]
pub async fn check_hotkey_conflict(
    app: AppHandle,
    modifiers: u8,
    key: String,
) -> Result<Option<String>, String> {
    let manager = app.state::<HotkeyManager>();
    manager.detect_conflict(modifiers, &key)
}

#[tauri::command]
pub async fn reset_hotkeys_to_defaults(app: AppHandle) -> Result<(), String> {
    let manager = app.state::<HotkeyManager>();
    let mut previous = manager.get_all_hotkeys()?;
    // Saved rows can include shortcuts we failed to acquire at startup.
    // Rollback should restore exactly the registrations we actually owned.
    {
        let live = manager.registered.lock().map_err(|e| e.to_string())?;
        previous.retain(|c| {
            is_automation_command_id(&c.command_id) || live.contains_key(&c.command_id)
        });
    }
    let defaults = get_default_hotkeys();
    reset_bindings_with(
        &previous,
        &defaults,
        |config| manager.unregister_shortcut(&app, &config.command_id),
        |config| register_config(&manager, &app, config),
        || manager.replace_generic_hotkeys(&defaults),
    )
}

#[cfg(test)]
mod binding_lifecycle_tests {
    use super::{replace_binding_with, reset_bindings_with, HotkeyConfig, HotkeyManager};
    use rusqlite::{params, Connection};
    use std::cell::{Cell, RefCell};
    use std::collections::{HashMap, HashSet};
    use std::sync::{Arc, Mutex};

    fn config(command_id: &str, modifiers: u8, key: &str) -> HotkeyConfig {
        HotkeyConfig {
            command_id: command_id.into(),
            hotkey: format!("{modifiers}+{key}"),
            modifiers,
            key: key.into(),
        }
    }

    #[test]
    fn failed_registration_does_not_persist_or_cleanup_unowned_binding() {
        let persisted = RefCell::new(false);
        let cleanup_called = RefCell::new(false);
        let result = replace_binding_with::<(), _, _, _>(
            || Err("occupied".into()),
            || {
                *persisted.borrow_mut() = true;
                Ok(())
            },
            |_| {
                *cleanup_called.borrow_mut() = true;
                Ok(())
            },
        );
        assert_eq!(result, Err("occupied".into()));
        assert!(!*persisted.borrow());
        assert!(!*cleanup_called.borrow());
    }

    #[test]
    fn failed_persistence_unregisters_new_binding() {
        let cleaned = RefCell::new(None);
        let result = replace_binding_with(
            || Ok("new-binding"),
            || Err("disk full".into()),
            |binding| {
                *cleaned.borrow_mut() = Some(binding);
                Ok(())
            },
        );
        assert_eq!(result, Err("disk full".into()));
        assert_eq!(*cleaned.borrow(), Some("new-binding"));
    }

    #[test]
    fn failed_unregister_reports_stale_binding_cleanup() {
        let result = replace_binding_with(
            || Ok(7),
            || Err("write failed".into()),
            |_| Err("os refused unregister".into()),
        );
        assert_eq!(
            result,
            Err("write failed; failed to roll back live hotkey: os refused unregister".into())
        );
    }

    #[test]
    fn reset_replaces_conflicting_generic_shortcut_and_keeps_automation_out_of_scope() {
        let previous = vec![
            config("custom:other", 3, "KeyL"),
            config("automation:run:keep", 3, "KeyJ"),
        ];
        let defaults = vec![config("builtin:lock-screen", 3, "KeyL")];
        let live = RefCell::new(HashSet::from(["custom:other".to_string()]));
        let persisted = Cell::new(false);

        reset_bindings_with(
            &previous,
            &defaults,
            |config| {
                assert!(live.borrow_mut().remove(&config.command_id));
                Ok(())
            },
            |config| {
                assert!(live.borrow_mut().insert(config.command_id.clone()));
                Ok(())
            },
            || {
                persisted.set(true);
                Ok(())
            },
        )
        .unwrap();

        assert_eq!(
            *live.borrow(),
            HashSet::from(["builtin:lock-screen".to_string()])
        );
        assert!(persisted.get());
    }

    #[test]
    fn reset_checks_automation_conflicts_before_touching_live_shortcuts() {
        let previous = [
            config("custom:first", 1, "KeyX"),
            config("automation:run:keep", 3, "KeyL"),
        ];
        let result = reset_bindings_with(
            &previous,
            &[config("builtin:lock-screen", 3, "KeyL")],
            |_| panic!("unexpected unregister"),
            |_| panic!("unexpected register"),
            || panic!("unexpected save"),
        );
        assert!(result.unwrap_err().contains("automation:run:keep"));
    }

    #[test]
    fn reset_registration_failure_restores_previous_live_bindings_without_persisting() {
        let previous = vec![config("custom:a", 1, "KeyA"), config("custom:b", 1, "KeyB")];
        let defaults = vec![
            config("builtin:a", 2, "KeyA"),
            config("builtin:b", 2, "KeyB"),
        ];
        let live = RefCell::new(HashSet::from([
            "custom:a".to_string(),
            "custom:b".to_string(),
        ]));
        let persist_called = Cell::new(false);

        let result = reset_bindings_with(
            &previous,
            &defaults,
            |config| {
                assert!(live.borrow_mut().remove(&config.command_id));
                Ok(())
            },
            |config| {
                if config.command_id == "builtin:b" {
                    return Err("occupied by automation".into());
                }
                assert!(live.borrow_mut().insert(config.command_id.clone()));
                Ok(())
            },
            || {
                persist_called.set(true);
                Ok(())
            },
        );

        assert!(result.unwrap_err().contains("builtin:b"));
        assert_eq!(
            *live.borrow(),
            HashSet::from(["custom:a".to_string(), "custom:b".to_string()])
        );
        assert!(!persist_called.get());
    }

    #[test]
    fn reset_unregistration_failure_restores_already_removed_bindings() {
        let previous = vec![config("custom:a", 1, "KeyA"), config("custom:b", 1, "KeyB")];
        let defaults = vec![config("builtin:a", 2, "KeyA")];
        let live = RefCell::new(HashSet::from([
            "custom:a".to_string(),
            "custom:b".to_string(),
        ]));
        let persist_called = Cell::new(false);

        let result = reset_bindings_with(
            &previous,
            &defaults,
            |config| {
                if config.command_id == "custom:b" {
                    return Err("OS refused unregister".into());
                }
                assert!(live.borrow_mut().remove(&config.command_id));
                Ok(())
            },
            |config| {
                assert!(live.borrow_mut().insert(config.command_id.clone()));
                Ok(())
            },
            || {
                persist_called.set(true);
                Ok(())
            },
        );

        assert!(result.unwrap_err().contains("custom:b"));
        assert_eq!(
            *live.borrow(),
            HashSet::from(["custom:a".to_string(), "custom:b".to_string()])
        );
        assert!(!persist_called.get());
    }

    #[test]
    fn reset_persistence_failure_restores_previous_live_bindings() {
        let previous = vec![config("custom:a", 1, "KeyA")];
        let defaults = vec![config("builtin:a", 2, "KeyA")];
        let live = RefCell::new(HashSet::from(["custom:a".to_string()]));

        let result = reset_bindings_with(
            &previous,
            &defaults,
            |config| {
                assert!(live.borrow_mut().remove(&config.command_id));
                Ok(())
            },
            |config| {
                assert!(live.borrow_mut().insert(config.command_id.clone()));
                Ok(())
            },
            || Err("database unavailable".into()),
        );

        assert!(result.unwrap_err().contains("database unavailable"));
        assert_eq!(*live.borrow(), HashSet::from(["custom:a".to_string()]));
    }

    #[test]
    fn generic_persistence_replacement_preserves_automation_rows_and_rolls_back() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE hotkeys (
                    command_id TEXT NOT NULL UNIQUE,
                    hotkey TEXT NOT NULL,
                    modifiers INTEGER NOT NULL,
                    key TEXT NOT NULL,
                    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
                );",
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO hotkeys (command_id, hotkey, modifiers, key) VALUES (?1, ?2, ?3, ?4)",
                params!["custom:old", "1+KeyA", 1, "KeyA"],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO hotkeys (command_id, hotkey, modifiers, key) VALUES (?1, ?2, ?3, ?4)",
                params!["automation:run:keep", "1+KeyB", 1, "KeyB"],
            )
            .unwrap();
        let manager = HotkeyManager {
            store: Arc::new(Mutex::new(connection)),
            registered: Arc::new(Mutex::new(HashMap::new())),
        };
        let defaults = vec![config("builtin:new", 2, "KeyC")];
        manager.replace_generic_hotkeys(&defaults).unwrap();
        assert_eq!(
            manager.get_all_hotkeys().unwrap(),
            vec![
                config("automation:run:keep", 1, "KeyB"),
                defaults[0].clone()
            ]
        );

        let duplicate_defaults = vec![config("builtin:dupe", 2, "KeyD"); 2];
        assert!(manager
            .replace_generic_hotkeys(&duplicate_defaults)
            .is_err());
        assert_eq!(
            manager.get_all_hotkeys().unwrap(),
            vec![
                config("automation:run:keep", 1, "KeyB"),
                defaults[0].clone()
            ]
        );
    }
}
