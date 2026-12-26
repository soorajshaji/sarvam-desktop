//! Serializable error returned by every Tauri command.

use sarvam_sdk::{ErrorKind, SarvamError};
use serde::Serialize;

/// `{ kind, message }` on the wire. `kind` is camelCase and matches
/// `sarvam_sdk::ErrorKind` for API errors, plus app-level kinds.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CmdError {
    pub kind: String,
    pub message: String,
}

impl CmdError {
    pub fn new(kind: &str, message: impl Into<String>) -> Self {
        CmdError { kind: kind.to_string(), message: message.into() }
    }

    pub fn no_key() -> Self {
        CmdError::new("noApiKey", "No Sarvam API key configured. Add one in Settings.")
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        CmdError::new("invalidInput", message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        CmdError::new("internal", message)
    }
}

impl std::fmt::Display for CmdError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.kind, self.message)
    }
}

impl std::error::Error for CmdError {}

pub fn kind_str(kind: ErrorKind) -> String {
    serde_json::to_value(kind)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "api".into())
}

impl From<SarvamError> for CmdError {
    fn from(e: SarvamError) -> Self {
        CmdError { kind: kind_str(e.kind()), message: e.to_string() }
    }
}

pub type CmdResult<T> = Result<T, CmdError>;
