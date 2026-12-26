//! The secret lookup of ADR 0023 (decisions 7, 8 and 9).
//!
//! A connection holds a reference to a secret (`keychain:notion`, `bitwarden:SECRET_ID`), never the secret. A [`SecretProvider`]
//! turns a reference into the value for one call. The providers here are the operating system's credential store (Windows
//! Credential Manager, the macOS Keychain, the Linux Secret Service, through keyring-core and one store crate per system)
//! and, for a reference already stored as `env:NAME`, the environment. A new connection is not given an `env:` reference:
//! that variable is visible to every program running as the same user.
//!
//! A lookup that fails fails the call: there is no default, no older value and no empty string to fall back on. An error
//! says which reference and why in this module's words; what the store itself said is never passed on, because a store's
//! error can hold the bytes it could not read. A value does not print itself and is wiped when it is dropped. A connection
//! secret is not cached. The Bitwarden and 1Password unlock tokens are the exception: they are held in this process until
//! it exits, and they are removed from the operating system's store so a later read of that store does not find them.
//! Reads of the store stay closed until [`KeychainProvider::unlock`] for this process.

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use keyring_core::{CredentialStore, Entry, Error as KeyError};
use zeroize::{Zeroize, Zeroizing};

/// The service name under which Dream Command's entries are kept in the operating system's store.
pub const KEYCHAIN_SERVICE: &str = "dream-command";
const MAX_NAME: usize = 128;
/// More than any token or key is; the stores differ in what they take and say so themselves.
const MAX_SECRET_BYTES: usize = 8 * 1024;

/// A secret for the length of one call. It shows nothing when printed and is overwritten when dropped.
pub struct SecretValue(Zeroizing<String>);

impl SecretValue {
    /// A part of a secret that goes out by itself (the token inside `Bearer <token>`), so that it is searched for too.
    pub(crate) fn part_of(text: &str) -> SecretValue {
        SecretValue(Zeroizing::new(text.to_string()))
    }

    /// The text, for the one place that needs it: an environment variable of a spawned server or one request's header.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretValue(<hidden>)")
    }
}

/// Why a credential could not be had, in this module's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// There is no such entry or variable.
    NotThere,
    /// There is one, and it is empty.
    Empty,
    /// The store is locked, or refused access.
    Locked,
    /// The store failed, or could not be read.
    Unreadable,
    /// The value is not text.
    NotText,
    /// There is no credential store on this machine.
    NoStore,
    /// The value is more than the store takes.
    TooLong,
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Reason::NotThere => "not there",
            Reason::Empty => "empty",
            Reason::Locked => "the store is locked or refused access",
            Reason::Unreadable => "the store could not be read",
            Reason::NotText => "not text",
            Reason::NoStore => "no credential store on this machine",
            Reason::TooLong => "too long for the store",
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SecretError {
    /// The text is not a reference this module reads. It never repeats the text, which may be a secret pasted by mistake.
    BadReference(String),
    /// The reference is well formed and the credential could not be had. The call that needed it fails.
    Unavailable { reference: String, reason: Reason },
}

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SecretError::BadReference(why) => write!(f, "not a secret reference: {why}"),
            SecretError::Unavailable { reference, reason } => write!(f, "credential unavailable: {reference} ({reason})"),
        }
    }
}

impl std::error::Error for SecretError {}

/// What a connection's secret places are resolved through (ADR 0023 decision 8).
pub trait SecretProvider: Send + Sync {
    /// The value of the credential the reference names, for one call.
    fn resolve(&self, reference: &str) -> Result<SecretValue, SecretError>;
    /// Whether a usable credential is there, without handing it on. `Err` when the store cannot say.
    fn exists(&self, reference: &str) -> Result<bool, SecretError>;
}

fn bad(why: &str) -> SecretError {
    SecretError::BadReference(why.to_string())
}

fn unavailable(scheme: &str, name: &str, reason: Reason) -> SecretError {
    SecretError::Unavailable { reference: format!("{scheme}:{name}"), reason }
}

/// The part after `scheme:` of a reference that has exactly this scheme.
fn after_scheme<'a>(reference: &'a str, scheme: &str) -> Result<&'a str, SecretError> {
    match reference.split_once(':') {
        Some((s, rest)) if s == scheme => Ok(rest),
        _ => Err(bad(&format!("this provider reads `{scheme}:` references"))),
    }
}

// ---- the environment ----

/// `env:NAME`: the value of an environment variable of Dream Command's own process.
pub struct EnvProvider;

static CONNECTION_ENV_SECRETS: std::sync::OnceLock<std::sync::RwLock<std::collections::HashSet<String>>> = std::sync::OnceLock::new();

fn env_secrets_slot() -> &'static std::sync::RwLock<std::collections::HashSet<String>> {
    CONNECTION_ENV_SECRETS.get_or_init(|| std::sync::RwLock::new(std::collections::HashSet::new()))
}

/// Records the `env:NAME` variable names used by configured connections so agent and terminal children never inherit them.
pub fn set_connection_env_secrets<I, S>(names: I)
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let next: std::collections::HashSet<String> = names
        .into_iter()
        .filter_map(|s| s.as_ref().trim().strip_prefix("env:").map(|n| n.trim().to_string()))
        .filter(|n| !n.is_empty())
        .collect();
    *env_secrets_slot().write().unwrap_or_else(|e| e.into_inner()) = next;
}

/// Whether `name` is an `env:NAME` variable held for a connection (and must be scrubbed from agent/terminal children).
pub fn is_connection_env_secret(name: &str) -> bool {
    let slot = env_secrets_slot().read().unwrap_or_else(|e| e.into_inner());
    slot.iter().any(|item| item.eq_ignore_ascii_case(name))
}

/// Removes all recorded connection `env:NAME` variables from `command`.
pub fn scrub_connection_env_secrets(command: &mut std::process::Command) {
    let slot = env_secrets_slot().read().unwrap_or_else(|e| e.into_inner());
    for name in slot.iter() {
        command.env_remove(name);
    }
}

const ENV_NAME_RULE: &str = "an environment variable's name is letters, digits and `_`, not starting with a digit, at most 128";

fn valid_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    name.len() <= MAX_NAME
        && chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn read_env(name: &str) -> Result<SecretValue, SecretError> {
    match std::env::var_os(name) {
        None => Err(unavailable("env", name, Reason::NotThere)),
        Some(v) => match v.into_string() {
            Err(_) => Err(unavailable("env", name, Reason::NotText)),
            Ok(s) if s.is_empty() => Err(unavailable("env", name, Reason::Empty)),
            Ok(s) => Ok(SecretValue(Zeroizing::new(s))),
        },
    }
}

impl SecretProvider for EnvProvider {
    fn resolve(&self, reference: &str) -> Result<SecretValue, SecretError> {
        let name = after_scheme(reference, "env")?;
        if !valid_env_name(name) {
            return Err(bad(ENV_NAME_RULE));
        }
        read_env(name)
    }

    fn exists(&self, reference: &str) -> Result<bool, SecretError> {
        match self.resolve(reference) {
            Ok(_) => Ok(true),
            Err(SecretError::Unavailable { reason: Reason::NotThere | Reason::Empty, .. }) => Ok(false),
            Err(e) => Err(e),
        }
    }
}

// ---- the operating system's store ----

/// Vault unlock tokens. They authorize every secret in that vault, so they are not left in the operating system's store.
const SESSION_TOKEN_NAMES: &[&str] = &["bws-access-token", "op-service-account-token"];

fn is_session_token(name: &str) -> bool {
    SESSION_TOKEN_NAMES.contains(&name)
}

/// `keychain:ENTRY`: an entry of the operating system's credential store, under the service [`KEYCHAIN_SERVICE`]. The owner
/// puts a secret there through [`KeychainProvider::store`] once and the panel asks [`SecretProvider::exists`] after that.
/// The store of this machine starts locked: [`KeychainProvider::unlock`] opens reads for this process. Putting a secret in
/// and taking one out do not wait for that, because the owner is the one doing it.
pub struct KeychainProvider {
    store: Option<Arc<CredentialStore>>,
    /// Empty uses the entry name as written. Any other scope prefixes it, so two account profiles do not share a secret.
    scope: Mutex<String>,
    unlocked: AtomicBool,
    /// Bitwarden and 1Password tokens, keyed by the scoped entry name. Dropping the map wipes them.
    session: Mutex<HashMap<String, Zeroizing<String>>>,
}

const ENTRY_RULE: &str = "an entry's name is letters, digits, `.`, `_` and `-`, at most 128";

fn valid_entry_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= MAX_NAME && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// What a store's error comes to in this module's words. The error itself is dropped here, on purpose.
fn reason_of(error: &KeyError) -> Reason {
    match error {
        KeyError::NoEntry => Reason::NotThere,
        KeyError::NoStorageAccess(_) => Reason::Locked,
        KeyError::NoDefaultStore => Reason::NoStore,
        KeyError::BadEncoding(_) => Reason::NotText,
        KeyError::TooLong(_, _) => Reason::TooLong,
        _ => Reason::Unreadable,
    }
}

#[cfg(target_os = "windows")]
fn native_store() -> keyring_core::Result<Arc<CredentialStore>> {
    let store: Arc<CredentialStore> = windows_native_keyring_store::Store::new()?;
    Ok(store)
}

#[cfg(target_os = "macos")]
fn native_store() -> keyring_core::Result<Arc<CredentialStore>> {
    let store: Arc<CredentialStore> = apple_native_keyring_store::keychain::Store::new()?;
    Ok(store)
}

#[cfg(all(unix, not(any(target_os = "macos", target_os = "ios", target_os = "android"))))]
fn native_store() -> keyring_core::Result<Arc<CredentialStore>> {
    let store: Arc<CredentialStore> = zbus_secret_service_keyring_store::Store::new()?;
    Ok(store)
}

#[cfg(not(any(windows, all(unix, not(any(target_os = "ios", target_os = "android"))))))]
fn native_store() -> keyring_core::Result<Arc<CredentialStore>> {
    Err(KeyError::NoDefaultStore)
}

impl KeychainProvider {
    fn with_store(store: Option<Arc<CredentialStore>>, unlocked: bool) -> Self {
        Self { store, scope: Mutex::new(String::new()), unlocked: AtomicBool::new(unlocked), session: Mutex::new(HashMap::new()) }
    }

    /// The store of this operating system, locked until [`Self::unlock`]. An error when it cannot be opened (no Secret
    /// Service running, say).
    pub fn native() -> Result<Self, SecretError> {
        match native_store() {
            Ok(store) => Ok(Self::with_store(Some(store), false)),
            Err(e) => Err(SecretError::Unavailable { reference: "keychain".to_string(), reason: reason_of(&e) }),
        }
    }

    /// A given store: the in-memory one in tests. It starts unlocked, so a test that does not care about the session lock
    /// still reads what it stored.
    pub fn in_store(store: Arc<CredentialStore>) -> Self {
        Self::with_store(Some(store), true)
    }

    /// A provider whose every lookup says there is no store, so a `keychain:` reference fails the call and is not skipped.
    pub fn without_store() -> Self {
        Self::with_store(None, true)
    }

    /// Opens reads of the store for this process. It does not prompt the operating system: Credential Manager on Windows
    /// does not ask. Closing the app drops the permission and the vault tokens.
    pub fn unlock(&self) {
        self.unlocked.store(true, Ordering::Release);
    }

    /// Closes reads and wipes the vault tokens held for this process.
    pub fn lock(&self) {
        self.unlocked.store(false, Ordering::Release);
        self.session.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clear();
    }

    pub fn is_unlocked(&self) -> bool {
        self.unlocked.load(Ordering::Acquire)
    }

    /// The account profile whose entries this provider reads and writes. Empty is the original unprefixed store.
    pub fn set_scope(&self, scope: &str) {
        *self.scope.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = scope.to_string();
    }

    fn scoped_name(&self, name: &str) -> Result<String, SecretError> {
        let scope = self.scope.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
        let full = if scope.is_empty() { name.to_string() } else { format!("{scope}.{name}") };
        if !valid_entry_name(&full) {
            return Err(bad(ENTRY_RULE));
        }
        Ok(full)
    }

    fn entry_of(&self, stored: &str, name: &str) -> Result<Entry, SecretError> {
        let store = self.store.as_ref().ok_or_else(|| unavailable("keychain", name, Reason::NoStore))?;
        Entry::new_in_store(store, KEYCHAIN_SERVICE, stored).map_err(|e| unavailable("keychain", name, reason_of(&e)))
    }

    /// Remove a durable copy. A missing entry is already gone. A vault token with no store has nothing durable to remove.
    fn forget_durable(&self, stored: &str, name: &str) -> Result<(), SecretError> {
        if self.store.is_none() {
            return if is_session_token(name) { Ok(()) } else { Err(unavailable("keychain", name, Reason::NoStore)) };
        }
        match self.entry_of(stored, name)?.delete_credential() {
            Ok(()) | Err(KeyError::NoEntry) => Ok(()),
            Err(e) => Err(unavailable("keychain", name, reason_of(&e))),
        }
    }

    fn remember_session(&self, stored: String, secret: &str) {
        self.session.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).insert(stored, Zeroizing::new(secret.to_string()));
    }

    /// Put a secret into the store, replacing what was there. A connection secret goes to the operating system's store.
    /// A Bitwarden or 1Password token is held in this process and the durable copy is deleted.
    pub fn store(&self, name: &str, secret: &str) -> Result<(), SecretError> {
        if secret.is_empty() {
            return Err(unavailable("keychain", name, Reason::Empty));
        }
        if secret.len() > MAX_SECRET_BYTES {
            return Err(unavailable("keychain", name, Reason::TooLong));
        }
        let stored = self.scoped_name(name)?;
        if is_session_token(name) {
            self.forget_durable(&stored, name)?;
            self.remember_session(stored, secret);
            return Ok(());
        }
        self.entry_of(&stored, name)?.set_password(secret).map_err(|e| unavailable("keychain", name, reason_of(&e)))
    }

    /// Remove an entry. An entry that is not there is already removed.
    pub fn remove(&self, name: &str) -> Result<(), SecretError> {
        let stored = self.scoped_name(name)?;
        if is_session_token(name) {
            self.session.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).remove(&stored);
            return self.forget_durable(&stored, name);
        }
        match self.entry_of(&stored, name)?.delete_credential() {
            Ok(()) | Err(KeyError::NoEntry) => Ok(()),
            Err(e) => Err(unavailable("keychain", name, reason_of(&e))),
        }
    }

    /// The text of an entry, wiped on drop; `None` when there is no entry. It is read as a password and not as raw bytes
    /// because each store decides how text is kept (Windows keeps it as UTF-16), and only the store can read it back.
    /// A vault token found in the store is moved into this process and deleted there, so the next read does not find it.
    fn password(&self, name: &str) -> Result<Option<Zeroizing<String>>, SecretError> {
        let stored = self.scoped_name(name)?;
        if !self.is_unlocked() {
            return Err(unavailable("keychain", name, Reason::Locked));
        }
        if is_session_token(name) {
            let held = self.session.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(value) = held.get(&stored) {
                return Ok(Some(Zeroizing::new(value.to_string())));
            }
        }
        let from_store = self.password_from_store(name, &stored)?;
        if is_session_token(name) {
            if let Some(value) = &from_store {
                self.remember_session(stored.clone(), value);
                if let Err(error) = self.forget_durable(&stored, name) {
                    self.session.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).remove(&stored);
                    return Err(error);
                }
            }
        }
        Ok(from_store)
    }

    fn password_from_store(&self, name: &str, stored: &str) -> Result<Option<Zeroizing<String>>, SecretError> {
        match self.entry_of(stored, name)?.get_password() {
            Ok(text) => Ok(Some(Zeroizing::new(text))),
            Err(KeyError::NoEntry) => Ok(None),
            Err(KeyError::BadEncoding(mut bytes)) => {
                bytes.zeroize();
                Err(unavailable("keychain", name, Reason::NotText))
            }
            Err(e) => Err(unavailable("keychain", name, reason_of(&e))),
        }
    }
}

impl SecretProvider for KeychainProvider {
    fn resolve(&self, reference: &str) -> Result<SecretValue, SecretError> {
        let name = after_scheme(reference, "keychain")?;
        let text = self.password(name)?.ok_or_else(|| unavailable("keychain", name, Reason::NotThere))?;
        if text.is_empty() {
            return Err(unavailable("keychain", name, Reason::Empty));
        }
        Ok(SecretValue(text))
    }

    fn exists(&self, reference: &str) -> Result<bool, SecretError> {
        let name = after_scheme(reference, "keychain")?;
        match self.password(name) {
            Ok(found) => Ok(found.is_some_and(|text| !text.is_empty())),
            // An entry that holds something that is not text is there, and `resolve` says why it cannot be used.
            Err(SecretError::Unavailable { reason: Reason::NotText, .. }) => Ok(true),
            Err(e) => Err(e),
        }
    }
}

// ---- choosing by scheme ----

/// The providers, by the scheme of a reference.
pub struct Secrets {
    providers: HashMap<String, Box<dyn SecretProvider>>,
}

impl Secrets {
    pub fn empty() -> Self {
        Self { providers: HashMap::new() }
    }

    pub fn with(mut self, scheme: &str, provider: Box<dyn SecretProvider>) -> Self {
        self.providers.insert(scheme.to_string(), provider);
        self
    }

    /// What the app uses: the environment, and this operating system's store. When that store cannot be opened a
    /// `keychain:` reference still fails the call, as "no credential store", and is not treated as unknown.
    pub fn standard() -> Self {
        let keychain = KeychainProvider::native().unwrap_or_else(|_| KeychainProvider::without_store());
        Self::empty().with("env", Box::new(EnvProvider)).with("keychain", Box::new(keychain))
    }

    fn provider_of(&self, reference: &str) -> Result<&dyn SecretProvider, SecretError> {
        let scheme = match reference.split_once(':') {
            Some((s, _)) if !s.is_empty() && s.len() <= 16 && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') => s,
            _ => return Err(bad("a reference is `scheme:name`, such as `keychain:notion`")),
        };
        match self.providers.get(scheme) {
            Some(p) => Ok(p.as_ref()),
            None => Err(bad(&format!("no provider reads the scheme `{scheme}`"))),
        }
    }
}

/// A provider that is shared, so that the panel's way of putting a secret in and the way a call reads it are one store.
impl<T: SecretProvider + ?Sized> SecretProvider for Arc<T> {
    fn resolve(&self, reference: &str) -> Result<SecretValue, SecretError> {
        (**self).resolve(reference)
    }

    fn exists(&self, reference: &str) -> Result<bool, SecretError> {
        (**self).exists(reference)
    }
}

impl SecretProvider for Secrets {
    fn resolve(&self, reference: &str) -> Result<SecretValue, SecretError> {
        self.provider_of(reference)?.resolve(reference)
    }

    fn exists(&self, reference: &str) -> Result<bool, SecretError> {
        self.provider_of(reference)?.exists(reference)
    }
}
