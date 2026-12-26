use crate::automation::models::*;
use std::time::Duration;

const SHELL_VARIABLE_TIMEOUT_MS: u64 = 10_000;

pub async fn resolve_variables(
    text: &str,
    context: &AutomationRunContext,
) -> Result<String, String> {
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
            let resolved = resolve_single(&var_expr, context).await?;
            result.push_str(&resolved);
            i = j;
        } else {
            result.push(chars[i]);
            i += 1;
        }
    }

    Ok(result)
}

async fn resolve_single(expr: &str, context: &AutomationRunContext) -> Result<String, String> {
    match expr {
        "input" => Ok(context.input.clone().unwrap_or_default()),
        "clipboard" => Ok(context.clipboard.clone().unwrap_or_default()),
        "selection" => Ok(context.selection.clone().unwrap_or_default()),
        "date" => Ok(context.date.clone()),
        "time" => Ok(context.time.clone()),
        "download.latest.path" => Ok(context.latest_download_path.clone().unwrap_or_default()),
        other => {
            if let Some(rest) = other.strip_prefix("step.") {
                if let Some(dot_stdout) = rest.strip_suffix(".stdout") {
                    let action_id = dot_stdout;
                    return Ok(context
                        .step_outputs
                        .get(action_id)
                        .and_then(|o| o.stdout.clone())
                        .unwrap_or_default());
                }
                if let Some(dot_stderr) = rest.strip_suffix(".stderr") {
                    let action_id = dot_stderr;
                    return Ok(context
                        .step_outputs
                        .get(action_id)
                        .and_then(|o| o.stderr.clone())
                        .unwrap_or_default());
                }
                if let Some(dot_exit) = rest.strip_suffix(".exitCode") {
                    let action_id = dot_exit;
                    return Ok(context
                        .step_outputs
                        .get(action_id)
                        .and_then(|o| o.exit_code.map(|c| c.to_string()))
                        .unwrap_or_default());
                }
                return Err(format!("Unknown step variable: {}", other));
            }
            if let Some(cmd) = other.strip_prefix("shell:") {
                if !context.trusted {
                    tracing::warn!(
                        target: "automation",
                        automation_id = %context.automation_id,
                        run_id = %context.run_id,
                        shell_variable = %cmd,
                        "Blocked untrusted shell variable resolution"
                    );
                    return Err(format!(
                        "Shell variable '{}' requires trusted automation or confirmation",
                        cmd
                    ));
                }

                tracing::debug!(
                    target: "automation",
                    automation_id = %context.automation_id,
                    run_id = %context.run_id,
                    shell_variable = %cmd,
                    timeout_ms = SHELL_VARIABLE_TIMEOUT_MS,
                    "Resolving shell variable"
                );

                let mut command = tokio::process::Command::new("bash");
                command.args(["-lc", cmd]);
                command.kill_on_drop(true);

                let output = tokio::time::timeout(
                    Duration::from_millis(SHELL_VARIABLE_TIMEOUT_MS),
                    command.output(),
                )
                .await
                .map_err(|_| {
                    format!(
                        "Shell variable '{}' timed out after {}ms",
                        cmd, SHELL_VARIABLE_TIMEOUT_MS
                    )
                })?
                .map_err(|e| format!("Failed to execute shell variable '{}': {}", cmd, e))?;

                if !output.status.success() {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    tracing::warn!(
                        target: "automation",
                        automation_id = %context.automation_id,
                        run_id = %context.run_id,
                        shell_variable = %cmd,
                        stderr = %stderr.trim(),
                        "Shell variable failed"
                    );
                    return Err(format!(
                        "Shell variable '{}' failed: {}",
                        cmd,
                        stderr.trim()
                    ));
                }

                tracing::debug!(
                    target: "automation",
                    automation_id = %context.automation_id,
                    run_id = %context.run_id,
                    shell_variable = %cmd,
                    "Shell variable resolved successfully"
                );
                return Ok(String::from_utf8_lossy(&output.stdout).trim().to_string());
            }
            Err(format!("Unknown variable: {}", other))
        }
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
