//! Secret references that are resolved by another program at the moment a connection needs them.
//!
//! `bitwarden:SECRET_ID` asks the Bitwarden Secrets Manager CLI (`bws`) using the access token held
//! for this account profile for this process (`bws-access-token`).
//! `op:vault/item/field` asks the 1Password CLI (`op read`) using the service-account token held
//! for this process (`op-service-account-token`). The token is given to that one child process and is not returned.
//! Neither token is left in the operating system's credential store.

use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::connections::{KeychainProvider, Reason, SecretError, SecretProvider, SecretValue};

const BWS_ENTRY: &str = "bws-access-token";
const OP_ENTRY: &str = "op-service-account-token";

type Runner = Arc<dyn Fn(&str, &str) -> Result<String, String> + Send + Sync>;

pub struct BitwardenProvider {
    keychain: Arc<KeychainProvider>,
    run: Runner,
}

pub struct OnePasswordProvider {
    keychain: Arc<KeychainProvider>,
    run: Runner,
}

impl BitwardenProvider {
    pub fn native(keychain: Arc<KeychainProvider>) -> Self {
        Self { keychain, run: Arc::new(run_bws) }
    }

    pub fn with_runner(keychain: Arc<KeychainProvider>, run: Runner) -> Self {
        Self { keychain, run }
    }
}

impl OnePasswordProvider {
    pub fn native(keychain: Arc<KeychainProvider>) -> Self {
        Self { keychain, run: Arc::new(run_op) }
    }

    pub fn with_runner(keychain: Arc<KeychainProvider>, run: Runner) -> Self {
        Self { keychain, run }
    }
}

impl SecretProvider for BitwardenProvider {
    fn resolve(&self, reference: &str) -> Result<SecretValue, SecretError> {
        let id = secret_id(reference, "bitwarden")?;
        let token = token_of(&self.keychain, BWS_ENTRY, reference)?;
        let stdout = (self.run)(&id, token.expose()).map_err(|_| unavailable(reference, Reason::Unreadable))?;
        let value = json_value(&stdout).map_err(|_| unavailable(reference, Reason::Unreadable))?;
        Ok(SecretValue::part_of(&value))
    }

    fn exists(&self, reference: &str) -> Result<bool, SecretError> {
        match self.resolve(reference) {
            Ok(_) => Ok(true),
            Err(SecretError::Unavailable { reason: Reason::NotThere, .. }) => Ok(false),
            Err(error) => Err(error),
        }
    }
}

impl SecretProvider for OnePasswordProvider {
    fn resolve(&self, reference: &str) -> Result<SecretValue, SecretError> {
        let path = op_path(reference)?;
        let token = token_of(&self.keychain, OP_ENTRY, reference)?;
        let stdout = (self.run)(&path, token.expose()).map_err(|_| unavailable(reference, Reason::Unreadable))?;
        let value = stdout.trim();
        if value.is_empty() {
            return Err(unavailable(reference, Reason::NotThere));
        }
        Ok(SecretValue::part_of(value))
    }

    fn exists(&self, reference: &str) -> Result<bool, SecretError> {
        match self.resolve(reference) {
            Ok(_) => Ok(true),
            Err(SecretError::Unavailable { reason: Reason::NotThere, .. }) => Ok(false),
            Err(error) => Err(error),
        }
    }
}

fn token_of(keychain: &KeychainProvider, entry: &str, reference: &str) -> Result<SecretValue, SecretError> {
    keychain.resolve(&format!("keychain:{entry}")).map_err(|error| match error {
        SecretError::Unavailable { reason, .. } => unavailable(reference, reason),
        other => other,
    })
}

fn unavailable(reference: &str, reason: Reason) -> SecretError {
    SecretError::Unavailable { reference: reference.to_string(), reason }
}

fn bad(why: &str) -> SecretError {
    SecretError::BadReference(why.to_string())
}

fn secret_id(reference: &str, scheme: &str) -> Result<String, SecretError> {
    let rest = reference.strip_prefix(&format!("{scheme}:")).ok_or_else(|| bad(&format!("this provider reads `{scheme}:` references")))?;
    if rest.is_empty() || rest.len() > 80 || rest.starts_with('-') || !rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(bad("a Bitwarden secret id is letters, digits, and hyphens"));
    }
    Ok(rest.to_string())
}

/// `op:vault/item/field` becomes the reference `op://vault/item/field`.
fn op_path(reference: &str) -> Result<String, SecretError> {
    let rest = reference.strip_prefix("op:").ok_or_else(|| bad("this provider reads `op:` references"))?;
    let parts: Vec<&str> = rest.split('/').collect();
    let ok = parts.len() == 3 && parts.iter().all(|part| !part.is_empty() && *part != "." && *part != ".." && part.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')));
    if !ok {
        return Err(bad("a 1Password reference is op:vault/item/field"));
    }
    Ok(format!("op://{rest}"))
}

fn json_value(stdout: &str) -> Result<String, ()> {
    let parsed: serde_json::Value = serde_json::from_str(stdout).map_err(|_| ())?;
    parsed.get("value").and_then(|value| value.as_str()).filter(|value| !value.is_empty()).map(str::to_string).ok_or(())
}

fn run_bws(id: &str, token: &str) -> Result<String, String> {
    run_cli("bws", &["secret", "get", id], "BWS_ACCESS_TOKEN", token)
}

fn run_op(path: &str, token: &str) -> Result<String, String> {
    run_cli("op", &["read", path], "OP_SERVICE_ACCOUNT_TOKEN", token)
}

fn run_cli(name: &str, args: &[&str], token_var: &str, token: &str) -> Result<String, String> {
    let program = find(name).ok_or_else(|| format!("{name} is not installed"))?;
    let mut command = Command::new(program);
    command.args(args).env(token_var, token).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    if token_var == "OP_SERVICE_ACCOUNT_TOKEN" {
        command.env_remove("OP_CONNECT_HOST");
        command.env_remove("OP_CONNECT_TOKEN");
        command.env_remove("OP_SESSION");
    }
    let mut child = command.spawn().map_err(|e| format!("{name} could not be started: {e}"))?;
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(|e| format!("{name} could not be read: {e}"))? {
            let mut out = String::new();
            if let Some(mut stdout) = child.stdout.take() {
                use std::io::Read;
                let _ = stdout.read_to_string(&mut out);
            }
            if !status.success() {
                return Err(format!("{name} could not read that secret"));
            }
            return Ok(out);
        }
        if started.elapsed() > Duration::from_secs(20) {
            let _ = child.kill();
            return Err(format!("{name} did not finish"));
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn find(name: &str) -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        for suffix in ["", ".exe", ".cmd"] {
            let candidate = dir.join(format!("{name}{suffix}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connections::KeychainProvider;
    use keyring_core::mock;

    fn keychain_with(entry: &str, value: &str) -> Arc<KeychainProvider> {
        let provider = Arc::new(KeychainProvider::in_store(mock::Store::new().expect("a mock store")));
        provider.store(entry, value).unwrap();
        provider
    }

    #[test]
    fn bitwarden_reads_the_value_and_not_the_token() {
        let keychain = keychain_with(BWS_ENTRY, "machine-token");
        let provider = BitwardenProvider::with_runner(keychain, Arc::new(|id, token| {
            assert_eq!(id, "fc3a93f4-2a16-445b-b0c4-aeaf0102f0ff");
            assert_eq!(token, "machine-token");
            Ok(r#"{"id":"fc3a93f4-2a16-445b-b0c4-aeaf0102f0ff","value":"db-password"}"#.to_string())
        }));
        let value = provider.resolve("bitwarden:fc3a93f4-2a16-445b-b0c4-aeaf0102f0ff").unwrap();
        assert_eq!(value.expose(), "db-password");
        assert!(provider.resolve("bitwarden:../token").is_err());
    }

    #[test]
    fn onepassword_reads_a_field_for_the_profile_token() {
        let keychain = keychain_with(OP_ENTRY, "ops_token");
        keychain.set_scope("pabc");
        keychain.store(OP_ENTRY, "work-token").unwrap();
        let provider = OnePasswordProvider::with_runner(keychain, Arc::new(|path, token| {
            assert_eq!(path, "op://Work/Database/password");
            assert_eq!(token, "work-token");
            Ok("s3cret\n".to_string())
        }));
        assert_eq!(provider.resolve("op:Work/Database/password").unwrap().expose(), "s3cret");
    }
}
