use serde::{Deserialize, Serialize};
use std::fmt;

/// Sync Error Taxonomy with HTTP mapping and security safety.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum SyncError {
    Unauthorized(String),
    Forbidden(String),
    DeviceRevoked(String),
    CrossAccountViolation(String),
    DeviceMismatch(String),
    NotFound(String),
    BadRequest(String),
    InvalidSchema(String),
    ConflictDetected(String),
    DatabaseError(String),
    Internal(String),
}

impl SyncError {
    pub fn http_status_code(&self) -> u16 {
        match self {
            SyncError::Unauthorized(_) => 401,
            SyncError::Forbidden(_) => 403,
            SyncError::DeviceRevoked(_) => 403,
            SyncError::CrossAccountViolation(_) => 403,
            SyncError::DeviceMismatch(_) => 403,
            SyncError::NotFound(_) => 404,
            SyncError::BadRequest(_) => 400,
            SyncError::InvalidSchema(_) => 400,
            SyncError::ConflictDetected(_) => 409,
            SyncError::DatabaseError(_) => 500,
            SyncError::Internal(_) => 500,
        }
    }

    pub fn error_code(&self) -> &'static str {
        match self {
            SyncError::Unauthorized(_) => "UNAUTHORIZED",
            SyncError::Forbidden(_) => "FORBIDDEN",
            SyncError::DeviceRevoked(_) => "DEVICE_REVOKED",
            SyncError::CrossAccountViolation(_) => "CROSS_ACCOUNT_FORBIDDEN",
            SyncError::DeviceMismatch(_) => "DEVICE_MISMATCH",
            SyncError::NotFound(_) => "NOT_FOUND",
            SyncError::BadRequest(_) => "BAD_REQUEST",
            SyncError::InvalidSchema(_) => "INVALID_SCHEMA",
            SyncError::ConflictDetected(_) => "CONFLICT_DETECTED",
            SyncError::DatabaseError(_) => "DATABASE_ERROR",
            SyncError::Internal(_) => "INTERNAL_ERROR",
        }
    }
}

impl fmt::Display for SyncError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SyncError::Unauthorized(msg) => write!(f, "Unauthorized: {}", msg),
            SyncError::Forbidden(msg) => write!(f, "Forbidden: {}", msg),
            SyncError::DeviceRevoked(msg) => write!(f, "Device revoked: {}", msg),
            SyncError::CrossAccountViolation(msg) => write!(f, "Cross-account violation: {}", msg),
            SyncError::DeviceMismatch(msg) => write!(f, "Device mismatch: {}", msg),
            SyncError::NotFound(msg) => write!(f, "Not found: {}", msg),
            SyncError::BadRequest(msg) => write!(f, "Bad request: {}", msg),
            SyncError::InvalidSchema(msg) => write!(f, "Invalid schema: {}", msg),
            SyncError::ConflictDetected(msg) => write!(f, "Conflict detected: {}", msg),
            SyncError::DatabaseError(_) => write!(f, "Database error: operation failed"),
            SyncError::Internal(msg) => write!(f, "Internal error: {}", msg),
        }
    }
}

impl std::error::Error for SyncError {}

impl From<rusqlite::Error> for SyncError {
    fn from(err: rusqlite::Error) -> Self {
        SyncError::DatabaseError(err.to_string())
    }
}

impl From<serde_json::Error> for SyncError {
    fn from(err: serde_json::Error) -> Self {
        SyncError::BadRequest(format!("JSON serialization error: {}", err))
    }
}
