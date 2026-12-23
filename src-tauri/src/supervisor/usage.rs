//! Token counts a session turn reported. A turn that did not report counts has no record.

use serde_json::Value;

/// Counts a runtime sent for one turn. The model is the one inside that report, when it named one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_creation_tokens: u64,
    pub cache_read_tokens: u64,
    pub model: Option<String>,
}

/// What the supervisor asks Dream Studio to keep. `model` is the report's model, else the session's, else `unspecified`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageReport {
    pub provider: String,
    pub model: String,
    pub session_id: String,
    /// The folder the session ran in. The reporter uses it to find a Studio project. It is not a project id.
    pub cwd: String,
    /// Set by the reporter when exactly one Studio project folder matches `cwd`.
    pub project_id: Option<String>,
    pub usage: TurnUsage,
}

pub trait UsageReporter: Send + Sync {
    fn report(&self, report: &UsageReport);
}

/// Arguments after `ds` for one turn. `token` is the write's own token, and it is the report id.
pub fn record_arguments(report: &UsageReport, token: &str) -> Vec<String> {
    let mut args = vec![
        "usage".into(),
        "record".into(),
        "--provider".into(),
        report.provider.clone(),
        "--model".into(),
        report.model.clone(),
        "--session".into(),
        report.session_id.clone(),
        "--input".into(),
        report.usage.input_tokens.to_string(),
        "--output".into(),
        report.usage.output_tokens.to_string(),
        "--cache-write".into(),
        report.usage.cache_creation_tokens.to_string(),
        "--cache-read".into(),
        report.usage.cache_read_tokens.to_string(),
        "--report-token".into(),
        token.to_string(),
    ];
    if let Some(project) = &report.project_id {
        args.push("--project".into());
        args.push(project.clone());
    }
    args
}

/// Counts from a turn payload. `None` when the payload does not report a positive count, or a count is not a whole number.
pub fn usage_of(value: &Value) -> Option<TurnUsage> {
    let mut usage = counts_in(value)
        .or_else(|| value.get("usage").and_then(counts_in))
        .or_else(|| value.get("turn").and_then(|turn| turn.get("usage")).and_then(counts_in))
        .or_else(|| value.get("message").and_then(|message| message.get("usage")).and_then(counts_in))?;
    if usage.model.is_none() {
        usage.model = text_at(value, "model");
    }
    Some(usage)
}

fn counts_in(value: &Value) -> Option<TurnUsage> {
    let obj = value.as_object()?;
    let input = required(obj, &["input_tokens", "inputTokens", "prompt_tokens", "promptTokens"])?;
    let output = required(obj, &["output_tokens", "outputTokens", "completion_tokens", "completionTokens"])?;
    let cache_creation = optional(obj, &["cache_creation_input_tokens", "cacheCreationInputTokens"])?;
    let cache_read = optional(obj, &["cache_read_input_tokens", "cacheReadInputTokens", "cached_tokens"])?;
    if input == 0 && output == 0 && cache_creation == 0 && cache_read == 0 {
        return None;
    }
    let model = text_at(value, "model");
    Some(TurnUsage { input_tokens: input, output_tokens: output, cache_creation_tokens: cache_creation, cache_read_tokens: cache_read, model })
}

fn required(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<u64> {
    for key in keys {
        if let Some(value) = obj.get(*key) {
            return whole(value);
        }
    }
    None
}

fn optional(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<u64> {
    for key in keys {
        if let Some(value) = obj.get(*key) {
            return whole(value);
        }
    }
    Some(0)
}

fn text_at(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).filter(|text| !text.is_empty()).map(str::to_string)
}

fn whole(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_i64().and_then(|n| u64::try_from(n).ok()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_payload_without_counts_is_not_usage() {
        assert_eq!(usage_of(&json!({"stopReason": "end_turn"})), None);
        assert_eq!(usage_of(&json!({"usage": {"input_tokens": 0, "output_tokens": 0}})), None);
        assert_eq!(usage_of(&json!({"usage": {"input_tokens": -1, "output_tokens": 3}})), None);
        assert_eq!(usage_of(&json!({"usage": {"total_tokens": 9}})), None);
    }

    #[test]
    fn anthropic_openai_and_nested_turn_shapes_are_counts() {
        let anthropic = usage_of(&json!({"usage": {"input_tokens": 3, "output_tokens": 4, "cache_read_input_tokens": 2}, "model": "claude-sonnet-5"})).unwrap();
        assert_eq!(anthropic.input_tokens, 3);
        assert_eq!(anthropic.cache_read_tokens, 2);
        assert_eq!(anthropic.model.as_deref(), Some("claude-sonnet-5"));

        let openai = usage_of(&json!({"usage": {"prompt_tokens": 8, "completion_tokens": 1}})).unwrap();
        assert_eq!((openai.input_tokens, openai.output_tokens), (8, 1));
        assert_eq!(openai.model, None);

        let nested = usage_of(&json!({"turn": {"status": "completed", "usage": {"inputTokens": 5, "outputTokens": 6}}})).unwrap();
        assert_eq!((nested.input_tokens, nested.output_tokens), (5, 6));
    }

    #[test]
    fn the_record_command_carries_the_provider_the_counts_and_the_write_token() {
        let report = UsageReport {
            provider: "ollama".into(),
            model: "llama3.2:latest".into(),
            session_id: "s1".into(),
            cwd: "C:/work".into(),
            project_id: None,
            usage: TurnUsage { input_tokens: 3, output_tokens: 4, cache_creation_tokens: 1, cache_read_tokens: 2, model: None },
        };
        assert_eq!(
            record_arguments(&report, "dc-token"),
            vec!["usage", "record", "--provider", "ollama", "--model", "llama3.2:latest", "--session", "s1", "--input", "3", "--output", "4", "--cache-write", "1", "--cache-read", "2", "--report-token", "dc-token"]
        );
        let named = UsageReport { project_id: Some("p1".into()), ..report };
        let args = record_arguments(&named, "dc-token");
        assert!(args.windows(2).any(|pair| pair == ["--project", "p1"]), "{args:?}");
    }
}
