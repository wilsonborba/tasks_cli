//! Deterministic error taxonomy and exit codes for humans and AI agents.

use std::fmt;

use serde_json::{Value, json};

use crate::domain::models::auth::AuthFailure;

/// Deterministic process exit codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum ExitCode {
    Ok = 0,
    Usage = 2,
    Auth = 3,
    NotFound = 4,
    Conflict = 5,
    Network = 6,
}

impl ExitCode {
    pub fn as_i32(self) -> i32 {
        self as i32
    }
}

#[derive(Debug, Clone)]
pub struct CliError {
    pub exit_code: ExitCode,
    pub code: String,
    pub message: String,
    pub status: Option<u16>,
    pub details: Option<Value>,
}

impl CliError {
    pub fn usage(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            exit_code: ExitCode::Usage,
            code: code.into(),
            message: message.into(),
            status: None,
            details: None,
        }
    }

    pub fn auth(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            exit_code: ExitCode::Auth,
            code: code.into(),
            message: message.into(),
            status: Some(401),
            details: None,
        }
    }

    pub fn not_found(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            exit_code: ExitCode::NotFound,
            code: code.into(),
            message: message.into(),
            status: Some(404),
            details: None,
        }
    }

    pub fn conflict(
        code: impl Into<String>,
        message: impl Into<String>,
        details: Option<Value>,
    ) -> Self {
        Self {
            exit_code: ExitCode::Conflict,
            code: code.into(),
            message: message.into(),
            status: Some(409),
            details,
        }
    }

    pub fn network(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            exit_code: ExitCode::Network,
            code: code.into(),
            message: message.into(),
            status: None,
            details: None,
        }
    }

    pub fn from_api(
        status: u16,
        code: impl Into<String>,
        message: impl Into<String>,
        details: Option<Value>,
    ) -> Self {
        let exit_code = match status {
            401 | 403 => ExitCode::Auth,
            404 => ExitCode::NotFound,
            409 => ExitCode::Conflict,
            400 | 422 => ExitCode::Usage,
            _ => ExitCode::Network,
        };
        Self {
            exit_code,
            code: code.into(),
            message: message.into(),
            status: Some(status),
            details,
        }
    }

    pub fn to_json(&self) -> Value {
        let mut err = json!({
            "code": self.code,
            "message": self.message,
            "exit_code": self.exit_code.as_i32(),
        });
        if let Some(status) = self.status {
            err["status"] = json!(status);
        }
        if let Some(details) = &self.details {
            err["details"] = details.clone();
        }
        json!({ "ok": false, "error": err })
    }
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}

impl std::error::Error for CliError {}

impl From<AuthFailure> for CliError {
    fn from(value: AuthFailure) -> Self {
        let (exit_code, code) = match value {
            AuthFailure::NotFinished => (ExitCode::Auth, "auth_not_finished"),
            AuthFailure::Expired => (ExitCode::Auth, "auth_expired"),
            AuthFailure::Used => (ExitCode::Auth, "auth_used"),
            AuthFailure::Cancelled => (ExitCode::Usage, "auth_cancelled"),
            AuthFailure::Refused => (ExitCode::Auth, "auth_refused"),
            AuthFailure::Invalid => (ExitCode::Auth, "auth_invalid"),
            AuthFailure::Disabled => (ExitCode::Auth, "auth_disabled"),
            AuthFailure::RateLimited => (ExitCode::Network, "rate_limited"),
            AuthFailure::Transport => (ExitCode::Network, "gateway_unreachable"),
            AuthFailure::Keyring => (ExitCode::Auth, "keyring_unavailable"),
            AuthFailure::Random => (ExitCode::Network, "random_unavailable"),
        };
        Self {
            exit_code,
            code: code.to_owned(),
            message: value.to_string(),
            status: None,
            details: None,
        }
    }
}
