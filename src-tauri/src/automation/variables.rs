use crate::automation::models::*;
use std::time::Duration;

const SHELL_VARIABLE_TIMEOUT_MS: u64 = 10_000;

// Parsing is deliberately pure. Preview and execution share brace escaping,
// nesting rules and variable names. Only the live resolver can launch Bash.
#[derive(Debug, PartialEq)]
pub(super) enum Part {
    Literal(String),
    Reference(String),
}

pub(super) fn step_reference(expression: &str) -> Option<(&str, &str)> {
    let (id, field) = expression.strip_prefix("step.")?.rsplit_once('.')?;
    (!id.is_empty() && matches!(field, "stdout" | "stderr" | "exitCode")).then_some((id, field))
}

pub(super) fn parse(text: &str) -> Result<Vec<Part>, String> {
    let mut parts = Vec::new();
    let mut result = String::new();
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        if i + 1 < len && chars[i] == '{' && chars[i + 1] == '{' {
            result.push('{');
            i += 2;
        } else if i + 1 < len && chars[i] == '}' && chars[i + 1] == '}' {
            result.push('}');
            i += 2;
        } else if chars[i] == '{' {
            let mut depth = 1;
            let start = i + 1;
            let mut j = i + 1;
            while j < len && depth > 0 {
                if chars[j] == '{' {
                    depth += 1;
                } else if chars[j] == '}' {
                    depth -= 1;
                }
                j += 1;
            }
            if depth != 0 {
                return Err("Unclosed variable brace".to_string());
            }
            let var_expr: String = chars[start..j - 1].iter().collect();
            if !matches!(
                var_expr.as_str(),
                "input" | "clipboard" | "selection" | "date" | "time" | "download.latest.path"
            ) && step_reference(&var_expr).is_none()
                && !var_expr
                    .strip_prefix("shell:")
                    .is_some_and(|cmd| !cmd.trim().is_empty())
            {
                return Err(
                    "Unknown or empty variable. Use double braces for literal text.".into(),
                );
            }
            if !result.is_empty() {
                parts.push(Part::Literal(std::mem::take(&mut result)));
            }
            parts.push(Part::Reference(var_expr));
            i = j;
        } else {
            result.push(chars[i]);
            i += 1;
        }
    }
    if !result.is_empty() {
        parts.push(Part::Literal(result));
    }
    Ok(parts)
}

pub async fn resolve_variables(
    text: &str,
    context: &AutomationRunContext,
) -> Result<String, String> {
    let mut result = String::new();
    for part in parse(text)? {
        match part {
            Part::Literal(text) => result.push_str(&text),
            Part::Reference(expr) => result.push_str(&resolve_single(&expr, context).await?),
        }
    }
    Ok(result)
}

async fn resolve_single(expr: &str, context: &AutomationRunContext) -> Result<String, String> {
    if let Some((id, field)) = step_reference(expr) {
        let step = context
            .step_outputs
            .get(id)
            .ok_or("The referenced step did not produce a result")?;
        return match field {
            "stdout" => step.stdout.clone(),
            "stderr" => step.stderr.clone(),
            _ => step.exit_code.map(|code| code.to_string()),
        }
        .ok_or_else(|| "The requested step output is unavailable".into());
    }
    if let Some(cmd) = expr.strip_prefix("shell:") {
        if !context.trusted {
            return Err("Shell variables require a trusted workflow".into());
        }
        let mut command = tokio::process::Command::new("bash");
        command.args(["-lc", cmd]).kill_on_drop(true);
        let output = tokio::time::timeout(
            Duration::from_millis(SHELL_VARIABLE_TIMEOUT_MS),
            command.output(),
        )
        .await
        .map_err(|_| "Shell variable timed out")?
        .map_err(|_| "Could not start shell variable")?;
        if !output.status.success() {
            return Err("Shell variable failed".into());
        }
        return Ok(String::from_utf8_lossy(&output.stdout).trim().to_string());
    }
    match expr {
        "input" => context
            .input
            .clone()
            .ok_or_else(|| "Workflow input is missing".into()),
        "clipboard" => context
            .clipboard
            .clone()
            .ok_or_else(|| "Clipboard text is unavailable".into()),
        "selection" => context
            .selection
            .clone()
            .ok_or_else(|| "Select some text before running".into()),
        "date" => Ok(context.date.clone()),
        "time" => Ok(context.time.clone()),
        "download.latest.path" => context
            .latest_download_path
            .clone()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "No current download is available".into()),
        _ => Err("Unknown variable".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn make_context() -> AutomationRunContext {
        AutomationRunContext {
            automation_id: "a1".into(),
            run_id: "r1".into(),
            trigger_source: "manual".into(),
            trusted: false,
            input: Some("hello".into()),
            clipboard: Some("clip".into()),
            selection: Some("sel".into()),
            latest_download_path: Some("/tmp/file".into()),
            date: "2026-05-16".into(),
            time: "12:00:00".into(),
            step_outputs: HashMap::new(),
        }
    }

    #[tokio::test]
    async fn test_basic_variables() {
        let ctx = make_context();
        assert_eq!(resolve_variables("{input}", &ctx).await.unwrap(), "hello");
        assert_eq!(
            resolve_variables("{clipboard}", &ctx).await.unwrap(),
            "clip"
        );
        assert_eq!(resolve_variables("{selection}", &ctx).await.unwrap(), "sel");
        assert_eq!(
            resolve_variables("{date}", &ctx).await.unwrap(),
            "2026-05-16"
        );
        assert_eq!(resolve_variables("{time}", &ctx).await.unwrap(), "12:00:00");
        assert_eq!(
            resolve_variables("{download.latest.path}", &ctx)
                .await
                .unwrap(),
            "/tmp/file"
        );
    }

    #[tokio::test]
    async fn test_escaped_braces() {
        let ctx = make_context();
        assert_eq!(
            resolve_variables("{{input}}", &ctx).await.unwrap(),
            "{input}"
        );
        assert_eq!(
            resolve_variables("hello {{name}}", &ctx).await.unwrap(),
            "hello {name}"
        );
    }

    #[tokio::test]
    async fn test_missing_variable() {
        let ctx = make_context();
        assert!(resolve_variables("{nonexistent}", &ctx).await.is_err());
    }

    #[tokio::test]
    async fn test_step_outputs() {
        let mut ctx = make_context();
        let mut outputs = HashMap::new();
        outputs.insert(
            "act1".into(),
            StepOutput {
                stdout: Some("out".into()),
                stderr: Some("err".into()),
                exit_code: Some(0),
                duration_ms: Some(100),
            },
        );
        ctx.step_outputs = outputs;
        assert_eq!(
            resolve_variables("{step.act1.stdout}", &ctx).await.unwrap(),
            "out"
        );
        assert_eq!(
            resolve_variables("{step.act1.stderr}", &ctx).await.unwrap(),
            "err"
        );
        assert_eq!(
            resolve_variables("{step.act1.exitCode}", &ctx)
                .await
                .unwrap(),
            "0"
        );
    }

    #[tokio::test]
    async fn missing_inputs_never_silently_clear_a_destination() {
        let mut ctx = make_context();
        ctx.latest_download_path = None;
        assert!(resolve_variables("{download.latest.path}", &ctx)
            .await
            .is_err());
        assert!(resolve_variables("{step.missing.stdout}", &ctx)
            .await
            .is_err());
        let error = resolve_variables("{shell:echo private_value}", &ctx)
            .await
            .unwrap_err();
        assert!(!error.contains("private_value"));
    }

    #[tokio::test]
    async fn test_shell_variable_blocked() {
        let ctx = make_context();
        assert!(resolve_variables("{shell:rm -rf /}", &ctx).await.is_err());
    }

    #[tokio::test]
    async fn test_shell_variable_when_trusted() {
        let mut ctx = make_context();
        ctx.trusted = true;
        assert_eq!(
            resolve_variables("{shell:printf trusted}", &ctx)
                .await
                .unwrap(),
            "trusted"
        );
    }
}
