use crate::automation::manager::AutomationManager;
use crate::automation::models::*;
use tauri::State;

#[tauri::command]
pub fn automation_list(
    manager: State<'_, AutomationManager>,
) -> Result<Vec<AutomationSummary>, String> {
    manager.list_automations()
}

#[tauri::command]
pub fn automation_get(
    manager: State<'_, AutomationManager>,
    id: String,
) -> Result<Automation, String> {
    manager.get_automation(&id)
}

#[tauri::command]
pub fn automation_create(
    manager: State<'_, AutomationManager>,
    input: AutomationInput,
) -> Result<Automation, String> {
    manager.create_automation(&input)
}

#[tauri::command]
pub fn automation_update(
    manager: State<'_, AutomationManager>,
    id: String,
    input: AutomationInput,
) -> Result<Automation, String> {
    manager.update_automation(&id, &input)
}

#[tauri::command]
pub fn automation_delete(manager: State<'_, AutomationManager>, id: String) -> Result<(), String> {
    manager.delete_automation(&id)
}

#[tauri::command]
pub fn automation_duplicate(
    manager: State<'_, AutomationManager>,
    id: String,
) -> Result<Automation, String> {
    manager.duplicate_automation(&id)
}

#[tauri::command]
pub fn automation_set_enabled(
    manager: State<'_, AutomationManager>,
    id: String,
    enabled: bool,
) -> Result<(), String> {
    manager.set_enabled(&id, enabled)
}

#[tauri::command]
pub fn automation_retry_trigger(
    manager: State<'_, AutomationManager>,
    id: String,
    revision: String,
) -> Result<(), String> {
    manager.retry_trigger(&id, &revision)
}

#[tauri::command]
pub async fn automation_run_now(
    manager: State<'_, AutomationManager>,
    id: String,
    input: Option<String>,
    revision: Option<String>,
) -> Result<AutomationRun, String> {
    manager.run_automation(id, input, revision).await
}

#[tauri::command]
pub async fn automation_run_typed(
    manager: State<'_, AutomationManager>,
    id: String,
    alias: String,
    revision: String,
) -> Result<AutomationRun, String> {
    manager.run_typed(id, alias, revision).await
}

#[tauri::command]
pub fn automation_cancel_run(
    manager: State<'_, AutomationManager>,
    run_id: String,
) -> Result<(), String> {
    manager.cancel_run(&run_id)
}

#[tauri::command]
pub fn automation_get_runs(
    manager: State<'_, AutomationManager>,
    automation_id: Option<String>,
    limit: Option<u32>,
) -> Result<Vec<AutomationRunSummary>, String> {
    manager.get_runs(automation_id.as_deref(), limit.unwrap_or(50))
}

#[tauri::command]
pub fn automation_get_run(
    manager: State<'_, AutomationManager>,
    run_id: String,
) -> Result<AutomationRun, String> {
    manager.get_run(&run_id)
}

#[tauri::command]
pub fn automation_export(
    manager: State<'_, AutomationManager>,
    ids: Vec<String>,
) -> Result<String, String> {
    manager.export_automations(ids)
}

#[tauri::command]
pub fn automation_import(
    manager: State<'_, AutomationManager>,
    payload: String,
    trust: bool,
) -> Result<Vec<AutomationSummary>, String> {
    manager.import_automations(&payload, trust)
}

#[tauri::command]
pub fn automation_validate(
    manager: State<'_, AutomationManager>,
    input: AutomationInput,
) -> Result<AutomationValidationResult, String> {
    Ok(manager.validate_automation(&input))
}

#[tauri::command]
pub fn automation_preview(
    manager: State<'_, AutomationManager>,
    input: AutomationInput,
    samples: Option<super::preview::Samples>,
) -> super::preview::Preview {
    manager.preview_automation(&input, samples.unwrap_or_default())
}
