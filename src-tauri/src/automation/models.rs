use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Automation {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub enabled: bool,
    pub trusted: bool,
    pub trigger: TriggerConfig,
    pub actions: Vec<AutomationAction>,
    pub variables: Vec<AutomationVariable>,
    pub failure_policy: FailurePolicy,
    pub created_at: String,
    pub updated_at: String,
    pub last_run_at: Option<String>,
    pub last_run_status: Option<RunStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationInput {
    pub name: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub enabled: bool,
    pub trusted: bool,
    pub trigger: TriggerConfig,
    pub actions: Vec<AutomationAction>,
    pub variables: Vec<AutomationVariable>,
    pub failure_policy: FailurePolicy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TriggerConfig {
    Manual,
    Hotkey {
        hotkey: String,
        modifiers: u32,
        key: String,
    },
    Typed {
        alias: String,
    },
    Schedule {
        schedule: ScheduleConfig,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ScheduleConfig {
    Interval { seconds: u32 },
    Daily { time: String },
    Weekly { day_of_week: u32, time: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationAction {
    pub id: String,
    pub action_type: ActionType,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ActionType {
    TypeText {
        text: String,
    },
    KeyCombo {
        keys: Vec<String>,
    },
    Delay {
        milliseconds: u32,
    },
    Shell {
        command: String,
        cwd: Option<String>,
        timeout_ms: u32,
        confirm_before_run: bool,
    },
    Open {
        target: String,
        target_type: TargetType,
    },
    ClipboardSet {
        text: String,
    },
    ClipboardAppend {
        text: String,
    },
    Hud {
        title: String,
    },
    #[serde(rename = "flareupCommand", alias = "flareCommand")]
    FlareUpCommand {
        command_id: String,
        args: Option<std::collections::HashMap<String, serde_json::Value>>,
    },
    Window {
        command: WindowCommand,
    },
    Process {
        command: ProcessCommand,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TargetType {
    Url,
    File,
    Folder,
    App,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WindowCommand {
    SnapActiveWindow,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ProcessCommand {
    KillProcessByPid { pid: u32 },
    KillProcessOnPort { port: u32 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum AutomationVariable {
    Input,
    Clipboard,
    Selection,
    Date,
    Time,
    DownloadLatestPath,
    StepStdout { action_id: String },
    StepStderr { action_id: String },
    StepExitCode { action_id: String },
    Shell { command: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FailurePolicy {
    Stop,
    Continue,
    Ask,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RunStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
    TimedOut,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationSummary {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub enabled: bool,
    pub trusted: bool,
    pub trigger_type: String,
    pub trigger_summary: String,
    pub action_count: usize,
    pub last_run_at: Option<String>,
    pub last_run_status: Option<RunStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationRunContext {
    pub automation_id: String,
    pub run_id: String,
    pub trigger_source: String,
    pub trusted: bool,
    pub input: Option<String>,
    pub clipboard: Option<String>,
    pub selection: Option<String>,
    pub latest_download_path: Option<String>,
    pub date: String,
    pub time: String,
    pub step_outputs: std::collections::HashMap<String, StepOutput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepOutput {
    pub stdout: Option<String>,
    pub stderr: Option<String>,
    pub exit_code: Option<u32>,
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationRun {
    pub id: String,
    pub automation_id: String,
    pub trigger_source: String,
    pub status: RunStatus,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub duration_ms: Option<i64>,
    pub error_message: Option<String>,
    pub steps: Vec<AutomationRunStep>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationRunStep {
    pub id: String,
    pub run_id: String,
    pub action_id: String,
    pub action_index: i32,
    pub action_type: String,
    pub status: RunStatus,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub duration_ms: Option<i64>,
    pub stdout: Option<String>,
    pub stderr: Option<String>,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationRunSummary {
    pub id: String,
    pub automation_id: String,
    pub trigger_source: String,
    pub status: RunStatus,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub duration_ms: Option<i64>,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationValidationResult {
    pub valid: bool,
    pub errors: Vec<AutomationValidationError>,
    pub warnings: Vec<AutomationValidationWarning>,
    pub risk_level: AutomationRiskLevel,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationValidationError {
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationValidationWarning {
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AutomationRiskLevel {
    Safe,
    Risky,
    Dangerous,
}

pub fn parse_run_status(s: &str) -> Option<RunStatus> {
    match s {
        "Queued" => Some(RunStatus::Queued),
        "Running" => Some(RunStatus::Running),
        "Succeeded" => Some(RunStatus::Succeeded),
        "Failed" => Some(RunStatus::Failed),
        "Cancelled" => Some(RunStatus::Cancelled),
        "TimedOut" => Some(RunStatus::TimedOut),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_commands_load_and_export_with_the_current_name() {
        let legacy = serde_json::json!({"flareCommand": {
            "commandId": "builtin:copy-latest-download", "args": {"keep": "value"}
        }});
        let action: ActionType = serde_json::from_value(legacy.clone()).unwrap();
        let saved = serde_json::to_value(&action).unwrap();
        assert_eq!(saved["flareupCommand"], legacy["flareCommand"]);
        assert!(saved.get("flareCommand").is_none());
        assert!(serde_json::from_value::<ActionType>(saved).is_ok());
    }

    #[test]
    fn deserializes_frontend_action_payload_shape() {
        let json = r#"[
            {
                "id": "step-1",
                "actionType": {
                    "shell": {
                        "command": "echo \"hello\"",
                        "cwd": null,
                        "timeoutMs": 5000,
                        "confirmBeforeRun": false
                    }
                }
            },
            {
                "id": "step-2",
                "actionType": {
                    "hud": {
                        "title": "Done"
                    }
                }
            }
        ]"#;

        let actions: Vec<AutomationAction> = serde_json::from_str(json).expect("parse actions");
        assert_eq!(actions.len(), 2);
        assert_eq!(actions[0].id, "step-1");
        match &actions[0].action_type {
            ActionType::Shell {
                command,
                cwd,
                timeout_ms,
                confirm_before_run,
            } => {
                assert_eq!(command, "echo \"hello\"");
                assert_eq!(cwd, &None);
                assert_eq!(*timeout_ms, 5000);
                assert!(!confirm_before_run);
            }
            other => panic!("unexpected action type: {:?}", other),
        }
    }
}
