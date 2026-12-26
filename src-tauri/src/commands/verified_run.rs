//! Thin client for Dream Studio's `ds verified-run --interface-version 2` interface (`4e5b2f76`–`2aa60973`).
//!
//! When `ds` is absent or reports an unsupported interface version, `verified_run_capabilities`
//! returns `available: false` / `supported: false` so native Dream Command sessions keep working.

use std::path::PathBuf;
use std::process::Command;

use serde::Serialize;
use serde_json::Value;

pub const INTERFACE_VERSION: u32 = 2;

#[derive(Debug, Clone, Serialize)]
pub struct VerifiedRunCapabilities {
    pub available: bool,
    pub supported: bool,
    pub interface_version: u32,
    pub reason: Option<String>,
    pub data: Option<Value>,
}

fn find_ds() -> Option<(PathBuf, Option<PathBuf>)> {
    if let Ok(path) = std::env::var("DREAM_STUDIO_BIN") {
        let p = PathBuf::from(path);
        if p.is_file() {
            let home = std::env::var("DREAM_STUDIO_HOME").ok().map(PathBuf::from);
            return Some((p, home));
        }
    }
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .map(|h| h.join(".dream-studio"));
    if let Some(ref studio_home) = home {
        let candidate = if cfg!(windows) {
            studio_home.join("app").join("current").join("venv").join("Scripts").join("ds.exe")
        } else {
            studio_home.join("app").join("current").join("venv").join("bin").join("ds")
        };
        if candidate.is_file() {
            return Some((candidate, Some(studio_home.clone())));
        }
    }
    None
}

fn run_ds_verified(args: &[String]) -> Result<Value, String> {
    let (ds_bin, studio_home) = find_ds()
        .ok_or_else(|| "Dream Studio (`ds`) is not installed on this computer".to_string())?;
    let mut cmd = Command::new(&ds_bin);
    if let Some(home) = studio_home {
        cmd.arg("--home").arg(home);
    }
    cmd.arg("verified-run")
        .arg("--interface-version")
        .arg(INTERFACE_VERSION.to_string())
        .args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let output = cmd
        .output()
        .map_err(|e| format!("could not run `ds verified-run`: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    parse_envelope(&stdout, &stderr, output.status.success())
}

pub(crate) fn parse_envelope(stdout: &str, stderr: &str, success: bool) -> Result<Value, String> {
    let json_text = stdout
        .find('{')
        .map(|idx| &stdout[idx..])
        .unwrap_or(stdout);
    let parsed: Value = serde_json::from_str(json_text).map_err(|e| {
        if !stderr.is_empty() {
            format!("`ds verified-run` failed: {stderr}")
        } else if !success {
            format!("`ds verified-run` exited with an error: {stdout}")
        } else {
            format!("`ds verified-run` returned invalid JSON: {e}")
        }
    })?;
    if parsed.get("ok").and_then(Value::as_bool) == Some(true) {
        return Ok(parsed.get("data").cloned().unwrap_or(Value::Null));
    }
    let code = parsed
        .pointer("/error/code")
        .and_then(Value::as_str)
        .unwrap_or("verified_run_error");
    let msg = parsed
        .pointer("/error/message")
        .and_then(Value::as_str)
        .unwrap_or("verified-run failed");
    Err(format!("{code}: {msg}"))
}

#[tauri::command]
pub async fn verified_run_capabilities() -> Result<VerifiedRunCapabilities, String> {
    tauri::async_runtime::spawn_blocking(|| {
        if find_ds().is_none() {
            return Ok(VerifiedRunCapabilities {
                available: false,
                supported: false,
                interface_version: INTERFACE_VERSION,
                reason: Some("Dream Studio (`ds`) is not installed; native Dream Command sessions remain available.".to_string()),
                data: None,
            });
        }
        match run_ds_verified(&["capabilities".to_string()]) {
            Ok(data) => Ok(VerifiedRunCapabilities {
                available: true,
                supported: true,
                interface_version: INTERFACE_VERSION,
                reason: None,
                data: Some(data),
            }),
            Err(why) => {
                let unsupported = why.contains("unsupported_interface_version");
                Ok(VerifiedRunCapabilities {
                    available: true,
                    supported: !unsupported && false,
                    interface_version: INTERFACE_VERSION,
                    reason: Some(why),
                    data: None,
                })
            }
        }
    })
    .await
    .map_err(|e| format!("verified_run_capabilities did not finish: {e}"))?
}

#[tauri::command]
pub async fn verified_run_list() -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(|| {
        run_ds_verified(&["list".to_string(), "--json".to_string()])
    })
    .await
    .map_err(|e| format!("verified_run_list did not finish: {e}"))?
}

#[tauri::command]
pub async fn verified_run_show(run_id: String, cursor: Option<u64>, limit: Option<u64>, anchor: Option<String>) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut args = vec!["show".to_string(), "--json".to_string()];
        if let Some(c) = cursor {
            args.push("--cursor".to_string());
            args.push(c.to_string());
        }
        if let Some(l) = limit {
            args.push("--limit".to_string());
            args.push(l.to_string());
        }
        if let Some(a) = anchor.filter(|s| !s.trim().is_empty()) {
            args.push("--anchor".to_string());
            args.push(a);
        }
        args.push(run_id);
        run_ds_verified(&args)
    })
    .await
    .map_err(|e| format!("verified_run_show did not finish: {e}"))?
}

#[tauri::command]
pub async fn verified_run_start(
    repo: String,
    request: String,
    provider: String,
    model: String,
    branch: Option<String>,
    checks: Option<Vec<String>>,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut args = vec![
            "start".to_string(),
            "--repo".to_string(),
            repo,
            "--request".to_string(),
            request,
            "--provider".to_string(),
            provider,
            "--model".to_string(),
            model,
            "--json".to_string(),
        ];
        if let Some(b) = branch.filter(|s| !s.trim().is_empty()) {
            args.push("--branch".to_string());
            args.push(b);
        }
        for chk in checks.unwrap_or_default() {
            if !chk.trim().is_empty() {
                args.push("--check".to_string());
                args.push(chk);
            }
        }
        run_ds_verified(&args)
    })
    .await
    .map_err(|e| format!("verified_run_start did not finish: {e}"))?
}

#[tauri::command]
pub async fn verified_run_approve(run_id: String, gate: Option<String>, anchor: Option<String>) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut args = vec!["approve".to_string(), "--yes".to_string(), "--json".to_string()];
        if let Some(g) = gate.filter(|s| !s.trim().is_empty()) {
            args.push("--gate".to_string());
            args.push(g);
        }
        if let Some(a) = anchor.filter(|s| !s.trim().is_empty()) {
            args.push("--anchor".to_string());
            args.push(a);
        }
        args.push(run_id);
        run_ds_verified(&args)
    })
    .await
    .map_err(|e| format!("verified_run_approve did not finish: {e}"))?
}

#[tauri::command]
pub async fn verified_run_promote(run_id: String, anchor: Option<String>) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut args = vec!["promote".to_string(), "--yes".to_string(), "--json".to_string()];
        if let Some(a) = anchor.filter(|s| !s.trim().is_empty()) {
            args.push("--anchor".to_string());
            args.push(a);
        }
        args.push(run_id);
        run_ds_verified(&args)
    })
    .await
    .map_err(|e| format!("verified_run_promote did not finish: {e}"))?
}

#[tauri::command]
pub async fn verified_run_marker(path: String) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        run_ds_verified(&["marker".to_string(), "--json".to_string(), path])
    })
    .await
    .map_err(|e| format!("verified_run_marker did not finish: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_and_unsupported_envelopes() {
        let ok = r#"{"command":"list","data":[{"run_id":"r1"}],"error":null,"interface_version":2,"ok":true}"#;
        let data = parse_envelope(ok, "", true).unwrap();
        assert_eq!(data[0]["run_id"], "r1");

        let unsupported = r#"{"command":"capabilities","data":null,"error":{"code":"unsupported_interface_version","message":"use 2"},"interface_version":2,"ok":false}"#;
        let err = parse_envelope(unsupported, "", false).unwrap_err();
        assert!(err.contains("unsupported_interface_version"), "{err}");
    }
}
