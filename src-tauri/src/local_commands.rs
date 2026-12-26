//! The settings UI can inspect candidates. Only explicitly approved versions
//! cross the local socket. Neither caller arguments nor workflow output do.
use crate::{
    automation::{
        models::*,
        triggers::{automation_command_id, AUTOMATION_COMMAND_PREFIX},
    },
    command_transport::Request,
    desktop::DesktopFileManager,
    settings::{AppSettings, SettingsManager},
    AutomationManager,
};
use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

#[derive(Debug, Serialize)]
pub struct Entry {
    id: String,
    name: String,
    kind: &'static str,
    revision: String,
}

impl Entry {
    fn public(&self) -> Value {
        json!({"id":self.id,"name":self.name,"kind":self.kind})
    }
}

fn approved(settings: &AppSettings, id: &str, revision: &str) -> bool {
    settings.local_commands_enabled
        && settings
            .local_command_approvals
            .get(id)
            .is_some_and(|v| !v.is_empty() && v == revision)
}

// Default deny. Any new action type needs an explicit review here. No interpolation,
// shell expressions, arguments, chaining into commands, or literal executables.
fn eligible(a: &Automation) -> bool {
    a.enabled
        && a.trusted
        && !a.actions.is_empty()
        && a.variables.is_empty()
        && a.actions.iter().all(|step| match &step.action_type {
            ActionType::Hud { title } => !title.contains(['{', '}']),
            ActionType::Delay { milliseconds } => *milliseconds <= 300_000,
            ActionType::Open {
                target,
                target_type: TargetType::App,
            } => {
                target.starts_with("desktop:")
                    && target.ends_with(".desktop")
                    && !target.contains(['{', '}', '/', '\0'])
            }
            _ => false,
        })
}

pub(crate) fn workflow_allowed(a: &Automation, settings: &AppSettings) -> bool {
    settings.automation_engine_enabled
        && eligible(a)
        && approved(settings, &automation_command_id(&a.id), &a.updated_at)
}

fn settings(app: &AppHandle) -> Result<AppSettings, &'static str> {
    app.state::<SettingsManager>()
        .get_settings()
        .map_err(|_| "settings_unavailable")
}

fn workflow_entry(a: Automation) -> Entry {
    Entry {
        id: automation_command_id(&a.id),
        name: a.name,
        kind: "workflow",
        revision: a.updated_at,
    }
}

fn application_entry(app: crate::App) -> Option<Entry> {
    let revision = DesktopFileManager::entry_revision(&app.desktop_file)?;
    Some(Entry {
        id: app.id,
        name: app.name,
        kind: "application",
        revision,
    })
}

#[tauri::command]
pub async fn local_command_catalog(app: AppHandle) -> Result<Vec<Entry>, String> {
    tokio::task::spawn_blocking(move || {
        let manager = app.state::<AutomationManager>();
        let mut entries = Vec::new();
        for summary in manager.list_automations()? {
            if summary.enabled && summary.trusted {
                let a = manager.get_automation(&summary.id)?;
                if eligible(&a) {
                    entries.push(workflow_entry(a));
                }
            }
        }
        entries.extend(
            DesktopFileManager::scan(&DesktopFileManager::get_app_directories())
                .into_iter()
                .filter_map(application_entry),
        );
        Ok::<_, String>(entries)
    })
    .await
    .map_err(|_| "Unable to load local commands".to_owned())?
}

fn lookup(manager: &AutomationManager, policy: &AppSettings, id: &str) -> Option<Entry> {
    let expected = policy.local_command_approvals.get(id)?;
    if !policy.local_commands_enabled || expected.is_empty() {
        return None;
    }
    if let Some(key) = id.strip_prefix(AUTOMATION_COMMAND_PREFIX) {
        let a = manager.get_automation(key).ok()?;
        return workflow_allowed(&a, policy).then(|| workflow_entry(a));
    }
    let item = application_entry(DesktopFileManager::resolve(id)?)?;
    (item.revision == *expected).then_some(item)
}

// Status only returns the receipt and terminal state. Do not load step output.
pub fn dispatch(app: &AppHandle, request: Request) -> Result<Value, &'static str> {
    let policy = settings(app)?;
    if !policy.local_commands_enabled {
        return Err("disabled");
    }
    let manager = app.state::<AutomationManager>();
    let get = |id: &str| lookup(&manager, &policy, id).ok_or("not_approved");
    match request {
        Request::List {} => {
            let mut items: Vec<_> = policy
                .local_command_approvals
                .keys()
                .filter_map(|id| lookup(&manager, &policy, id))
                .collect();
            items.sort_by(|a, b| a.id.cmp(&b.id));
            Ok(json!({"commands":items.iter().map(Entry::public).collect::<Vec<_>>() }))
        }
        Request::Describe { id } => Ok(get(&id)?.public()),
        Request::Run { id } => {
            let item = get(&id)?;
            if let Some(key) = id.strip_prefix(AUTOMATION_COMMAND_PREFIX) {
                let run = manager
                    .run_command(key, &item.revision)
                    .map_err(|_| "run_rejected")?;
                Ok(json!({"id":id,"status":"accepted","runId":run.id}))
            } else {
                // Re-read policy and re-resolve the desktop entry before dispatch.
                if !approved(&settings(app)?, &id, &item.revision) {
                    return Err("not_approved");
                }
                DesktopFileManager::launch_approved(&id, &item.revision)
                    .map_err(|_| "launch_failed")?;
                Ok(json!({"id":id,"status":"dispatched"}))
            }
        }
        Request::Status { run_id } => {
            let (key, status) = manager
                .command_status(&run_id)
                .map_err(|_| "run_unavailable")?;
            let id = automation_command_id(&key);
            get(&id)?;
            Ok(json!({"id":id,"runId":run_id,"status":status}))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Automation {
        serde_json::from_value(json!({
            "id":"a1","name":"Morning","enabled":true,"trusted":true,
            "trigger":"manual","createdAt":"t1","updatedAt":"t2",
            "actions":[{"id":"s1","actionType":{"hud":{"title":"Welcome"}}}],
            "variables":[],"failurePolicy":"stop"
        }))
        .unwrap()
    }

    #[test]
    fn local_access_requires_explicit_approval_of_current_revision() {
        let mut settings = AppSettings::default();
        let mut a = sample();
        assert!(!workflow_allowed(&a, &settings));
        settings
            .local_command_approvals
            .insert(automation_command_id("a1"), "t2".into());
        assert!(!workflow_allowed(&a, &settings));
        settings.local_commands_enabled = true;
        assert!(workflow_allowed(&a, &settings));
        a.updated_at = "changed".into();
        assert!(!workflow_allowed(&a, &settings));
        a = sample();
        a.enabled = false;
        assert!(!workflow_allowed(&a, &settings));
        a = sample();
        a.trusted = false;
        assert!(!workflow_allowed(&a, &settings));
        settings.automation_engine_enabled = false;
        assert!(!workflow_allowed(&sample(), &settings));
    }

    #[test]
    fn unsafe_or_dynamic_steps_are_not_candidates() {
        let mut a = sample();
        for action in [
            ActionType::Hud {
                title: "{shell:echo bad}".into(),
            },
            ActionType::Open {
                target: "/bin/sh".into(),
                target_type: TargetType::App,
            },
            ActionType::Open {
                target: "desktop:{input}.desktop".into(),
                target_type: TargetType::App,
            },
            ActionType::ClipboardSet { text: "hi".into() },
            ActionType::Shell {
                command: "echo test".into(),
                cwd: None,
                timeout_ms: 1,
                confirm_before_run: true,
            },
            ActionType::FlareCommand {
                command_id: "other".into(),
                args: None,
            },
        ] {
            a.actions[0].action_type = action;
            assert!(!eligible(&a));
        }
        a.actions[0].action_type = ActionType::Open {
            target: "desktop:firefox_firefox.desktop".into(),
            target_type: TargetType::App,
        };
        assert!(eligible(&a));
        let public = workflow_entry(a).public();
        assert_eq!(
            public,
            json!({"id":"automation:run:a1","name":"Morning","kind":"workflow"})
        );
    }
}
