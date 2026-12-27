//! Pure inspection of a draft. This module has no app handle, database, action
//! executor or live variable resolver. Only explicit samples can fill a field.
use super::{
    models::*,
    variables::{parse, step_reference, Part},
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, sync::LazyLock};

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Samples {
    input: Option<String>,
    clipboard: Option<String>,
    selection: Option<String>,
    latest_download_path: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub validation: AutomationValidationResult,
    steps: Vec<Step>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Step {
    id: String,
    effect: &'static str,
    risk_level: AutomationRiskLevel,
    requires_confirmation: bool,
    fields: Vec<Field>,
}

#[derive(Debug, Serialize)]
struct Field {
    path: String,
    label: String,
    value: String,
    unresolved: Vec<String>,
}

pub(super) fn effect(action: &ActionType) -> &'static str {
    match action {
        ActionType::TypeText { .. } => "Type into the focused window",
        ActionType::KeyCombo { .. } => "Send keys to the focused window",
        ActionType::Delay { .. } => "Wait",
        ActionType::Shell { .. } => "Run a shell command",
        ActionType::Open { target_type, .. } => match target_type {
            TargetType::App => "Launch an application",
            TargetType::File => "Open a file",
            TargetType::Folder => "Open a folder",
            TargetType::Url => "Open a URL",
        },
        ActionType::ClipboardSet { .. } => "Replace the clipboard",
        ActionType::ClipboardAppend { .. } => "Append to the clipboard",
        ActionType::Hud { .. } => "Show a notification",
        ActionType::FlareCommand { .. } => "Run a Flare command",
        ActionType::Window { .. } => "Snap the active window",
        ActionType::Process { .. } => "Stop a process",
    }
}

pub(super) fn requires_confirmation(
    action: &ActionType,
    trusted: bool,
    confirm_apps: bool,
) -> bool {
    match action {
        ActionType::Shell { .. }
        | ActionType::Process { .. }
        | ActionType::TypeText { .. }
        | ActionType::KeyCombo { .. } => true,
        ActionType::Open {
            target,
            target_type: TargetType::App,
        } => !trusted || confirm_apps || !target.starts_with("desktop:") || target.contains('{'),
        ActionType::Open { .. } => !trusted,
        ActionType::FlareCommand { command_id, .. } => command_id == "builtin:open-latest-download",
        _ => false,
    }
}

// Keep the interpolated fields in sync with engine::resolve_action_fields.
// Literal keys, command IDs and structured arguments aren't executable templates.
struct Argument {
    path: String,
    label: String,
    value: String,
    template: bool,
}

fn arguments(action: &ActionType) -> Vec<Argument> {
    let mut fields = Vec::new();
    let mut add = |path: &str, label: &str, value: String, template| {
        fields.push(Argument {
            path: path.into(),
            label: label.into(),
            value,
            template,
        });
    };
    match action {
        ActionType::TypeText { text }
        | ActionType::ClipboardSet { text }
        | ActionType::ClipboardAppend { text } => add("text", "Text", text.clone(), true),
        ActionType::KeyCombo { keys } => add("keys", "Keys", keys.join(" + "), false),
        ActionType::Delay { milliseconds } => {
            add("milliseconds", "Delay", format!("{milliseconds} ms"), false)
        }
        ActionType::Shell {
            command,
            cwd,
            timeout_ms,
            ..
        } => {
            add("command", "Command", command.clone(), true);
            if let Some(dir) = cwd {
                add("cwd", "Working directory", dir.clone(), true);
            }
            add("timeoutMs", "Timeout", format!("{timeout_ms} ms"), false);
        }
        ActionType::Open { target, .. } => add("target", "Target", target.clone(), true),
        ActionType::Hud { title } => add("title", "Title", title.clone(), true),
        ActionType::FlareCommand { command_id, args } => {
            add("commandId", "Command", command_id.clone(), false);
            if let Some(args) = args {
                let mut pairs: Vec<_> = args.iter().collect();
                pairs.sort_by_key(|(key, _)| *key);
                for (key, value) in pairs {
                    add(
                        &format!("args.{key}"),
                        key,
                        value
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| value.to_string()),
                        value.is_string(),
                    );
                }
            }
        }
        ActionType::Window { .. } => {}
        ActionType::Process { command } => match command {
            ProcessCommand::KillProcessByPid { pid } => {
                add("command.pid", "Process ID", pid.to_string(), false)
            }
            ProcessCommand::KillProcessOnPort { port } => {
                add("command.port", "Port", port.to_string(), false)
            }
        },
    }
    fields
}

pub(super) fn shell_variables(action: &ActionType) -> Result<Vec<String>, String> {
    let mut commands = Vec::new();
    for arg in arguments(action).into_iter().filter(|arg| arg.template) {
        for part in parse(&arg.value)? {
            if let Part::Reference(expr) = part {
                if let Some(command) = expr.strip_prefix("shell:") {
                    commands.push(command.to_owned());
                }
            }
        }
    }
    Ok(commands)
}

fn display_value(value: &str) -> String {
    static SECRET: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r#"(?i)(?:bearer\s+\S+|[\w.-]*(?:token|password|secret(?:_access_key)?|api[_-]?key)["']?\s*[:=]\s*(?:"[^"]*"|'[^']*'|[^\s,;]+))"#
    ).unwrap()
    });
    let redacted = SECRET.replace_all(value, "[hidden]");
    let mut chars = redacted.chars();
    let mut visible: String = chars.by_ref().take(2048).collect();
    if chars.next().is_some() {
        visible.push('…');
    }
    visible
}

pub(super) fn inspect(
    input: &AutomationInput,
    samples: Samples,
    confirm_apps: bool,
    mut validation: AutomationValidationResult,
) -> Preview {
    let mut steps = Vec::new();
    let mut seen = HashSet::new();
    for (index, action) in input.actions.iter().enumerate() {
        let kind = &action.action_type;
        let mut step = Step {
            id: action.id.clone(),
            effect: effect(kind),
            risk_level: match kind {
                ActionType::Shell { .. } | ActionType::Process { .. } => {
                    AutomationRiskLevel::Dangerous
                }
                ActionType::Delay { .. } | ActionType::Hud { .. } => AutomationRiskLevel::Safe,
                _ => AutomationRiskLevel::Risky,
            },
            requires_confirmation: requires_confirmation(kind, input.trusted, confirm_apps),
            fields: vec![],
        };
        for arg in arguments(kind) {
            let path = format!("actions[{index}].{}", arg.path);
            let mut value = String::new();
            let mut unresolved = Vec::new();
            let parts = if arg.template {
                parse(&arg.value)
            } else {
                Ok(vec![Part::Literal(arg.value)])
            };
            match parts {
                Err(message) => validation.errors.push(AutomationValidationError {
                    path: path.clone(),
                    message,
                }),
                Ok(parts) => {
                    for part in parts {
                        let expr = match part {
                            Part::Literal(text) => {
                                value.push_str(&text);
                                continue;
                            }
                            Part::Reference(expr) => expr,
                        };
                        let sample = match expr.as_str() {
                            "input" => samples.input.as_deref(),
                            "clipboard" => samples.clipboard.as_deref(),
                            "selection" => samples.selection.as_deref(),
                            "download.latest.path" => samples.latest_download_path.as_deref(),
                            _ => None,
                        };
                        if let Some(text) = sample {
                            value.push_str(text);
                            continue;
                        }
                        let reference = if expr.starts_with("shell:") {
                            step.risk_level = AutomationRiskLevel::Dangerous;
                            step.requires_confirmation = true;
                            if !input.trusted {
                                validation.warnings.push(AutomationValidationWarning {
                                    path: path.clone(),
                                    message:
                                        "Shell variables are blocked until you trust this workflow."
                                            .into(),
                                });
                            }
                            "shell:…".to_string()
                        } else {
                            if let Some((id, _)) = step_reference(&expr) {
                                if !seen.contains(id) {
                                    validation.errors.push(AutomationValidationError {
                                        path: path.clone(),
                                        message: "Output must refer to an earlier step.".into(),
                                    });
                                    continue;
                                }
                            }
                            expr
                        };
                        value.push_str(&format!("{{{reference}}}"));
                        if !unresolved.contains(&reference) {
                            unresolved.push(reference);
                        }
                    }
                }
            }
            step.fields.push(Field {
                path,
                label: arg.label,
                value: display_value(&value),
                unresolved,
            });
        }
        if step.requires_confirmation && matches!(input.trigger, TriggerConfig::Schedule { .. }) {
            validation.warnings.push(AutomationValidationWarning {
                path: format!("actions[{index}]"),
                message: "This step requires confirmation. Scheduled runs will be blocked before the first step."
                    .into(),
            });
        }
        validation.risk_level = validation.risk_level.max(step.risk_level);
        steps.push(step);
        seen.insert(action.id.as_str());
    }
    validation.valid = validation.errors.is_empty();
    Preview { validation, steps }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automation::engine::{resolve_action_fields, resolve_initial_context};

    fn fixture() -> AutomationInput {
        let doc: serde_json::Value =
            serde_json::from_str(include_str!("../../../docs/automation-smoke-test.json")).unwrap();
        serde_json::from_value(doc["automations"][0].clone()).unwrap()
    }

    fn preview(input: &AutomationInput, samples: Samples) -> Preview {
        inspect(
            input,
            samples,
            false,
            AutomationValidationResult {
                valid: true,
                errors: vec![],
                warnings: vec![],
                risk_level: AutomationRiskLevel::Safe,
            },
        )
    }

    #[test]
    fn smoke_fixture_keeps_runtime_values_symbolic_even_when_trusted() {
        let input = fixture();
        assert!(input.trusted && input.enabled);
        let result = preview(&input, Samples::default());
        assert!(result.validation.valid);
        assert_eq!(result.validation.risk_level, AutomationRiskLevel::Dangerous);
        assert!(result.steps[0].requires_confirmation);
        assert_eq!(
            result.steps[1].fields[0].value,
            "Last run: {step.step-1.stdout}"
        );
        assert_eq!(result.steps[2].fields[0].unresolved, ["time"]);
    }

    #[test]
    fn nested_shell_never_runs_and_literal_braces_do_not_prompt() {
        let mut input = fixture();
        let marker = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let command = format!("touch {}; echo {{shell:private_value}}", marker.display());
        let kind = ActionType::Hud {
            title: format!("{{shell:{command}}}"),
        };
        assert_eq!(shell_variables(&kind).unwrap(), [command]);
        input.actions[0].action_type = kind;
        input.trigger = TriggerConfig::Schedule {
            schedule: ScheduleConfig::Interval { seconds: 300 },
        };
        let result = preview(&input, Samples::default());
        assert!(result.steps[0].requires_confirmation);
        assert_eq!(result.steps[0].fields[0].value, "{shell:…}");
        assert_eq!(result.validation.warnings.len(), 1);
        assert!(!serde_json::to_string(&result)
            .unwrap()
            .contains("private_value"));
        assert!(!marker.exists());
        assert!(shell_variables(&ActionType::Hud {
            title: "{{shell:literal}}".into()
        })
        .unwrap()
        .is_empty());
    }

    #[test]
    fn invalid_variables_report_the_field_without_echoing_the_value() {
        let mut input = fixture();
        for value in [
            "{unknown_private_value}",
            "{shell:private_value",
            "{step.step-2.stdout}",
        ] {
            input.actions[0].action_type = ActionType::ClipboardSet { text: value.into() };
            let result = preview(&input, Samples::default());
            assert!(!result.validation.valid);
            assert_eq!(result.validation.errors[0].path, "actions[0].text");
            assert!(!serde_json::to_string(&result)
                .unwrap()
                .contains("private_value"));
        }
        for secret in [
            "GITHUB_TOKEN=abc",
            "access_token=abc",
            "AWS_SECRET_ACCESS_KEY=abc",
            r#"{"token":"abc"}"#,
            "Bearer abc",
        ] {
            assert!(!display_value(secret).contains("abc"));
        }
    }

    #[tokio::test]
    async fn sample_preview_matches_live_field_resolution_without_reparsing_sample_text() {
        let mut input = fixture();
        let kind = ActionType::ClipboardSet {
            text: "{{braces}} {clipboard} {input} {selection} {download.latest.path}".into(),
        };
        input.actions[0].action_type = kind.clone();
        let samples = Samples {
            clipboard: Some("text".into()),
            input: Some("{shell:literal}".into()),
            selection: Some("selected".into()),
            latest_download_path: Some("/example/sample.pdf".into()),
        };
        let context = resolve_initial_context(
            "test",
            "sample",
            "manual",
            true,
            samples.input.clone(),
            samples.clipboard.clone(),
            samples.selection.clone(),
            samples.latest_download_path.clone(),
        );
        let result = preview(&input, samples);
        let ActionType::ClipboardSet { text } =
            resolve_action_fields(&kind, &context).await.unwrap()
        else {
            panic!()
        };
        assert_eq!(result.steps[0].fields[0].value, text);
        assert!(!result.steps[0].requires_confirmation);
        assert!(result.steps[0].fields[0].unresolved.is_empty());
        let missing = preview(&input, Samples::default());
        assert_eq!(missing.steps[0].fields[0].unresolved.len(), 4);
    }

    #[test]
    fn app_exemption_applies_only_to_trusted_static_desktop_entries() {
        let open = |target: &str| ActionType::Open {
            target_type: TargetType::App,
            target: target.into(),
        };
        assert!(!requires_confirmation(
            &open("desktop:fixture.desktop"),
            true,
            false
        ));
        assert!(requires_confirmation(
            &open("desktop:fixture.desktop"),
            false,
            false
        ));
        assert!(requires_confirmation(
            &open("desktop:fixture.desktop"),
            true,
            true
        ));
        assert!(requires_confirmation(&open("desktop:{input}"), true, false));
        assert!(requires_confirmation(&open("/bin/true"), true, false));
    }
}
