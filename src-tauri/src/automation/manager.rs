use crate::aliases::AliasManager;
use crate::automation::engine::{self, resolve_initial_context};
use crate::automation::models::*;
use crate::automation::{schedules, triggers};
use crate::downloads;
use crate::hotkey_manager;
use crate::local_commands::{approved_workflow, AppRevisions};
use crate::settings::{AppSettings, SettingsManager};
use futures_util::future::{AbortHandle, Abortable};
use rusqlite::{params, Connection};
use selection::get_text;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager};

// Only the actual registration owner can construct a hotkey or scheduler request.
#[derive(Clone, Copy, Debug)]
enum Origin<'a> {
    Manual(Option<&'a str>),
    Typed { alias: &'a str, revision: &'a str },
    Hotkey(&'a str),
    Schedule(&'a str),
    Command(&'a str),
}

impl Origin<'_> {
    fn name(self) -> &'static str {
        match self {
            Self::Manual(_) => "manual",
            Self::Typed { .. } => "typed",
            Self::Hotkey(_) => "hotkey",
            Self::Schedule(_) => "schedule",
            Self::Command(_) => "command",
        }
    }

    fn validate(
        self,
        a: &Automation,
        settings: &AppSettings,
    ) -> Result<Option<AppRevisions>, String> {
        if !settings.automation_engine_enabled {
            return Err("Automation engine is disabled in settings".into());
        }
        if let Self::Manual(revision) = self {
            if revision.is_some_and(|expected| expected != a.updated_at) {
                return Err("Workflow changed. Reload it before running.".into());
            }
            // The editor can deliberately test a workflow with its trigger switched off.
            return Ok(None);
        }
        if !a.enabled {
            return Err("This trigger is disabled".into());
        }
        let valid = match (self, &a.trigger) {
            (Self::Typed { alias, revision }, TriggerConfig::Typed { alias: saved }) => {
                settings.automation_enable_typed_triggers
                    && revision == a.updated_at
                    && !alias.trim().is_empty()
                    && saved.to_lowercase() == alias.trim().to_lowercase()
            }
            (Self::Hotkey(revision), TriggerConfig::Hotkey { .. }) => revision == a.updated_at,
            (Self::Schedule(revision), TriggerConfig::Schedule { .. }) => {
                settings.automation_enable_schedule_triggers && revision == a.updated_at
            }
            (Self::Command(revision), _) => {
                return approved_workflow(a, settings)
                    .filter(|entry| entry.revision == revision)
                    .map(|entry| Some(entry.apps))
                    .ok_or_else(|| "Workflow changed or no longer approved".to_string());
            }
            _ => false,
        };
        if valid {
            Ok(None)
        } else {
            Err("Trigger is disabled, changed or no longer approved".into())
        }
    }
}

// Wait off the GUI thread. Dropping a waiting schedule or timing out a
// socket request cancels its place in the queue, before a worker can start.
// Once accepted, the worker owns the guard only through run creation.
#[derive(Default, Clone)]
pub(crate) struct RunGate(Arc<tokio::sync::Mutex<()>>);

impl RunGate {
    pub(crate) async fn start<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, String> {
        let guard = self.0.clone().lock_owned().await;
        tokio::task::spawn_blocking(move || {
            let _guard = guard;
            work()
        })
        .await
        .map_err(|e| e.to_string())
    }
}

#[derive(Clone)]
pub struct AutomationManager {
    db: Arc<Mutex<Connection>>,
    pub(crate) transition: RunGate,
    app_handle: tauri::AppHandle,
    trigger_errors: Arc<Mutex<HashMap<String, String>>>,
    scheduled_tasks: Arc<Mutex<HashMap<String, tauri::async_runtime::JoinHandle<()>>>>,
    running_tasks: Arc<Mutex<HashMap<String, AbortHandle>>>,
}

impl AutomationManager {
    pub fn new(
        app_handle: tauri::AppHandle,
        db_path: &str,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        if let Some(parent) = std::path::Path::new(db_path).parent() {
            std::fs::create_dir_all(parent)?;
        }

        let conn = Connection::open(db_path)?;
        Self::initialize_schema(&conn)?;
        engine::recover_interrupted_runs(&conn)?;

        Ok(Self {
            db: Arc::new(Mutex::new(conn)),
            transition: Default::default(),
            app_handle,
            trigger_errors: Default::default(),
            scheduled_tasks: Arc::new(Mutex::new(HashMap::new())),
            running_tasks: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    pub fn initialize_enabled_triggers(&self) -> Result<(), String> {
        self.prune_old_runs()?;
        let settings = self.automation_settings();
        let off = AppSettings {
            automation_engine_enabled: false,
            ..Default::default()
        };
        self.reconcile_settings(&off, &settings)
    }

    // Avoid waiting on a worker that might itself be waiting on the GUI thread.
    fn begin_transition(&self) -> Result<tokio::sync::MutexGuard<'_, ()>, String> {
        self.transition
            .0
            .try_lock()
            .map_err(|_| "Automation change in progress. Try again.".into())
    }

    // A failure to acquire an OS shortcut is session state. Only rollback
    // failures where we cannot restore a known binding change the saved state.
    fn trigger_errors(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.trigger_errors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    fn restore_registration(&self, a: &Automation) -> Result<(), String> {
        self.register_enabled_automation(a).inspect_err(|error| {
            self.trigger_errors().insert(a.id.clone(), error.clone());
        })
    }

    pub fn retry_trigger(&self, id: &str, revision: &str) -> Result<(), String> {
        let _guard = self.begin_transition()?;
        let a = self.get_automation(id)?;
        if !a.enabled || revision != a.updated_at || !self.trigger_errors().contains_key(id) {
            return Err("Trigger changed. Refresh the workflow list.".into());
        }
        let settings = self.automation_settings();
        if !settings.automation_engine_enabled
            || (matches!(a.trigger, TriggerConfig::Schedule { .. })
                && !settings.automation_enable_schedule_triggers)
        {
            return Err("Enable this trigger in automation settings first.".into());
        }
        self.restore_registration(&a)
    }

    fn disable_after_failure(&self, a: &Automation, error: String) -> String {
        let result = self.db().and_then(|conn| {
            conn.execute(
                "UPDATE automations SET enabled=0, updated_at=?1 WHERE id=?2",
                params![chrono::Utc::now().to_rfc3339(), a.id],
            )
            .map_err(|e| e.to_string())
        });
        match result {
            Ok(_) => {
                let _ = self.unregister_enabled_automation(a);
                format!(
                    "{} was disabled. Check its trigger and enable it again. {}",
                    a.name, error
                )
            }
            Err(e) => format!("{}; failed to disable trigger: {}", error, e),
        }
    }

    pub fn apply_settings(
        &self,
        manager: &SettingsManager,
        new: &AppSettings,
    ) -> Result<(), String> {
        let old = manager.settings_before_save().map_err(|e| e.to_string())?;
        let triggers_changed = old.automation_engine_enabled != new.automation_engine_enabled
            || old.automation_enable_schedule_triggers != new.automation_enable_schedule_triggers;
        if !triggers_changed {
            return manager.save_settings(new).map_err(|e| e.to_string());
        }
        // Don't change the stored switches until registration changes can be serialized.
        let _guard = self.begin_transition()?;
        manager.save_settings(new).map_err(|e| e.to_string())?;
        if let Err(error) = self.reconcile_settings(&old, new) {
            manager
                .save_settings(&old)
                .map_err(|e| format!("{error}; settings rollback failed: {e}"))?;
            self.reconcile_settings(new, &old)
                .map_err(|e| format!("{error}; registration rollback failed: {e}"))?;
            return Err(error);
        }
        Ok(())
    }

    // Reconcile changed sources independently. A broken shortcut cannot prevent
    // unrelated schedules or shortcuts from being restored.
    fn reconcile_settings(&self, old: &AppSettings, new: &AppSettings) -> Result<(), String> {
        let mut failures = Vec::new();
        for a in self.enabled_automations()? {
            let active = |s: &AppSettings| {
                s.automation_engine_enabled
                    && match &a.trigger {
                        TriggerConfig::Hotkey { .. } => true,
                        TriggerConfig::Schedule { .. } => s.automation_enable_schedule_triggers,
                        _ => false,
                    }
            };
            if active(old) == active(new) {
                continue;
            }
            if active(new) {
                if let Err(error) = self.restore_registration(&a) {
                    failures.push(format!("{}: {}", a.name, error));
                }
            } else if let Err(error) = self.unregister_enabled_automation(&a) {
                failures.push(format!("{}: {}", a.name, error));
            }
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(failures.join("; "))
        }
    }

    fn restore_trigger(&self, a: &Automation, error: String) -> String {
        match self.register_enabled_automation(a) {
            Ok(()) => error,
            Err(rollback) => self
                .disable_after_failure(a, format!("{error}; trigger rollback failed: {rollback}")),
        }
    }

    fn detach(&self, a: &Automation) -> Result<(), String> {
        if a.enabled {
            self.unregister_enabled_automation(a)
                .map_err(|e| self.restore_trigger(a, e))?;
        }
        Ok(())
    }

    fn db(&self) -> Result<std::sync::MutexGuard<'_, Connection>, String> {
        self.db.lock().map_err(|e| format!("Mutex poisoned: {}", e))
    }

    fn initialize_schema(conn: &Connection) -> Result<(), rusqlite::Error> {
        conn.execute(
            r#"CREATE TABLE IF NOT EXISTS automations (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                description TEXT,
                icon TEXT,
                enabled INTEGER NOT NULL DEFAULT 0,
                trusted INTEGER NOT NULL DEFAULT 0,
                trigger_type TEXT NOT NULL,
                trigger_config_json TEXT NOT NULL,
                actions_json TEXT NOT NULL,
                variables_json TEXT NOT NULL DEFAULT '[]',
                failure_policy TEXT NOT NULL DEFAULT 'stop',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                last_run_at TEXT,
                last_run_status TEXT
            )"#,
            [],
        )?;
        conn.execute(
            r#"CREATE TABLE IF NOT EXISTS automation_runs (
                id TEXT PRIMARY KEY,
                automation_id TEXT NOT NULL,
                trigger_source TEXT NOT NULL,
                status TEXT NOT NULL,
                started_at TEXT NOT NULL,
                finished_at TEXT,
                duration_ms INTEGER,
                input_json TEXT,
                error_message TEXT,
                FOREIGN KEY (automation_id) REFERENCES automations(id) ON DELETE CASCADE
            )"#,
            [],
        )?;
        conn.execute(
            r#"CREATE TABLE IF NOT EXISTS automation_run_steps (
                id TEXT PRIMARY KEY,
                run_id TEXT NOT NULL,
                action_id TEXT NOT NULL,
                action_index INTEGER NOT NULL,
                action_type TEXT NOT NULL,
                status TEXT NOT NULL,
                started_at TEXT NOT NULL,
                finished_at TEXT,
                duration_ms INTEGER,
                stdout TEXT,
                stderr TEXT,
                result_json TEXT,
                error_message TEXT,
                FOREIGN KEY (run_id) REFERENCES automation_runs(id) ON DELETE CASCADE
            )"#,
            [],
        )?;
        conn.execute(
            r#"CREATE TABLE IF NOT EXISTS automation_schedule_state (
                automation_id TEXT PRIMARY KEY,
                next_run_at TEXT NOT NULL,
                last_checked_at TEXT
            )"#,
            [],
        )?;
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_automations_enabled ON automations(enabled)",
            [],
        )?;
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_automations_trigger_type ON automations(trigger_type)",
            [],
        )?;
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_automations_updated ON automations(updated_at DESC)",
            [],
        )?;
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_automation_runs_automation ON automation_runs(automation_id, started_at DESC)",
            [],
        )?;
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_automation_runs_status ON automation_runs(status)",
            [],
        )?;
        Ok(())
    }

    pub fn create_automation(&self, input: &AutomationInput) -> Result<Automation, String> {
        let _guard = self.begin_transition()?;
        tracing::info!(
            target: "automation",
            name = %input.name,
            enabled = input.enabled,
            trusted = input.trusted,
            "Creating automation"
        );
        self.ensure_valid_input(input)?;
        self.ensure_trigger_conflicts(input, None)?;

        let now_iso = chrono::Utc::now().to_rfc3339();
        let id = uuid::Uuid::new_v4().to_string();

        {
            let conn = self.db()?;
            conn.execute(
                r#"INSERT INTO automations (
                    id, name, description, icon, enabled, trusted, trigger_type, trigger_config_json,
                    actions_json, variables_json, failure_policy, created_at, updated_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)"#,
                params![
                    id,
                    input.name,
                    input.description,
                    input.icon,
                    bool_to_sqlite(input.enabled),
                    bool_to_sqlite(input.trusted),
                    trigger_type_str(&input.trigger),
                    serde_json::to_string(&input.trigger).map_err(|e| e.to_string())?,
                    serde_json::to_string(&input.actions).map_err(|e| e.to_string())?,
                    serde_json::to_string(&input.variables).map_err(|e| e.to_string())?,
                    failure_policy_str(&input.failure_policy),
                    now_iso,
                    now_iso,
                ],
            )
            .map_err(|e| e.to_string())?;
        }

        let automation = self.get_automation(&id)?;
        if automation.enabled {
            if let Err(error) = self.register_enabled_automation(&automation) {
                self.db()?
                    .execute("DELETE FROM automations WHERE id=?1", params![id])
                    .map_err(|e| format!("{error}; create rollback failed: {e}"))?;
                return Err(error);
            }
        }

        tracing::info!(
            target: "automation",
            automation_id = %automation.id,
            name = %automation.name,
            "Automation created"
        );

        Ok(automation)
    }

    pub fn get_automation(&self, id: &str) -> Result<Automation, String> {
        let conn = self.db()?;
        conn.query_row(
            r#"SELECT
                   id, name, description, icon, enabled, trusted, trigger_config_json,
                   actions_json, variables_json, failure_policy, created_at, updated_at,
                   last_run_at, last_run_status
               FROM automations
               WHERE id = ?1"#,
            params![id],
            |row| {
                let trigger_json: String = row.get(6)?;
                let actions_json: String = row.get(7)?;
                let variables_json: String = row.get(8)?;
                let failure_policy: String = row.get(9)?;
                let last_run_status: Option<String> = row.get(13)?;
                Ok(Automation {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    description: row.get(2)?,
                    icon: row.get(3)?,
                    enabled: row.get::<_, i32>(4)? != 0,
                    trusted: row.get::<_, i32>(5)? != 0,
                    trigger: serde_json::from_str(&trigger_json).map_err(|error| {
                        rusqlite::Error::FromSqlConversionFailure(
                            6,
                            rusqlite::types::Type::Text,
                            Box::new(error),
                        )
                    })?,
                    actions: serde_json::from_str(&actions_json).map_err(|error| {
                        rusqlite::Error::FromSqlConversionFailure(
                            7,
                            rusqlite::types::Type::Text,
                            Box::new(error),
                        )
                    })?,
                    variables: serde_json::from_str(&variables_json).map_err(|error| {
                        rusqlite::Error::FromSqlConversionFailure(
                            8,
                            rusqlite::types::Type::Text,
                            Box::new(error),
                        )
                    })?,
                    failure_policy: parse_failure_policy(&failure_policy),
                    created_at: row.get(10)?,
                    updated_at: row.get(11)?,
                    last_run_at: row.get(12)?,
                    last_run_status: last_run_status.and_then(|value| parse_run_status(&value)),
                })
            },
        )
        .map_err(|e| format!("Automation '{}' not found: {}", id, e))
    }

    pub fn update_automation(
        &self,
        id: &str,
        input: &AutomationInput,
    ) -> Result<Automation, String> {
        let _guard = self.begin_transition()?;
        tracing::info!(
            target: "automation",
            automation_id = %id,
            name = %input.name,
            enabled = input.enabled,
            "Updating automation"
        );
        self.ensure_valid_input(input)?;
        self.ensure_trigger_conflicts(input, Some(id))?;

        let previous = self.get_automation(id)?;
        let now_iso = chrono::Utc::now().to_rfc3339();

        self.detach(&previous)?;

        let update_result = (|| -> Result<Automation, String> {
            let conn = self.db()?;
            conn.execute(
                r#"UPDATE automations
                   SET name = ?1,
                       description = ?2,
                       icon = ?3,
                       enabled = ?4,
                       trusted = ?5,
                       trigger_type = ?6,
                       trigger_config_json = ?7,
                       actions_json = ?8,
                       variables_json = ?9,
                       failure_policy = ?10,
                       updated_at = ?11
                   WHERE id = ?12"#,
                params![
                    input.name,
                    input.description,
                    input.icon,
                    bool_to_sqlite(input.enabled),
                    bool_to_sqlite(trust_after_edit(&previous, input)),
                    trigger_type_str(&input.trigger),
                    serde_json::to_string(&input.trigger).map_err(|e| e.to_string())?,
                    serde_json::to_string(&input.actions).map_err(|e| e.to_string())?,
                    serde_json::to_string(&input.variables).map_err(|e| e.to_string())?,
                    failure_policy_str(&input.failure_policy),
                    now_iso,
                    id,
                ],
            )
            .map_err(|e| e.to_string())?;
            drop(conn);
            let updated = self.get_automation(id)?;
            if updated.enabled {
                self.register_enabled_automation(&updated)?;
            }
            Ok(updated)
        })();

        let updated = match update_result {
            Ok(updated) => updated,
            Err(error) => {
                self.restore_automation(&previous).map_err(|rollback| {
                    format!("{}; database rollback failed: {}", error, rollback)
                })?;
                if previous.enabled {
                    return Err(self.restore_trigger(&previous, error));
                }
                return Err(error);
            }
        };

        tracing::info!(
            target: "automation",
            automation_id = %updated.id,
            name = %updated.name,
            "Automation updated"
        );

        Ok(updated)
    }

    fn restore_automation(&self, original: &Automation) -> Result<(), String> {
        let conn = self.db()?;
        conn.execute(
            r#"UPDATE automations SET name = ?1, description = ?2, icon = ?3,
               enabled = ?4, trusted = ?5, trigger_type = ?6, trigger_config_json = ?7,
               actions_json = ?8, variables_json = ?9, failure_policy = ?10, updated_at = ?11
               WHERE id = ?12"#,
            params![
                original.name,
                original.description,
                original.icon,
                bool_to_sqlite(original.enabled),
                bool_to_sqlite(original.trusted),
                trigger_type_str(&original.trigger),
                serde_json::to_string(&original.trigger).map_err(|e| e.to_string())?,
                serde_json::to_string(&original.actions).map_err(|e| e.to_string())?,
                serde_json::to_string(&original.variables).map_err(|e| e.to_string())?,
                failure_policy_str(&original.failure_policy),
                original.updated_at,
                original.id,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_automation(&self, id: &str) -> Result<(), String> {
        let _guard = self.begin_transition()?;
        let automation = self.get_automation(id)?;
        tracing::info!(
            target: "automation",
            automation_id = %automation.id,
            name = %automation.name,
            "Deleting automation"
        );
        self.detach(&automation)?;
        let deleted = self
            .db()?
            .execute("DELETE FROM automations WHERE id = ?1", params![id]);
        if let Err(e) = deleted {
            return Err(if automation.enabled {
                self.restore_trigger(&automation, e.to_string())
            } else {
                e.to_string()
            });
        }
        tracing::info!(
            target: "automation",
            automation_id = %automation.id,
            "Automation deleted"
        );
        Ok(())
    }

    pub fn duplicate_automation(&self, id: &str) -> Result<Automation, String> {
        let original = self.get_automation(id)?;
        self.create_automation(&AutomationInput {
            name: format!("{} (copy)", original.name),
            description: original.description,
            icon: original.icon,
            enabled: false,
            trusted: false,
            trigger: original.trigger,
            actions: original.actions,
            variables: original.variables,
            failure_policy: original.failure_policy,
        })
    }

    pub fn list_automations(&self) -> Result<Vec<AutomationSummary>, String> {
        self.prune_old_runs()?;
        let conn = self.db()?;
        let mut stmt = conn
            .prepare(
                r#"SELECT
                       id, name, description, icon, enabled, trusted, trigger_type,
                       trigger_config_json, actions_json, last_run_at, last_run_status, updated_at
                   FROM automations
                   ORDER BY updated_at DESC"#,
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                let trigger_json: String = row.get(7)?;
                let actions_json: String = row.get(8)?;
                let trigger: TriggerConfig =
                    serde_json::from_str(&trigger_json).map_err(|error| {
                        rusqlite::Error::FromSqlConversionFailure(
                            7,
                            rusqlite::types::Type::Text,
                            Box::new(error),
                        )
                    })?;
                let actions: Vec<AutomationAction> =
                    serde_json::from_str(&actions_json).map_err(|error| {
                        rusqlite::Error::FromSqlConversionFailure(
                            8,
                            rusqlite::types::Type::Text,
                            Box::new(error),
                        )
                    })?;
                let last_run_status: Option<String> = row.get(10)?;
                let id: String = row.get(0)?;
                Ok(AutomationSummary {
                    trigger_error: self.trigger_errors().get(&id).cloned(),
                    id,
                    name: row.get(1)?,
                    description: row.get(2)?,
                    icon: row.get(3)?,
                    enabled: row.get::<_, i32>(4)? != 0,
                    trusted: row.get::<_, i32>(5)? != 0,
                    trigger_type: row.get(6)?,
                    trigger_summary: format_trigger_summary(&trigger),
                    updated_at: row.get(11)?,
                    action_count: actions.len(),
                    last_run_at: row.get(9)?,
                    last_run_status: last_run_status.and_then(|value| parse_run_status(&value)),
                })
            })
            .map_err(|e| e.to_string())?;

        let mut summaries = Vec::new();
        for row in rows {
            summaries.push(row.map_err(|e| e.to_string())?);
        }
        Ok(summaries)
    }

    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<(), String> {
        let _guard = self.begin_transition()?;
        let automation = self.get_automation(id)?;
        if automation.enabled == enabled {
            return Ok(());
        }
        tracing::info!(
            target: "automation",
            automation_id = %id,
            enabled,
            "Setting automation enabled state"
        );

        let now_iso = chrono::Utc::now().to_rfc3339();
        {
            let conn = self.db()?;
            conn.execute(
                "UPDATE automations SET enabled = ?1, updated_at = ?2 WHERE id = ?3",
                params![bool_to_sqlite(enabled), now_iso, id],
            )
            .map_err(|e| e.to_string())?;
        }

        let mut updated = automation.clone();
        updated.enabled = enabled;
        updated.updated_at = now_iso;
        let transition = if enabled {
            self.register_enabled_automation(&updated)
        } else {
            self.unregister_enabled_automation(&automation)
        };
        if let Err(error) = transition {
            let conn = self.db()?;
            conn.execute(
                "UPDATE automations SET enabled = ?1, updated_at = ?2 WHERE id = ?3",
                params![
                    bool_to_sqlite(automation.enabled),
                    automation.updated_at,
                    id
                ],
            )
            .map_err(|rollback| format!("{}; database rollback failed: {}", error, rollback))?;
            drop(conn);
            return Err(if automation.enabled {
                self.restore_trigger(&automation, error)
            } else {
                error
            });
        }

        Ok(())
    }

    pub async fn run_automation(
        &self,
        id: String,
        input: Option<String>,
        revision: Option<String>,
    ) -> Result<AutomationRun, String> {
        let manager = self.clone();
        self.transition
            .start(move || manager.run(&id, Origin::Manual(revision.as_deref()), input))
            .await?
    }

    pub async fn run_typed(
        &self,
        id: String,
        alias: String,
        revision: String,
    ) -> Result<AutomationRun, String> {
        let manager = self.clone();
        self.transition
            .start(move || {
                manager.run(
                    &id,
                    Origin::Typed {
                        alias: &alias,
                        revision: &revision,
                    },
                    None,
                )
            })
            .await?
    }

    pub async fn run_hotkey(&self, id: String, revision: String) -> Result<AutomationRun, String> {
        let manager = self.clone();
        self.transition
            .start(move || manager.run(&id, Origin::Hotkey(&revision), None))
            .await?
    }

    // Local dispatch acquires the gate before reading the workflow and its approval.
    pub(crate) fn run_command_locked(
        &self,
        id: &str,
        revision: &str,
    ) -> Result<AutomationRun, String> {
        self.run(id, Origin::Command(revision), None)
    }

    fn run(
        &self,
        id: &str,
        origin: Origin<'_>,
        input: Option<String>,
    ) -> Result<AutomationRun, String> {
        let trigger_source = origin.name();
        let automation = self.get_automation(id)?;
        let approved_apps = origin.validate(&automation, &self.automation_settings())?;
        let run_id = uuid::Uuid::new_v4().to_string();
        let started_at = chrono::Utc::now().to_rfc3339();
        // Resolve only the desktop context that the saved actions reference.
        // In particular a shortcut containing a delay must never read a selection.
        let fields = if matches!(origin, Origin::Command(_)) {
            String::new()
        } else {
            serde_json::to_string(&automation.actions).map_err(|e| e.to_string())?
        };
        let clipboard = fields
            .contains("{clipboard}")
            .then(|| {
                arboard::Clipboard::new()
                    .ok()
                    .and_then(|mut clipboard| clipboard.get_text().ok())
            })
            .flatten();
        let selection = fields
            .contains("{selection}")
            .then(get_text)
            .filter(|text| !text.trim().is_empty());
        let latest_download_path = fields
            .contains("{download.latest.path}")
            .then(|| {
                downloads::downloads_get_latest()
                    .ok()
                    .flatten()
                    .filter(|item| item.is_complete && std::path::Path::new(&item.path).is_file())
                    .map(|item| item.path)
            })
            .flatten();
        tracing::debug!(
            target: "automation",
            automation_id = %id,
            run_id = %run_id,
            trigger_source = %trigger_source,
            has_clipboard = clipboard.is_some(),
            has_selection = selection.is_some(),
            has_latest_download = latest_download_path.is_some(),
            "Resolved initial automation context"
        );
        let context = resolve_initial_context(
            id,
            &run_id,
            trigger_source,
            automation.trusted,
            input,
            clipboard,
            selection,
            latest_download_path,
        );

        {
            let conn = self.db()?;
            engine::create_run_record(&conn, id, &run_id, trigger_source)?;
        }

        let db = self.db.clone();
        let app_handle = self.app_handle.clone();
        let automation_clone = automation.clone();
        let running_tasks = self.running_tasks.clone();
        let run_id_for_task = run_id.clone();
        let (abort_handle, abort_registration) = AbortHandle::new_pair();
        self.running_tasks
            .lock()
            .map_err(|e| format!("Mutex poisoned: {}", e))?
            .insert(run_id.clone(), abort_handle);

        let _ = self.app_handle.emit(
            "automation-run-updated",
            serde_json::json!({
                "automationId": id,
                "runId": run_id,
                "status": "running"
            }),
        );

        tauri::async_runtime::spawn(async move {
            let future = Abortable::new(
                async move {
                    engine::execute_run(app_handle, db, automation_clone, context, approved_apps)
                        .await;
                },
                abort_registration,
            );
            let _ = future.await;
            if let Ok(mut tasks) = running_tasks.lock() {
                tasks.remove(&run_id_for_task);
            }
            tracing::debug!(
                target: "automation",
                run_id = %run_id_for_task,
                "Automation run task cleaned up"
            );
        });

        Ok(AutomationRun {
            id: run_id,
            automation_id: id.to_string(),
            trigger_source: trigger_source.to_string(),
            status: RunStatus::Running,
            started_at,
            finished_at: None,
            duration_ms: None,
            error_message: None,
            steps: vec![],
        })
    }

    pub fn cancel_run(&self, run_id: &str) -> Result<(), String> {
        tracing::info!(
            target: "automation",
            run_id = %run_id,
            "Cancelling automation run"
        );
        if let Ok(mut tasks) = self.running_tasks.lock() {
            if let Some(handle) = tasks.remove(run_id) {
                handle.abort();
            }
        }

        let conn = self.db()?;
        let automation_id: String = conn
            .query_row(
                "SELECT automation_id FROM automation_runs WHERE id = ?1",
                params![run_id],
                |row| row.get(0),
            )
            .map_err(|e| format!("Run '{}' not found: {}", run_id, e))?;
        if !engine::cancel_run_record(&conn, run_id)? {
            tracing::debug!(
                target: "automation",
                run_id = %run_id,
                "Automation run already terminal; cancel skipped"
            );
            return Ok(());
        }
        engine::update_automation_last_run(&conn, &automation_id, "Cancelled")?;
        let _ = self.app_handle.emit(
            "automation-run-updated",
            serde_json::json!({
                "automationId": automation_id,
                "runId": run_id,
                "status": "cancelled",
                "errorMessage": "Run cancelled"
            }),
        );
        Ok(())
    }

    pub fn command_status(&self, run_id: &str) -> Result<(String, RunStatus), String> {
        self.db()?.query_row(
            "SELECT automation_id, status FROM automation_runs WHERE id=?1 AND trigger_source='command'",
            params![run_id], |row| Ok((row.get(0)?, parse_run_status(&row.get::<_,String>(1)?).unwrap_or(RunStatus::Failed)))
        ).map_err(|_| "Run unavailable".to_owned())
    }

    pub fn get_runs(
        &self,
        automation_id: Option<&str>,
        limit: u32,
    ) -> Result<Vec<AutomationRunSummary>, String> {
        self.prune_old_runs()?;
        let conn = self.db()?;
        let mut runs = Vec::new();
        if let Some(id) = automation_id {
            let mut stmt = conn
                .prepare(
                    r#"SELECT id, automation_id, trigger_source, status, started_at, finished_at, duration_ms, error_message
                       FROM automation_runs
                       WHERE automation_id = ?1
                       ORDER BY started_at DESC
                       LIMIT ?2"#,
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![id, limit], |row| {
                    Ok(AutomationRunSummary {
                        id: row.get(0)?,
                        automation_id: row.get(1)?,
                        trigger_source: row.get(2)?,
                        status: parse_run_status(&row.get::<_, String>(3)?)
                            .unwrap_or(RunStatus::Failed),
                        started_at: row.get(4)?,
                        finished_at: row.get(5)?,
                        duration_ms: row.get(6)?,
                        error_message: row.get(7)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for row in rows {
                runs.push(row.map_err(|e| e.to_string())?);
            }
        } else {
            let mut stmt = conn
                .prepare(
                    r#"SELECT id, automation_id, trigger_source, status, started_at, finished_at, duration_ms, error_message
                       FROM automation_runs
                       ORDER BY started_at DESC
                       LIMIT ?1"#,
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![limit], |row| {
                    Ok(AutomationRunSummary {
                        id: row.get(0)?,
                        automation_id: row.get(1)?,
                        trigger_source: row.get(2)?,
                        status: parse_run_status(&row.get::<_, String>(3)?)
                            .unwrap_or(RunStatus::Failed),
                        started_at: row.get(4)?,
                        finished_at: row.get(5)?,
                        duration_ms: row.get(6)?,
                        error_message: row.get(7)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for row in rows {
                runs.push(row.map_err(|e| e.to_string())?);
            }
        }
        Ok(runs)
    }

    pub fn get_run(&self, run_id: &str) -> Result<AutomationRun, String> {
        self.prune_old_runs()?;
        let conn = self.db()?;
        let mut stmt = conn
            .prepare(
                r#"SELECT id, automation_id, trigger_source, status, started_at, finished_at, duration_ms, error_message
                   FROM automation_runs
                   WHERE id = ?1"#,
            )
            .map_err(|e| e.to_string())?;
        let run = stmt
            .query_row(params![run_id], |row| {
                Ok(AutomationRun {
                    id: row.get(0)?,
                    automation_id: row.get(1)?,
                    trigger_source: row.get(2)?,
                    status: parse_run_status(&row.get::<_, String>(3)?)
                        .unwrap_or(RunStatus::Failed),
                    started_at: row.get(4)?,
                    finished_at: row.get(5)?,
                    duration_ms: row.get(6)?,
                    error_message: row.get(7)?,
                    steps: vec![],
                })
            })
            .map_err(|e| format!("Run '{}' not found: {}", run_id, e))?;

        let mut step_stmt = conn
            .prepare(
                r#"SELECT id, run_id, action_id, action_index, action_type, status, started_at, finished_at, duration_ms, stdout, stderr, error_message, result_json
                   FROM automation_run_steps
                   WHERE run_id = ?1
                   ORDER BY action_index"#,
            )
            .map_err(|e| e.to_string())?;
        let step_rows = step_stmt
            .query_map(params![run_id], |row| {
                Ok(AutomationRunStep {
                    id: row.get(0)?,
                    run_id: row.get(1)?,
                    action_id: row.get(2)?,
                    action_index: row.get(3)?,
                    action_type: {
                        let stored: String = row.get(4)?;
                        if stored.starts_with('{') {
                            serde_json::from_str::<ActionType>(&stored)
                                .ok()
                                .map(|action| super::actions::action_type_name(&action))
                                .unwrap_or("unknown")
                                .to_owned()
                        } else {
                            stored
                        }
                    },
                    status: parse_run_status(&row.get::<_, String>(5)?)
                        .unwrap_or(RunStatus::Failed),
                    started_at: row.get(6)?,
                    finished_at: row.get(7)?,
                    duration_ms: row.get(8)?,
                    exit_code: row
                        .get::<_, Option<String>>(12)?
                        .and_then(|data| serde_json::from_str::<serde_json::Value>(&data).ok())
                        .and_then(|value| value.get("exitCode")?.as_u64()?.try_into().ok()),
                    stdout: row.get(9)?,
                    stderr: row.get(10)?,
                    error_message: row.get(11)?,
                })
            })
            .map_err(|e| e.to_string())?;

        let mut steps = Vec::new();
        for row in step_rows {
            steps.push(row.map_err(|e| e.to_string())?);
        }

        Ok(AutomationRun { steps, ..run })
    }

    pub fn export_automations(&self, ids: Vec<String>) -> Result<String, String> {
        let mut automations = Vec::new();
        for id in ids {
            automations.push(self.get_automation(&id)?);
        }
        serde_json::to_string_pretty(&serde_json::json!({
            "schemaVersion": 1,
            "exportedAt": chrono::Utc::now().to_rfc3339(),
            "source": "flare",
            "automations": automations,
        }))
        .map_err(|e| e.to_string())
    }

    pub fn import_automations(
        &self,
        payload: &str,
        _trust: bool,
    ) -> Result<Vec<AutomationSummary>, String> {
        let _guard = self.begin_transition()?;
        let inputs = parse_import_batch(payload)?;
        for (index, input) in inputs.iter().enumerate() {
            let position = index + 1;
            self.ensure_valid_input(input)
                .map_err(|error| format!("Import item {}: {}", position, error))?;
            self.ensure_trigger_conflicts(input, None).map_err(|_| {
                format!(
                    "Import item {}: trigger conflicts with a reserved or existing binding",
                    position
                )
            })?;
        }
        let now_iso = chrono::Utc::now().to_rfc3339();
        let conn = self.db()?;
        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
        // Recheck conflicts while holding the transaction so a batch never
        // commits against a workflow binding that appeared during preflight.
        let mut existing_triggers = Vec::new();
        {
            let mut stmt = tx
                .prepare("SELECT trigger_config_json FROM automations")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            for row in rows {
                let json = row.map_err(|e| e.to_string())?;
                let trigger: TriggerConfig = serde_json::from_str(&json).map_err(|_| {
                    "Import failed: stored trigger configuration is invalid".to_string()
                })?;
                existing_triggers.push(trigger);
            }
        }
        for (index, input) in inputs.iter().enumerate() {
            if existing_triggers
                .iter()
                .chain(inputs[..index].iter().map(|item| &item.trigger))
                .any(|existing| triggers_conflict(existing, &input.trigger))
            {
                return Err(format!(
                    "Import item {}: trigger conflicts with an existing or imported workflow",
                    index + 1
                ));
            }
        }

        let imported = insert_import_batch(&tx, &inputs, &now_iso)?;
        tx.commit()
            .map_err(|_| "Import failed: could not commit batch".to_string())?;
        drop(conn);
        let imported = imported
            .iter()
            .map(|automation| self.summary_from_automation(automation))
            .collect();
        Ok(imported)
    }

    pub fn preview_automation(
        &self,
        input: &AutomationInput,
        samples: super::preview::Samples,
    ) -> super::preview::Preview {
        let settings = self.automation_settings();
        super::preview::inspect(
            input,
            samples,
            settings.automation_confirm_process_by_default,
            self.validate_structure(input, &settings),
        )
    }

    pub fn validate_automation(&self, input: &AutomationInput) -> AutomationValidationResult {
        self.preview_automation(input, Default::default())
            .validation
    }

    fn validate_structure(
        &self,
        input: &AutomationInput,
        settings: &AppSettings,
    ) -> AutomationValidationResult {
        let mut errors = Vec::new();
        let mut warnings = Vec::new();
        let mut action_ids = HashSet::new();

        if input.name.trim().is_empty() {
            errors.push(AutomationValidationError {
                path: "name".into(),
                message: "Name is required".into(),
            });
        }

        if input.actions.is_empty() {
            errors.push(AutomationValidationError {
                path: "actions".into(),
                message: "At least one action is required".into(),
            });
        }

        for (index, action) in input.actions.iter().enumerate() {
            if action.id.trim().is_empty() {
                errors.push(AutomationValidationError {
                    path: format!("actions[{}].id", index),
                    message: "Action ID is required".into(),
                });
            } else if !action_ids.insert(action.id.clone()) {
                errors.push(AutomationValidationError {
                    path: format!("actions[{}].id", index),
                    message: "Action IDs must be unique".into(),
                });
            }

            match &action.action_type {
                ActionType::Delay { milliseconds } if *milliseconds > 300_000 => {
                    errors.push(AutomationValidationError {
                        path: format!("actions[{}].milliseconds", index),
                        message: "Delay cannot exceed 300000 ms".into(),
                    });
                }
                ActionType::Delay { milliseconds } if *milliseconds == 0 => {
                    warnings.push(AutomationValidationWarning {
                        path: format!("actions[{}].milliseconds", index),
                        message: "Zero delay has no effect".into(),
                    });
                }
                ActionType::Shell {
                    command,
                    timeout_ms,
                    ..
                } => {
                    let max_shell_timeout_ms =
                        settings.automation_max_shell_timeout_ms.max(1) as u32;
                    if command.trim().is_empty() {
                        errors.push(AutomationValidationError {
                            path: format!("actions[{}].command", index),
                            message: "Shell command is required".into(),
                        });
                    }
                    if *timeout_ms == 0 {
                        errors.push(AutomationValidationError {
                            path: format!("actions[{}].timeoutMs", index),
                            message: "Shell timeout must be at least 1 ms".into(),
                        });
                    }
                    if *timeout_ms > max_shell_timeout_ms {
                        errors.push(AutomationValidationError {
                            path: format!("actions[{}].timeoutMs", index),
                            message: format!(
                                "Shell timeout cannot exceed {} ms",
                                max_shell_timeout_ms
                            ),
                        });
                    }
                }
                ActionType::KeyCombo { keys } if keys.is_empty() => {
                    errors.push(AutomationValidationError {
                        path: format!("actions[{}].keys", index),
                        message: "Key combo requires at least one key".into(),
                    });
                }
                ActionType::Process {
                    command: ProcessCommand::KillProcessOnPort { port },
                } if !(1..=65535).contains(port) => {
                    errors.push(AutomationValidationError {
                        path: format!("actions[{index}].command.port"),
                        message: "Port must be between 1 and 65535".into(),
                    });
                }
                ActionType::Process {
                    command: ProcessCommand::KillProcessByPid { pid },
                } if *pid == 0 || *pid > i32::MAX as u32 => {
                    errors.push(AutomationValidationError {
                        path: format!("actions[{index}].command.pid"),
                        message: "A positive process ID is required".into(),
                    });
                }
                ActionType::Open { target, .. } if target.trim().is_empty() => {
                    errors.push(AutomationValidationError {
                        path: format!("actions[{}].target", index),
                        message: "Open target is required".into(),
                    });
                }
                _ => {}
            }
        }

        match &input.trigger {
            TriggerConfig::Hotkey {
                hotkey,
                modifiers,
                key,
            } => {
                if !(1..=15).contains(modifiers) {
                    errors.push(AutomationValidationError {
                        path: "trigger.modifiers".into(),
                        message: "Use a supported hotkey modifier".into(),
                    });
                }
                if hotkey.trim().is_empty() {
                    errors.push(AutomationValidationError {
                        path: "trigger.hotkey".into(),
                        message: "Hotkey is required".into(),
                    });
                }
                if hotkey_manager::string_to_code(key).is_none() {
                    errors.push(AutomationValidationError {
                        path: "trigger.key".into(),
                        message: "Unsupported hotkey key".into(),
                    });
                }
                if let Some(manager) = self.app_handle.try_state::<hotkey_manager::HotkeyManager>()
                {
                    if let Ok(Some(existing)) = manager.detect_conflict(*modifiers as u8, key) {
                        warnings.push(AutomationValidationWarning {
                            path: "trigger.hotkey".into(),
                            message: format!(
                                "Hotkey conflicts with existing command '{}'",
                                existing
                            ),
                        });
                    }
                }
            }
            TriggerConfig::Typed { alias } => {
                if alias.trim().is_empty() {
                    errors.push(AutomationValidationError {
                        path: "trigger.alias".into(),
                        message: "Typed alias is required".into(),
                    });
                } else if alias.chars().any(char::is_whitespace) {
                    errors.push(AutomationValidationError {
                        path: "trigger.alias".into(),
                        message: "Typed alias cannot contain whitespace".into(),
                    });
                } else if let Some(manager) = self.app_handle.try_state::<AliasManager>() {
                    if let Ok(existing) = manager.get_all() {
                        if let Some(command_id) = existing.get(alias) {
                            warnings.push(AutomationValidationWarning {
                                path: "trigger.alias".into(),
                                message: format!("Alias currently points to '{}'", command_id),
                            });
                        }
                    }
                }
            }
            TriggerConfig::Schedule { schedule } => {
                match schedule {
                    ScheduleConfig::Interval { seconds } => {
                        if *seconds == 0 {
                            errors.push(AutomationValidationError {
                                path: "trigger.schedule.seconds".into(),
                                message: "Interval seconds must be greater than 0".into(),
                            });
                        }
                    }
                    ScheduleConfig::Daily { time } => {
                        if !is_valid_hhmm(time) {
                            errors.push(AutomationValidationError {
                                path: "trigger.schedule.time".into(),
                                message: "Daily schedule time must be HH:MM (24-hour)".into(),
                            });
                        }
                    }
                    ScheduleConfig::Weekly { day_of_week, time } => {
                        if *day_of_week > 6 {
                            errors.push(AutomationValidationError {
                                path: "trigger.schedule.dayOfWeek".into(),
                                message:
                                    "Weekly dayOfWeek must be between 0 (Monday) and 6 (Sunday)"
                                        .into(),
                            });
                        }
                        if !is_valid_hhmm(time) {
                            errors.push(AutomationValidationError {
                                path: "trigger.schedule.time".into(),
                                message: "Weekly schedule time must be HH:MM (24-hour)".into(),
                            });
                        }
                    }
                }
                if schedules::calculate_next_run(schedule).is_none() {
                    warnings.push(AutomationValidationWarning {
                        path: "trigger.schedule".into(),
                        message: "Could not calculate next run time; check schedule config".into(),
                    });
                }
            }
            TriggerConfig::Manual => {}
        }

        AutomationValidationResult {
            valid: errors.is_empty(),
            errors,
            warnings,
            risk_level: AutomationRiskLevel::Safe,
        }
    }

    fn enabled_automations(&self) -> Result<Vec<Automation>, String> {
        let ids = {
            let conn = self.db()?;
            let mut stmt = conn
                .prepare("SELECT id FROM automations WHERE enabled = 1")
                .map_err(|e| e.to_string())?;
            let ids = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            ids
        };

        let mut automations = Vec::with_capacity(ids.len());
        for id in ids {
            automations.push(self.get_automation(&id)?);
        }
        Ok(automations)
    }

    fn register_enabled_automation(&self, automation: &Automation) -> Result<(), String> {
        self.register_trigger(automation)?;
        self.trigger_errors().remove(&automation.id);
        Ok(())
    }

    fn register_trigger(&self, automation: &Automation) -> Result<(), String> {
        if !self.automation_settings().automation_engine_enabled {
            return Ok(());
        }
        tracing::debug!(
            target: "automation",
            automation_id = %automation.id,
            trigger = %trigger_type_str(&automation.trigger),
            "Registering enabled automation"
        );
        match &automation.trigger {
            TriggerConfig::Manual => Ok(()),
            TriggerConfig::Hotkey { modifiers, key, .. } => triggers::register_hotkey(
                &self.app_handle,
                &automation.id,
                *modifiers,
                key,
                &automation.updated_at,
            ),
            TriggerConfig::Typed { .. } => {
                if !self.automation_settings().automation_enable_typed_triggers {
                    return Ok(());
                }
                Ok(())
            }
            TriggerConfig::Schedule { schedule } => {
                if !self
                    .automation_settings()
                    .automation_enable_schedule_triggers
                {
                    return Ok(());
                }
                self.spawn_schedule_task(&automation.id, schedule, automation.updated_at.clone())
            }
        }
    }

    fn unregister_enabled_automation(&self, automation: &Automation) -> Result<(), String> {
        self.unregister_trigger(automation)?;
        self.trigger_errors().remove(&automation.id);
        Ok(())
    }

    fn unregister_trigger(&self, automation: &Automation) -> Result<(), String> {
        tracing::debug!(
            target: "automation",
            automation_id = %automation.id,
            trigger = %trigger_type_str(&automation.trigger),
            "Unregistering enabled automation"
        );
        match &automation.trigger {
            TriggerConfig::Manual => Ok(()),
            TriggerConfig::Hotkey { .. } => {
                triggers::unregister_hotkey(&self.app_handle, &automation.id)
            }
            TriggerConfig::Typed { .. } => Ok(()),
            TriggerConfig::Schedule { .. } => {
                if let Ok(mut schedules) = self.scheduled_tasks.lock() {
                    if let Some(handle) = schedules.remove(&automation.id) {
                        handle.abort();
                    }
                }
                let conn = self.db()?;
                conn.execute(
                    "DELETE FROM automation_schedule_state WHERE automation_id = ?1",
                    params![automation.id],
                )
                .map_err(|e| e.to_string())?;
                Ok(())
            }
        }
    }

    fn spawn_schedule_task(
        &self,
        automation_id: &str,
        schedule: &ScheduleConfig,
        revision: String,
    ) -> Result<(), String> {
        tracing::info!(
            target: "automation",
            automation_id = %automation_id,
            schedule = ?schedule,
            "Spawning automation schedule task"
        );
        if let Ok(mut tasks) = self.scheduled_tasks.lock() {
            if let Some(handle) = tasks.remove(automation_id) {
                handle.abort();
            }
        }

        let automation_id = automation_id.to_string();
        let schedule = schedule.clone();
        let db = self.db.clone();
        let app_handle = self.app_handle.clone();

        let automation_id_for_task = automation_id.clone();
        let task = tauri::async_runtime::spawn(async move {
            let mut next_run = read_saved_next_run_at(&db, &automation_id_for_task)
                .and_then(|saved| {
                    schedules::normalize_scheduled_run(&schedule, saved, chrono::Utc::now())
                })
                .or_else(|| schedules::next_run_at(&schedule));

            loop {
                let now = chrono::Utc::now();
                let scheduled_at = match next_run
                    .and_then(|next| schedules::normalize_scheduled_run(&schedule, next, now))
                {
                    Some(next) => next,
                    None => {
                        tracing::warn!(
                            target: "automation",
                            automation_id = %automation_id_for_task,
                            "Invalid schedule config"
                        );
                        break;
                    }
                };

                tracing::debug!(
                    target: "automation",
                    automation_id = %automation_id_for_task,
                    next_run_at = %scheduled_at.to_rfc3339(),
                    "Automation schedule waiting for next run"
                );

                if let Ok(conn) = db.lock() {
                    let _ = conn.execute(
                        r#"INSERT INTO automation_schedule_state (automation_id, next_run_at, last_checked_at)
                           SELECT ?1, ?2, ?3 WHERE EXISTS (SELECT 1 FROM automations
                               WHERE id = ?1 AND enabled = 1 AND updated_at = ?4)
                           ON CONFLICT(automation_id) DO UPDATE SET next_run_at = excluded.next_run_at, last_checked_at = excluded.last_checked_at"#,
                        params![
                            &automation_id_for_task,
                            scheduled_at.to_rfc3339(),
                            chrono::Utc::now().to_rfc3339(),
                            revision,
                        ],
                    );
                }

                if scheduled_at > now {
                    tokio::time::sleep(schedules::duration_until(scheduled_at)).await;
                }

                let manager = app_handle.state::<AutomationManager>().inner().clone();
                let gate = manager.transition.clone();
                let id = automation_id_for_task.clone();
                let expected = revision.clone();
                let result = gate
                    .start(move || manager.run(&id, Origin::Schedule(&expected), None))
                    .await;
                if let Err(error) = result.and_then(|run| run) {
                    tracing::error!(
                        target: "automation",
                        automation_id = %automation_id_for_task,
                        error = %error,
                        "Failed to run scheduled automation"
                    );
                }

                next_run = schedules::next_run_after(&schedule, chrono::Utc::now());
            }

            // The owner removes the handle. A replaced task must not remove its successor.
            tracing::debug!(
                target: "automation",
                automation_id = %automation_id_for_task,
                "Automation schedule task exited"
            );
        });

        self.scheduled_tasks
            .lock()
            .map_err(|e| format!("Mutex poisoned: {}", e))?
            .insert(automation_id.to_string(), task);

        Ok(())
    }

    fn summary_from_automation(&self, automation: &Automation) -> AutomationSummary {
        AutomationSummary {
            trigger_error: self.trigger_errors().get(&automation.id).cloned(),
            id: automation.id.clone(),
            name: automation.name.clone(),
            description: automation.description.clone(),
            icon: automation.icon.clone(),
            enabled: automation.enabled,
            trusted: automation.trusted,
            trigger_type: trigger_type_str(&automation.trigger).to_string(),
            trigger_summary: format_trigger_summary(&automation.trigger),
            updated_at: automation.updated_at.clone(),
            action_count: automation.actions.len(),
            last_run_at: automation.last_run_at.clone(),
            last_run_status: automation.last_run_status.clone(),
        }
    }

    fn ensure_valid_input(&self, input: &AutomationInput) -> Result<(), String> {
        let validation = self.validate_automation(input);
        if validation.valid {
            return Ok(());
        }

        let error_list = validation
            .errors
            .iter()
            .map(|issue| format!("{}: {}", issue.path, issue.message))
            .collect::<Vec<_>>()
            .join("; ");
        Err(format!("Validation failed: {}", error_list))
    }

    fn automation_settings(&self) -> AppSettings {
        if let Some(manager) = self.app_handle.try_state::<SettingsManager>() {
            if let Ok(settings) = manager.get_settings() {
                return settings;
            }
        }
        // Missing or invalid policy must never silently enable background work.
        AppSettings {
            automation_engine_enabled: false,
            ..AppSettings::default()
        }
    }

    fn prune_old_runs(&self) -> Result<(), String> {
        let days = self
            .automation_settings()
            .automation_run_log_retention_days
            .max(1);
        let cutoff = (chrono::Utc::now() - chrono::Duration::days(days as i64)).to_rfc3339();
        let conn = self.db()?;
        conn.execute(
            "DELETE FROM automation_run_steps WHERE run_id IN (SELECT id FROM automation_runs WHERE started_at < ?1)",
            params![cutoff.clone()],
        )
        .map_err(|e| e.to_string())?;
        conn.execute(
            "DELETE FROM automation_runs WHERE started_at < ?1",
            params![cutoff],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn ensure_trigger_conflicts(
        &self,
        input: &AutomationInput,
        excluded_automation_id: Option<&str>,
    ) -> Result<(), String> {
        match &input.trigger {
            TriggerConfig::Typed { alias } => {
                let normalized = alias.trim().to_ascii_lowercase();
                if normalized.is_empty() {
                    return Ok(());
                }

                if is_reserved_typed_keyword(&normalized) {
                    return Err(format!(
                        "Validation failed: trigger.alias: '{}' is reserved",
                        alias
                    ));
                }

                if let Some(alias_manager) = self.app_handle.try_state::<AliasManager>() {
                    let aliases = alias_manager.get_all().map_err(|e| e.to_string())?;
                    if let Some(existing_command) = aliases.get(alias.trim()) {
                        let own_legacy_command = excluded_automation_id
                            .map(triggers::automation_command_id)
                            .unwrap_or_default();
                        if *existing_command != own_legacy_command {
                            return Err(format!(
                                "Validation failed: trigger.alias: '{}' conflicts with existing alias '{}'",
                                alias, existing_command
                            ));
                        }
                    }
                }

                let conn = self.db()?;
                let mut stmt = conn
                    .prepare("SELECT id, trigger_config_json FROM automations")
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map([], |row| {
                        let id: String = row.get(0)?;
                        let trigger_json: String = row.get(1)?;
                        Ok((id, trigger_json))
                    })
                    .map_err(|e| e.to_string())?;

                for row in rows {
                    let (existing_id, trigger_json) = row.map_err(|e| e.to_string())?;
                    if excluded_automation_id == Some(existing_id.as_str()) {
                        continue;
                    }
                    let trigger: TriggerConfig = serde_json::from_str(&trigger_json)
                        .map_err(|e| format!("Failed to parse trigger '{}': {}", existing_id, e))?;
                    if let TriggerConfig::Typed {
                        alias: existing_alias,
                    } = trigger
                    {
                        if existing_alias.trim().eq_ignore_ascii_case(alias.trim()) {
                            return Err(format!(
                                "Validation failed: trigger.alias: '{}' is already used by automation '{}'",
                                alias, existing_id
                            ));
                        }
                    }
                }
            }
            TriggerConfig::Hotkey { modifiers, key, .. } => {
                if let Some(manager) = self.app_handle.try_state::<hotkey_manager::HotkeyManager>()
                {
                    if let Ok(Some(existing)) = manager.detect_conflict(*modifiers as u8, key) {
                        let own_command = excluded_automation_id
                            .map(triggers::automation_command_id)
                            .unwrap_or_default();
                        if existing == own_command {
                            return Ok(());
                        }
                        return Err(format!(
                            "Validation failed: trigger.hotkey: conflicts with '{}'",
                            existing
                        ));
                    }
                }
            }
            _ => {}
        }

        Ok(())
    }
}

fn parse_import_batch(payload: &str) -> Result<Vec<AutomationInput>, String> {
    let parsed: serde_json::Value = serde_json::from_str(payload)
        .map_err(|_| "Import failed: invalid JSON document".to_string())?;
    if parsed
        .get("schemaVersion")
        .and_then(serde_json::Value::as_u64)
        != Some(1)
    {
        return Err("Import failed: schemaVersion must be 1".into());
    }
    let values = parsed
        .get("automations")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "Import failed: missing automations array".to_string())?;
    if values.is_empty() {
        return Err("Import failed: automations array must not be empty".into());
    }

    let mut inputs = Vec::with_capacity(values.len());
    let mut source_ids = HashSet::new();
    for (index, item) in values.iter().enumerate() {
        let position = index + 1;
        let automation: Automation = serde_json::from_value(item.clone())
            .map_err(|_| format!("Import item {}: invalid workflow record", position))?;
        if automation.id.trim().is_empty() || !source_ids.insert(automation.id.clone()) {
            return Err(format!(
                "Import item {}: missing or duplicate workflow ID",
                position
            ));
        }
        let input = AutomationInput {
            name: automation.name,
            description: automation.description,
            icon: automation.icon,
            // Imported files cannot enable or trust a workflow.
            enabled: false,
            trusted: false,
            trigger: automation.trigger,
            actions: automation.actions,
            variables: automation.variables,
            failure_policy: automation.failure_policy,
        };
        inputs.push(input);
    }
    Ok(inputs)
}

fn triggers_conflict(left: &TriggerConfig, right: &TriggerConfig) -> bool {
    match (left, right) {
        (TriggerConfig::Typed { alias: left }, TriggerConfig::Typed { alias: right }) => {
            left.trim().eq_ignore_ascii_case(right.trim())
        }
        (
            TriggerConfig::Hotkey {
                modifiers: left_modifiers,
                key: left_key,
                ..
            },
            TriggerConfig::Hotkey {
                modifiers: right_modifiers,
                key: right_key,
                ..
            },
        ) => {
            left_modifiers == right_modifiers
                && left_key.trim().eq_ignore_ascii_case(right_key.trim())
        }
        _ => false,
    }
}

fn insert_import_batch(
    tx: &rusqlite::Transaction<'_>,
    inputs: &[AutomationInput],
    now_iso: &str,
) -> Result<Vec<Automation>, String> {
    let mut imported = Vec::with_capacity(inputs.len());
    for (index, input) in inputs.iter().enumerate() {
        let id = uuid::Uuid::new_v4().to_string();
        tx.execute(
            r#"INSERT INTO automations (
                id, name, description, icon, enabled, trusted, trigger_type, trigger_config_json,
                actions_json, variables_json, failure_policy, created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, 0, 0, ?5, ?6, ?7, ?8, ?9, ?10, ?10)"#,
            params![
                id,
                input.name,
                input.description,
                input.icon,
                trigger_type_str(&input.trigger),
                serde_json::to_string(&input.trigger)
                    .map_err(|_| format!("Import item {}: invalid trigger", index + 1))?,
                serde_json::to_string(&input.actions)
                    .map_err(|_| format!("Import item {}: invalid actions", index + 1))?,
                serde_json::to_string(&input.variables)
                    .map_err(|_| format!("Import item {}: invalid variables", index + 1))?,
                failure_policy_str(&input.failure_policy),
                now_iso,
            ],
        )
        .map_err(|_| format!("Import item {}: could not save workflow", index + 1))?;
        imported.push(Automation {
            id,
            name: input.name.clone(),
            description: input.description.clone(),
            icon: input.icon.clone(),
            enabled: false,
            trusted: false,
            trigger: input.trigger.clone(),
            actions: input.actions.clone(),
            variables: input.variables.clone(),
            failure_policy: input.failure_policy.clone(),
            created_at: now_iso.to_string(),
            updated_at: now_iso.to_string(),
            last_run_at: None,
            last_run_status: None,
        });
    }
    Ok(imported)
}

fn trigger_type_str(trigger: &TriggerConfig) -> &'static str {
    match trigger {
        TriggerConfig::Manual => "manual",
        TriggerConfig::Hotkey { .. } => "hotkey",
        TriggerConfig::Typed { .. } => "typed",
        TriggerConfig::Schedule { .. } => "schedule",
    }
}

fn failure_policy_str(policy: &FailurePolicy) -> &'static str {
    match policy {
        FailurePolicy::Stop => "stop",
        FailurePolicy::Continue => "continue",
        FailurePolicy::Ask => "ask",
    }
}

fn parse_failure_policy(policy: &str) -> FailurePolicy {
    match policy {
        "continue" => FailurePolicy::Continue,
        "ask" => FailurePolicy::Ask,
        _ => FailurePolicy::Stop,
    }
}

fn format_trigger_summary(trigger: &TriggerConfig) -> String {
    match trigger {
        TriggerConfig::Manual => "Manual".to_string(),
        TriggerConfig::Hotkey { hotkey, .. } => hotkey.clone(),
        TriggerConfig::Typed { alias } => format!("Alias: {}", alias),
        TriggerConfig::Schedule { schedule } => match schedule {
            ScheduleConfig::Interval { seconds } => format!("Every {}s", seconds),
            ScheduleConfig::Daily { time } => format!("Daily at {}", time),
            ScheduleConfig::Weekly { day_of_week, time } => {
                format!("Weekly on {} at {}", day_name(*day_of_week), time)
            }
        },
    }
}

fn day_name(day_of_week: u32) -> &'static str {
    match day_of_week {
        0 => "Monday",
        1 => "Tuesday",
        2 => "Wednesday",
        3 => "Thursday",
        4 => "Friday",
        5 => "Saturday",
        6 => "Sunday",
        _ => "Unknown",
    }
}

fn is_valid_hhmm(value: &str) -> bool {
    let mut parts = value.split(':');
    let (Some(hour), Some(minute), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };

    let Ok(hour) = hour.parse::<u32>() else {
        return false;
    };
    let Ok(minute) = minute.parse::<u32>() else {
        return false;
    };

    hour <= 23 && minute <= 59
}

fn trust_after_edit(previous: &Automation, input: &AutomationInput) -> bool {
    input.trusted
        && previous.actions == input.actions
        && previous.trigger == input.trigger
        && previous.variables == input.variables
        && previous.failure_policy == input.failure_policy
}

fn bool_to_sqlite(value: bool) -> i32 {
    if value {
        1
    } else {
        0
    }
}

fn is_reserved_typed_keyword(alias: &str) -> bool {
    matches!(
        alias,
        "settings"
            | "store"
            | "history"
            | "automations"
            | "extensions"
            | "downloads"
            | "snippets"
            | "quick-ai"
            | "ai-chat"
    )
}

fn read_saved_next_run_at(
    db: &Arc<Mutex<Connection>>,
    automation_id: &str,
) -> Option<chrono::DateTime<chrono::Utc>> {
    let conn = db.lock().ok()?;
    let next_run_at: Option<String> = conn
        .query_row(
            "SELECT next_run_at FROM automation_schedule_state WHERE automation_id = ?1",
            params![automation_id],
            |row| row.get(0),
        )
        .ok();

    next_run_at.and_then(|value| {
        chrono::DateTime::parse_from_rfc3339(&value)
            .ok()
            .map(|dt| dt.with_timezone(&chrono::Utc))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn fixture(trigger: TriggerConfig) -> Automation {
        Automation {
            id: "id".into(),
            name: "Morning".into(),
            description: None,
            icon: None,
            enabled: true,
            trusted: true,
            trigger,
            actions: vec![],
            variables: vec![],
            failure_policy: FailurePolicy::Stop,
            created_at: "t1".into(),
            updated_at: "t2".into(),
            last_run_at: None,
            last_run_status: None,
        }
    }

    #[tokio::test]
    async fn simultaneous_starts_wait_for_edits_and_run_once_per_source() {
        let gate = RunGate::default();
        let editing = gate.0.lock().await;
        let observed = Arc::new(Mutex::new(Vec::new()));
        let mut tasks = Vec::new();
        for source in ["schedule-a", "schedule-b", "hotkey", "command"] {
            let queued = gate.clone();
            let runs = observed.clone();
            tasks.push(tokio::spawn(async move {
                queued
                    .start(move || runs.lock().unwrap().push(source))
                    .await
                    .unwrap();
            }));
            tokio::task::yield_now().await;
        }
        assert!(observed.lock().unwrap().is_empty());
        drop(editing);
        for task in tasks {
            task.await.unwrap();
        }
        let mut runs = observed.lock().unwrap().clone();
        runs.sort();
        assert_eq!(runs, ["command", "hotkey", "schedule-a", "schedule-b"]);
    }

    #[tokio::test]
    async fn cancelled_waiter_cannot_dispatch_later() {
        let gate = RunGate::default();
        let editing = gate.0.lock().await;
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = calls.clone();
        assert!(tokio::time::timeout(
            std::time::Duration::from_millis(20),
            gate.start(move || {
                counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            })
        )
        .await
        .is_err());
        drop(editing);
        gate.start(|| ()).await.unwrap();
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[test]
    fn retired_and_disabled_hotkeys_are_rejected() {
        let mut a = fixture(TriggerConfig::Hotkey {
            hotkey: "Ctrl+A".into(),
            modifiers: 1,
            key: "KeyA".into(),
        });
        let mut policy = AppSettings::default();
        assert!(Origin::Hotkey("t2").validate(&a, &policy).is_ok());
        assert!(Origin::Hotkey("t1").validate(&a, &policy).is_err());
        assert!(Origin::Schedule("t2").validate(&a, &policy).is_err());
        a.enabled = false;
        assert!(Origin::Hotkey("t2").validate(&a, &policy).is_err());
        assert!(Origin::Manual(Some("t2")).validate(&a, &policy).is_ok());
        assert!(Origin::Manual(Some("t1")).validate(&a, &policy).is_err());
        policy.automation_engine_enabled = false;
        assert!(Origin::Manual(None).validate(&a, &policy).is_err());
    }

    #[test]
    fn command_origin_requires_a_current_approval_and_pins_even_an_empty_app_set() {
        let mut a = fixture(TriggerConfig::Manual);
        a.actions.push(AutomationAction {
            id: "pause".into(),
            action_type: ActionType::Delay { milliseconds: 10 },
        });
        let mut policy = AppSettings::default();
        policy.local_commands_enabled = true;
        policy
            .local_command_approvals
            .insert(triggers::automation_command_id(&a.id), "t2".into());
        assert_eq!(
            Origin::Command("t2").validate(&a, &policy).unwrap(),
            Some(AppRevisions::new())
        );
        assert!(Origin::Command("t1").validate(&a, &policy).is_err());
        policy.local_command_approvals.clear();
        assert!(Origin::Command("t2").validate(&a, &policy).is_err());
    }

    #[test]
    fn alias_must_be_exact_and_current() {
        let a = fixture(TriggerConfig::Typed {
            alias: "desk".into(),
        });
        let mut policy = AppSettings::default();
        let typed = |alias, revision| Origin::Typed { alias, revision };
        assert!(typed(" DeSk ", "t2").validate(&a, &policy).is_ok());
        assert!(typed("desk", "t1").validate(&a, &policy).is_err());
        assert!(typed("des", "t2").validate(&a, &policy).is_err());
        policy.automation_enable_typed_triggers = false;
        assert!(typed("desk", "t2").validate(&a, &policy).is_err());
    }

    #[test]
    fn schedule_observes_revision_and_runtime_settings() {
        let a = fixture(TriggerConfig::Schedule {
            schedule: ScheduleConfig::Interval { seconds: 30 },
        });
        let mut policy = AppSettings::default();
        assert!(Origin::Schedule("t2").validate(&a, &policy).is_ok());
        assert!(Origin::Schedule("t1").validate(&a, &policy).is_err());
        policy.automation_enable_schedule_triggers = false;
        assert!(Origin::Schedule("t2").validate(&a, &policy).is_err());
    }

    #[test]
    fn interruption_and_cancellation_preserve_terminal_history() {
        let conn = Connection::open_in_memory().unwrap();
        AutomationManager::initialize_schema(&conn).unwrap();
        conn.execute_batch("INSERT INTO automations(id,name,trigger_type,trigger_config_json,actions_json,created_at,updated_at)
              VALUES('a','test','manual','{}','[]','t1','t2');").unwrap();
        let step = AutomationAction {
            id: "s".into(),
            action_type: ActionType::Hud {
                title: "private".into(),
            },
        };
        for (id, source) in [("r1", "hotkey"), ("r2", "schedule"), ("r3", "manual")] {
            engine::create_run_record(&conn, "a", id, source).unwrap();
            let sid = engine::create_step_record(&conn, id, &step, 0, "Running").unwrap();
            if id == "r1" {
                assert!(engine::cancel_run_record(&conn, id).unwrap());
                engine::update_step_record(
                    &conn,
                    &sid,
                    "Succeeded",
                    None,
                    None,
                    None,
                    Some(0),
                    None,
                )
                .unwrap();
                assert!(engine::create_step_record(&conn, id, &step, 1, "Running").is_err());
            } else if id == "r3" {
                engine::update_step_record(&conn, &sid, "Failed", None, None, None, Some(7), None)
                    .unwrap();
                assert!(engine::finish_run_record(&conn, id, "Failed", Some("test")).unwrap());
            }
        }
        engine::recover_interrupted_runs(&conn).unwrap();
        engine::recover_interrupted_runs(&conn).unwrap();
        let read = |id: &str| {
            conn.query_row("SELECT r.trigger_source,r.status,s.status,s.action_type,s.result_json FROM automation_runs r JOIN automation_run_steps s ON r.id=s.run_id WHERE r.id=?1",
            [id],|row| Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?,row.get::<_,String>(2)?,row.get::<_,String>(3)?,row.get::<_,Option<String>>(4)?))).unwrap()
        };
        assert_eq!(
            read("r1"),
            (
                "hotkey".into(),
                "Cancelled".into(),
                "Cancelled".into(),
                "hud".into(),
                None
            )
        );
        assert_eq!(
            read("r2"),
            (
                "schedule".into(),
                "Failed".into(),
                "Failed".into(),
                "hud".into(),
                None
            )
        );
        assert_eq!(read("r3").4, Some(r#"{"exitCode":7}"#.into()));
    }

    #[test]
    fn valid_hhmm_accepts_24h_time() {
        assert!(is_valid_hhmm("00:00"));
        assert!(is_valid_hhmm("09:30"));
        assert!(is_valid_hhmm("23:59"));
    }

    #[test]
    fn valid_hhmm_rejects_invalid_values() {
        assert!(!is_valid_hhmm("24:00"));
        assert!(!is_valid_hhmm("12:60"));
        assert!(!is_valid_hhmm("abc"));
        assert!(!is_valid_hhmm("12:30:00"));
    }

    #[test]
    fn typed_keyword_reservations() {
        assert!(is_reserved_typed_keyword("automations"));
        assert!(is_reserved_typed_keyword("settings"));
        assert!(!is_reserved_typed_keyword("my-workflow"));
    }

    #[test]
    fn imported_fixture_strips_flags_and_bad_second_items_are_rejected_without_echoing_input() {
        let fixture = include_str!("../../../docs/automation-smoke-test.json");
        let inputs = parse_import_batch(fixture).unwrap();
        assert!(!inputs[0].trusted && !inputs[0].enabled);
        let mut payload: serde_json::Value = serde_json::from_str(fixture).unwrap();
        payload["automations"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"name":"private_name"}));
        let error = parse_import_batch(&payload.to_string()).unwrap_err();
        assert!(error.contains("item 2") && !error.contains("private_name"));
        payload["schemaVersion"] = serde_json::json!(2);
        assert!(parse_import_batch(&payload.to_string())
            .unwrap_err()
            .contains("schemaVersion"));
    }

    #[test]
    fn trust_requires_unchanged_execution_fields() {
        let original = fixture(TriggerConfig::Manual);
        let mut input: AutomationInput =
            serde_json::from_value(serde_json::to_value(&original).unwrap()).unwrap();
        input.name = "Renamed".into();
        assert!(trust_after_edit(&original, &input));
        input.trigger = TriggerConfig::Typed {
            alias: "run".into(),
        };
        assert!(!trust_after_edit(&original, &input));
        input.trigger = TriggerConfig::Manual;
        input.actions.push(AutomationAction {
            id: "x".into(),
            action_type: ActionType::Delay { milliseconds: 10 },
        });
        assert!(!trust_after_edit(&original, &input));
    }

    #[test]
    fn imported_trigger_conflicts_are_case_insensitive() {
        assert!(triggers_conflict(
            &TriggerConfig::Typed {
                alias: "Project".into()
            },
            &TriggerConfig::Typed {
                alias: " project ".into()
            }
        ));
        assert!(triggers_conflict(
            &TriggerConfig::Hotkey {
                hotkey: "Ctrl+K".into(),
                modifiers: 1,
                key: "K".into(),
            },
            &TriggerConfig::Hotkey {
                hotkey: "ctrl+k".into(),
                modifiers: 1,
                key: "k".into(),
            }
        ));
        assert!(!triggers_conflict(
            &TriggerConfig::Typed {
                alias: "Project".into()
            },
            &TriggerConfig::Typed {
                alias: "Other".into()
            }
        ));
    }

    #[test]
    fn import_batch_insert_failure_rolls_back_prior_rows() {
        let mut conn = Connection::open_in_memory().unwrap();
        AutomationManager::initialize_schema(&conn).unwrap();
        conn.execute_batch(
            "CREATE TRIGGER fail_second_import BEFORE INSERT ON automations
             WHEN NEW.name = 'second' BEGIN SELECT RAISE(ABORT, 'injected'); END;",
        )
        .unwrap();
        let make_input = |name: &str, trusted: bool, enabled: bool| AutomationInput {
            name: name.into(),
            description: None,
            icon: None,
            enabled,
            trusted,
            trigger: TriggerConfig::Manual,
            actions: vec![],
            variables: vec![],
            failure_policy: FailurePolicy::Stop,
        };
        let inputs = vec![
            make_input("first", true, true),
            make_input("second", true, true),
        ];
        let tx = conn.transaction().unwrap();
        let error = insert_import_batch(&tx, &inputs, "now").unwrap_err();
        assert_eq!(error, "Import item 2: could not save workflow");
        drop(tx);
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM automations", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn imported_rows_never_inherit_enabled_or_trusted_flags() {
        let mut conn = Connection::open_in_memory().unwrap();
        AutomationManager::initialize_schema(&conn).unwrap();
        let tx = conn.transaction().unwrap();
        let imported = insert_import_batch(
            &tx,
            &[AutomationInput {
                name: "embedded flags".into(),
                description: None,
                icon: None,
                enabled: true,
                trusted: true,
                trigger: TriggerConfig::Manual,
                actions: vec![],
                variables: vec![],
                failure_policy: FailurePolicy::Stop,
            }],
            "now",
        )
        .unwrap();
        assert!(!imported[0].enabled);
        assert!(!imported[0].trusted);
        tx.commit().unwrap();
        let flags: (i32, i32) = conn
            .query_row("SELECT enabled, trusted FROM automations", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap();
        assert_eq!(flags, (0, 0));
    }

    #[test]
    fn parse_failure_policy_defaults_to_stop() {
        assert!(matches!(
            parse_failure_policy("continue"),
            FailurePolicy::Continue
        ));
        assert!(matches!(parse_failure_policy("ask"), FailurePolicy::Ask));
        assert!(matches!(
            parse_failure_policy("anything-else"),
            FailurePolicy::Stop
        ));
    }

    #[test]
    fn trigger_summary_formats_schedule_variants() {
        let interval = TriggerConfig::Schedule {
            schedule: ScheduleConfig::Interval { seconds: 30 },
        };
        let daily = TriggerConfig::Schedule {
            schedule: ScheduleConfig::Daily {
                time: "09:15".into(),
            },
        };
        let weekly = TriggerConfig::Schedule {
            schedule: ScheduleConfig::Weekly {
                day_of_week: 2,
                time: "18:45".into(),
            },
        };

        assert_eq!(format_trigger_summary(&interval), "Every 30s");
        assert_eq!(format_trigger_summary(&daily), "Daily at 09:15");
        assert_eq!(
            format_trigger_summary(&weekly),
            "Weekly on Wednesday at 18:45"
        );
    }

    #[test]
    fn read_saved_next_run_parses_rfc3339_value() {
        let conn = Connection::open_in_memory().expect("open sqlite");
        conn.execute_batch(
            r#"
            CREATE TABLE automation_schedule_state (
                automation_id TEXT PRIMARY KEY,
                next_run_at TEXT NOT NULL,
                last_checked_at TEXT NOT NULL
            );
            "#,
        )
        .expect("create table");

        let next_run = chrono::Utc::now();
        conn.execute(
            "INSERT INTO automation_schedule_state (automation_id, next_run_at, last_checked_at) VALUES (?1, ?2, ?3)",
            params!["a1", next_run.to_rfc3339(), next_run.to_rfc3339()],
        )
        .expect("insert row");

        let db = Arc::new(Mutex::new(conn));
        let parsed = read_saved_next_run_at(&db, "a1").expect("next run exists");
        assert_eq!(parsed.timestamp(), next_run.timestamp());
    }
}
