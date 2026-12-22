use dream_command_lib::supervisor::backend::summarize_tool_input;
use dream_command_lib::supervisor::protocol::EventKind;
use serde_json::json;

#[test]
fn approval_requested_omits_absent_detail_and_reads_legacy_json() {
    let event = EventKind::ApprovalRequested {
        request_id: "req-1".into(),
        tool: "Bash".into(),
        detail: None,
    };
    let encoded = serde_json::to_string(&event).unwrap();
    assert_eq!(encoded, r#"{"type":"approval_requested","request_id":"req-1","tool":"Bash"}"#);

    let decoded: EventKind = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, event);

    let with_detail = EventKind::ApprovalRequested {
        request_id: "req-2".into(),
        tool: "Bash".into(),
        detail: Some("git status".into()),
    };
    let encoded_detail = serde_json::to_string(&with_detail).unwrap();
    assert!(encoded_detail.contains(r#""detail":"git status""#));
    let decoded_detail: EventKind = serde_json::from_str(&encoded_detail).unwrap();
    assert_eq!(decoded_detail, with_detail);
}

#[test]
fn summarize_tool_input_extracts_common_fields_and_skips_empty_inputs() {
    assert_eq!(summarize_tool_input(&json!(null)), None);
    assert_eq!(summarize_tool_input(&json!({})), None);
    assert_eq!(summarize_tool_input(&json!([])), None);
    assert_eq!(summarize_tool_input(&json!("   ")), None);

    assert_eq!(
        summarize_tool_input(&json!({"command": "cargo test --lib"})).as_deref(),
        Some("cargo test --lib")
    );
    assert_eq!(
        summarize_tool_input(&json!({"command": ["npm", "run", "build"]})).as_deref(),
        Some("npm run build")
    );
    assert_eq!(
        summarize_tool_input(&json!({"file_path": "src/App.tsx"})).as_deref(),
        Some("src/App.tsx")
    );
    assert_eq!(
        summarize_tool_input(&json!({"url": "https://example.com"})).as_deref(),
        Some("https://example.com")
    );
    assert_eq!(
        summarize_tool_input(&json!({"custom": 42})).as_deref(),
        Some(r#"{"custom":42}"#)
    );
}

#[test]
fn summarize_tool_input_redacts_secrets_and_clips_long_text_cleanly() {
    let secret = summarize_tool_input(&json!({"command": "curl -H 'Authorization: Bearer sk-ant-api03-1234567890abcdef' https://api.example.com"})).unwrap();
    assert!(!secret.contains("sk-ant-api03-1234567890abcdef"), "secret leaked in {secret}");
    assert!(secret.contains("[redacted]"), "expected redaction marker in {secret}");

    let long_cmd = "é".repeat(700); // 1400 UTF-8 bytes
    let clipped = summarize_tool_input(&json!({"command": long_cmd})).unwrap();
    assert!(clipped.len() <= 1020);
    assert!(clipped.contains("cut") || clipped.chars().count() < 700);
}
