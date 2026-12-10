use serde::{Deserialize, Serialize};
use std::fmt;

/// Error taxonomy for Control Center platform administrative boundary.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum ControlCenterError {
    Unauthorized(String),
    Forbidden(String),
    NotFound(String),
    BadRequest(String),
    Conflict(String),
    TooManyRequests(String),
    AdminSuspended(String),
    InvalidStateTransition(String),
    TokenExpired(String),
    TokenRevoked(String),
    DatabaseError(String),
    Internal(String),
}

impl ControlCenterError {
    pub fn http_status_code(&self) -> u16 {
        match self {
            ControlCenterError::Unauthorized(_) => 401,
            ControlCenterError::TokenExpired(_) => 401,
            ControlCenterError::TokenRevoked(_) => 401,
            ControlCenterError::Forbidden(_) => 403,
            ControlCenterError::AdminSuspended(_) => 403,
            ControlCenterError::NotFound(_) => 404,
            ControlCenterError::BadRequest(_) => 400,
            ControlCenterError::Conflict(_) => 409,
            ControlCenterError::TooManyRequests(_) => 429,
            ControlCenterError::InvalidStateTransition(_) => 400,
            ControlCenterError::DatabaseError(_) => 500,
            ControlCenterError::Internal(_) => 500,
        }
    }

    pub fn error_code(&self) -> &'static str {
        match self {
            ControlCenterError::Unauthorized(_) => "UNAUTHORIZED",
            ControlCenterError::TokenExpired(_) => "TOKEN_EXPIRED",
            ControlCenterError::TokenRevoked(_) => "TOKEN_REVOKED",
            ControlCenterError::Forbidden(_) => "FORBIDDEN",
            ControlCenterError::AdminSuspended(_) => "ADMIN_SUSPENDED",
            ControlCenterError::NotFound(_) => "NOT_FOUND",
            ControlCenterError::BadRequest(_) => "BAD_REQUEST",
            ControlCenterError::Conflict(_) => "CONFLICT",
            ControlCenterError::TooManyRequests(_) => "TOO_MANY_REQUESTS",
            ControlCenterError::InvalidStateTransition(_) => "INVALID_STATE_TRANSITION",
            ControlCenterError::DatabaseError(_) => "DATABASE_ERROR",
            ControlCenterError::Internal(_) => "INTERNAL_ERROR",
        }
    }

    /// Returns a client-safe HTTP error message that redacts internal SQLite/crypto details.
    pub fn safe_http_message(&self) -> String {
        match self {
            ControlCenterError::DatabaseError(_) => "Database error: operation failed".to_string(),
            ControlCenterError::Internal(_) => "Internal authentication service error".to_string(),
            other => other.to_string(),
        }
    }
}

impl fmt::Display for ControlCenterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ControlCenterError::Unauthorized(msg) => write!(f, "Unauthorized: {}", msg),
            ControlCenterError::TokenExpired(msg) => write!(f, "Session expired: {}", msg),
            ControlCenterError::TokenRevoked(msg) => write!(f, "Session revoked: {}", msg),
            ControlCenterError::Forbidden(msg) => write!(f, "Forbidden: {}", msg),
            ControlCenterError::AdminSuspended(msg) => {
                write!(f, "Admin account suspended: {}", msg)
            }
            ControlCenterError::NotFound(msg) => write!(f, "Not found: {}", msg),
            ControlCenterError::BadRequest(msg) => write!(f, "Bad request: {}", msg),
            ControlCenterError::Conflict(msg) => write!(f, "Conflict: {}", msg),
            ControlCenterError::TooManyRequests(msg) => write!(f, "Too many requests: {}", msg),
            ControlCenterError::InvalidStateTransition(msg) => {
                write!(f, "Invalid state transition: {}", msg)
            }
            ControlCenterError::DatabaseError(msg) => write!(f, "Database error: {}", msg),
            ControlCenterError::Internal(msg) => write!(f, "Internal error: {}", msg),
        }
    }
}

impl std::error::Error for ControlCenterError {}

impl From<rusqlite::Error> for ControlCenterError {
    fn from(err: rusqlite::Error) -> Self {
        ControlCenterError::DatabaseError(err.to_string())
    }
}

impl From<String> for ControlCenterError {
    fn from(s: String) -> Self {
        ControlCenterError::BadRequest(s)
    }
}

impl From<crate::cloud::error::CloudError> for ControlCenterError {
    fn from(err: crate::cloud::error::CloudError) -> Self {
        match err {
            crate::cloud::error::CloudError::DatabaseError(e) => {
                ControlCenterError::DatabaseError(e)
            }
            crate::cloud::error::CloudError::NotFound(m) => ControlCenterError::NotFound(m),
            crate::cloud::error::CloudError::Unauthorized(m) => ControlCenterError::Unauthorized(m),
            crate::cloud::error::CloudError::Forbidden(m) => ControlCenterError::Forbidden(m),
            crate::cloud::error::CloudError::BadRequest(m) => ControlCenterError::BadRequest(m),
            crate::cloud::error::CloudError::TokenExpired(m) => ControlCenterError::TokenExpired(m),
            crate::cloud::error::CloudError::TokenRevoked(m) => ControlCenterError::TokenRevoked(m),
            crate::cloud::error::CloudError::AccountInactive(m) => ControlCenterError::Forbidden(m),
            crate::cloud::error::CloudError::Internal(m) => ControlCenterError::Internal(m),
            other => ControlCenterError::Internal(other.to_string()),
        }
    }
}
