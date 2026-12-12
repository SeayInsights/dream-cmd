//! The approval gate's rules file (ADR 0019, which changes ADR 0012's third decision for v1): the profile the sessions run
//! under, the owner's custom profile and the rules the owner set with a scope of project or user, in one JSON file of
//! Dream Command's own, beside the audit log. It is read by the engine in Rust at every decision, so an edit takes effect at
//! once and a file that cannot be understood is noticed at once.
//!
//! **Fail closed.** No file is not a problem: the defaults apply (the Reviewer profile, no rules). A file that exists and
//! cannot be read, is larger than `MAX_RULES_BYTES`, is not valid JSON, has a field or a capability it does not know, has a
//! version this build does not know, or holds a rule that cannot be kept (a session rule, a project rule with no folder, an
//! empty id or tool name, the same id twice) is **unusable**, and while it is unusable the gate denies every request and says
//! why. A word that is not allow, ask or deny is a deny (`Decision`'s deserializer), and is not an error.
//!
//! Writes are atomic: the new file is written and made durable beside the old one, then renamed over it, after the rules in
//! it have been checked by the same rules a read applies. A file the gate would refuse to read is never written.
//!
//! This file is not signed and not chained: a script in the webview, or anything else that can write the app's data
//! directory, can change it (ADR 0013 and 0014 reach any file the user can). Every change the gate makes is in the audit log,
//! and a change made by hand is not.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::policy::{builder, custom_default, reviewer, ProfileName, ProfileSpec, Rule, Scope, Target};

/// The most of the file that is read. A larger file is unusable, never a partly read one.
pub const MAX_RULES_BYTES: u64 = 1024 * 1024;
pub const RULES_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    pub version: u32,
    /// The profile every session runs under in v1; per-agent profiles belong to the agent panel.
    pub profile: ProfileName,
    /// What the Custom profile says, whether or not it is the one in use.
    #[serde(default = "custom_default")]
    pub custom: ProfileSpec,
    #[serde(default)]
    pub rules: Vec<Rule>,
}

impl Default for Rules {
    /// What applies with no file: the Reviewer, which reads and changes nothing, and no rules.
    fn default() -> Rules {
        Rules { version: RULES_VERSION, profile: ProfileName::Reviewer, custom: custom_default(), rules: Vec::new() }
    }
}

impl Rules {
    /// The profile in use, as a spec.
    pub fn profile_spec(&self) -> ProfileSpec {
        match self.profile {
            ProfileName::Reviewer => reviewer(),
            ProfileName::Builder => builder(),
            ProfileName::Custom => self.custom.clone(),
        }
    }

    /// Whether the rules can be kept and read back: why not, if not.
    pub fn validate(&self) -> Result<(), String> {
        if self.version != RULES_VERSION {
            return Err(format!("it is version {}, and this build reads version {RULES_VERSION}", self.version));
        }
        let mut seen: HashSet<&str> = HashSet::new();
        for (index, rule) in self.rules.iter().enumerate() {
            let n = index + 1;
            if rule.id.trim().is_empty() {
                return Err(format!("rule {n} has no id"));
            }
            if !seen.insert(rule.id.as_str()) {
                return Err(format!("the id {} is used by more than one rule", rule.id));
            }
            if let Target::Tool(name) = &rule.target {
                if name.trim().is_empty() {
                    return Err(format!("rule {} names no tool", rule.id));
                }
            }
            match &rule.scope {
                Scope::Session(_) => return Err(format!("rule {} has a session scope, which is not kept in the file (it lasts as long as the session)", rule.id)),
                Scope::Project(folder) if folder.trim().is_empty() => return Err(format!("rule {} is for a project but names no folder", rule.id)),
                _ => {}
            }
            if rule.set_at.trim().is_empty() || rule.set_by.trim().is_empty() {
                return Err(format!("rule {} does not say when and by whom it was set", rule.id));
            }
        }
        Ok(())
    }
}

/// What reading the file found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Loaded {
    /// There is no file: the defaults apply.
    Missing(Rules),
    Ok(Rules),
    /// The file is there and unusable; the reason says what is wrong with it.
    Unusable(String),
}

impl Loaded {
    pub fn rules(&self) -> Option<&Rules> {
        match self {
            Loaded::Missing(rules) | Loaded::Ok(rules) => Some(rules),
            Loaded::Unusable(_) => None,
        }
    }
}

/// Where the file is: beside the audit log's folder, in the app's data directory.
pub fn rules_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("gate").join("rules.json")
}

/// Reads and checks the file. Never panics and never guesses: anything but a missing file or a good one is unusable.
pub fn load(path: &Path) -> Loaded {
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => {
            if meta.len() > MAX_RULES_BYTES {
                return Loaded::Unusable(format!("the file is too large to read ({} bytes; the limit is {MAX_RULES_BYTES})", meta.len()));
            }
        }
        Ok(_) => return Loaded::Unusable("its place holds something that is not a file".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Loaded::Missing(Rules::default()),
        Err(e) => return Loaded::Unusable(format!("the file could not be looked at: {e}")),
    }
    let bytes = {
        use std::io::Read;
        let mut bytes = Vec::new();
        let read = std::fs::File::open(path).and_then(|file| file.take(MAX_RULES_BYTES + 1).read_to_end(&mut bytes));
        match read {
            Ok(_) if bytes.len() as u64 > MAX_RULES_BYTES => return Loaded::Unusable(format!("the file is too large to read (more than {MAX_RULES_BYTES} bytes)")),
            Ok(_) => bytes,
            Err(e) => return Loaded::Unusable(format!("the file could not be read: {e}")),
        }
    };
    let rules: Rules = match serde_json::from_slice(&bytes) {
        Ok(rules) => rules,
        Err(e) => return Loaded::Unusable(format!("the file is not valid: {e}")),
    };
    match rules.validate() {
        Ok(()) => Loaded::Ok(rules),
        Err(why) => Loaded::Unusable(why),
    }
}

/// Writes the rules in one step. Rules that `validate` refuses are not written, and a failure leaves the old file as it was.
pub fn save(path: &Path, rules: &Rules) -> Result<(), String> {
    rules.validate().map_err(|why| format!("the rules were not saved: {why}"))?;
    let mut text = serde_json::to_string_pretty(rules).map_err(|e| format!("the rules were not saved: {e}"))?;
    text.push('\n');
    if text.len() as u64 > MAX_RULES_BYTES {
        return Err(format!("the rules were not saved: they would be larger than {MAX_RULES_BYTES} bytes"));
    }
    let parent = path.parent().ok_or_else(|| "the rules were not saved: the file has no folder".to_string())?;
    std::fs::create_dir_all(parent).map_err(|e| format!("the rules were not saved: the folder could not be made: {e}"))?;
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let temporary = path.with_file_name(format!("{name}.saving"));
    let result = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temporary, path)
    })();
    result.map_err(|e| {
        let _ = std::fs::remove_file(&temporary);
        format!("the rules were not saved: {e}")
    })
}
