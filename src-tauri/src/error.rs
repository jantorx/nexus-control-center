use serde::{Serialize, Serializer};
use thiserror::Error;

/// Machine-readable error category serialized to the frontend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NexusErrorCode {
    NotImplemented,
    ValidationFailed,
    PermissionDenied,
    PolicyBlocked,
    NotFound,
    Conflict,
    CommandFailed,
    IoError,
    DatabaseError,
    NetworkError,
    ParseError,
    Timeout,
    Cancelled,
    Internal,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SerializedError<'a> {
    code: NexusErrorCode,
    message: &'a str,
    details: Option<&'a str>,
    recoverable: bool,
}

/// Structured backend error returned by all Tauri IPC commands.
#[derive(Debug, Error)]
pub enum NexusError {
    #[error("Feature not yet implemented: {message}")]
    NotImplemented { message: String },

    #[error("Validation failed: {message}")]
    ValidationFailed {
        message: String,
        details: Option<String>,
    },

    #[error("Permission denied: {message}")]
    PermissionDenied {
        message: String,
        details: Option<String>,
    },

    #[error("Blocked by safety policy: {message}")]
    PolicyBlocked {
        message: String,
        details: Option<String>,
    },

    #[error("Not found: {message}")]
    NotFound { message: String },

    #[error("Operation conflict: {message}")]
    Conflict { message: String },

    #[error("Command execution failed: {message}")]
    CommandFailed {
        message: String,
        details: Option<String>,
    },

    #[error("I/O error: {message}")]
    IoError {
        message: String,
        details: Option<String>,
    },

    #[error("Database error: {message}")]
    DatabaseError {
        message: String,
        details: Option<String>,
    },

    #[error("Network error: {message}")]
    NetworkError {
        message: String,
        details: Option<String>,
    },

    #[error("Parse error: {message}")]
    ParseError {
        message: String,
        details: Option<String>,
    },

    #[error("Operation timed out: {message}")]
    Timeout { message: String },

    #[error("Operation cancelled: {message}")]
    Cancelled { message: String },

    #[error("Internal error: {message}")]
    Internal {
        message: String,
        details: Option<String>,
    },
}

pub type NexusResult<T> = Result<T, NexusError>;

impl NexusError {
    pub fn not_implemented(feature: impl Into<String>) -> Self {
        Self::NotImplemented {
            message: feature.into(),
        }
    }

    pub fn validation(message: impl Into<String>) -> Self {
        Self::ValidationFailed {
            message: message.into(),
            details: None,
        }
    }

    pub fn validation_with_details(
        message: impl Into<String>,
        details: impl Into<String>,
    ) -> Self {
        Self::ValidationFailed {
            message: message.into(),
            details: Some(details.into()),
        }
    }

    pub fn permission_denied(message: impl Into<String>) -> Self {
        Self::PermissionDenied {
            message: message.into(),
            details: None,
        }
    }

    pub fn policy_blocked(message: impl Into<String>, details: impl Into<String>) -> Self {
        Self::PolicyBlocked {
            message: message.into(),
            details: Some(details.into()),
        }
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::NotFound {
            message: message.into(),
        }
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::Conflict {
            message: message.into(),
        }
    }

    pub fn command_failed(message: impl Into<String>, details: Option<String>) -> Self {
        Self::CommandFailed {
            message: message.into(),
            details,
        }
    }

    pub fn parse(message: impl Into<String>, details: Option<String>) -> Self {
        Self::ParseError {
            message: message.into(),
            details,
        }
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::Internal {
            message: message.into(),
            details: None,
        }
    }

    pub fn code(&self) -> NexusErrorCode {
        match self {
            Self::NotImplemented { .. } => NexusErrorCode::NotImplemented,
            Self::ValidationFailed { .. } => NexusErrorCode::ValidationFailed,
            Self::PermissionDenied { .. } => NexusErrorCode::PermissionDenied,
            Self::PolicyBlocked { .. } => NexusErrorCode::PolicyBlocked,
            Self::NotFound { .. } => NexusErrorCode::NotFound,
            Self::Conflict { .. } => NexusErrorCode::Conflict,
            Self::CommandFailed { .. } => NexusErrorCode::CommandFailed,
            Self::IoError { .. } => NexusErrorCode::IoError,
            Self::DatabaseError { .. } => NexusErrorCode::DatabaseError,
            Self::NetworkError { .. } => NexusErrorCode::NetworkError,
            Self::ParseError { .. } => NexusErrorCode::ParseError,
            Self::Timeout { .. } => NexusErrorCode::Timeout,
            Self::Cancelled { .. } => NexusErrorCode::Cancelled,
            Self::Internal { .. } => NexusErrorCode::Internal,
        }
    }

    pub fn message_str(&self) -> &str {
        match self {
            Self::NotImplemented { message }
            | Self::ValidationFailed { message, .. }
            | Self::PermissionDenied { message, .. }
            | Self::PolicyBlocked { message, .. }
            | Self::NotFound { message }
            | Self::Conflict { message }
            | Self::CommandFailed { message, .. }
            | Self::IoError { message, .. }
            | Self::DatabaseError { message, .. }
            | Self::NetworkError { message, .. }
            | Self::ParseError { message, .. }
            | Self::Timeout { message }
            | Self::Cancelled { message }
            | Self::Internal { message, .. } => message,
        }
    }

    pub fn details_str(&self) -> Option<&str> {
        match self {
            Self::ValidationFailed { details, .. }
            | Self::PermissionDenied { details, .. }
            | Self::PolicyBlocked { details, .. }
            | Self::CommandFailed { details, .. }
            | Self::IoError { details, .. }
            | Self::DatabaseError { details, .. }
            | Self::NetworkError { details, .. }
            | Self::ParseError { details, .. }
            | Self::Internal { details, .. } => details.as_deref(),
            _ => None,
        }
    }

    pub fn is_recoverable(&self) -> bool {
        !matches!(
            self,
            Self::PolicyBlocked { .. } | Self::DatabaseError { .. } | Self::Internal { .. }
        )
    }
}

impl Serialize for NexusError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let payload = SerializedError {
            code: self.code(),
            message: self.message_str(),
            details: self.details_str(),
            recoverable: self.is_recoverable(),
        };
        payload.serialize(serializer)
    }
}

impl From<std::io::Error> for NexusError {
    fn from(err: std::io::Error) -> Self {
        Self::IoError {
            message: err.to_string(),
            details: None,
        }
    }
}

impl From<rusqlite::Error> for NexusError {
    fn from(err: rusqlite::Error) -> Self {
        Self::DatabaseError {
            message: err.to_string(),
            details: None,
        }
    }
}

impl From<serde_json::Error> for NexusError {
    fn from(err: serde_json::Error) -> Self {
        Self::ParseError {
            message: err.to_string(),
            details: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_error_envelope_as_expected() {
        let err = NexusError::policy_blocked("Essential package protected", "systemd");
        let json = serde_json::to_value(&err).expect("serialize NexusError");
        assert_eq!(json["code"], "POLICY_BLOCKED");
        assert_eq!(json["message"], "Essential package protected");
        assert_eq!(json["details"], "systemd");
        assert_eq!(json["recoverable"], false);
    }
}
