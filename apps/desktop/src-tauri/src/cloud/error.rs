use serde::{Deserialize, Serialize};
use std::fmt;

/// Cloud Backend Error Taxonomy with strict HTTP status mapping
/// and complete security-safe redacting (no secret leakage).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum CloudError {
    Unauthorized(String),
    Forbidden(String),
    NotFound(String),
    BadRequest(String),
    Conflict(String),
    AccountInactive(String),
    BusinessInactive(String),
    UserInactive(String),
    DeviceRevoked(String),
    DeviceMismatch(String),
    TokenExpired(String),
    TokenRevoked(String),
    DatabaseError(String),
    Internal(String),
}

impl CloudError {
    pub fn http_status_code(&self) -> u16 {
        match self {
            CloudError::Unauthorized(_) => 401,
            CloudError::TokenExpired(_) => 401,
            CloudError::TokenRevoked(_) => 401,
            CloudError::Forbidden(_) => 403,
            CloudError::AccountInactive(_) => 403,
            CloudError::BusinessInactive(_) => 403,
            CloudError::UserInactive(_) => 403,
            CloudError::DeviceRevoked(_) => 403,
            CloudError::DeviceMismatch(_) => 403,
            CloudError::NotFound(_) => 404,
            CloudError::BadRequest(_) => 400,
            CloudError::Conflict(_) => 409,
            CloudError::DatabaseError(_) => 500,
            CloudError::Internal(_) => 500,
        }
    }

    pub fn error_code(&self) -> &'static str {
        match self {
            CloudError::Unauthorized(_) => "UNAUTHORIZED",
            CloudError::TokenExpired(_) => "TOKEN_EXPIRED",
            CloudError::TokenRevoked(_) => "TOKEN_REVOKED",
            CloudError::Forbidden(_) => "FORBIDDEN",
            CloudError::AccountInactive(_) => "ACCOUNT_INACTIVE",
            CloudError::BusinessInactive(_) => "BUSINESS_INACTIVE",
            CloudError::UserInactive(_) => "USER_INACTIVE",
            CloudError::DeviceRevoked(_) => "DEVICE_REVOKED",
            CloudError::DeviceMismatch(_) => "DEVICE_MISMATCH",
            CloudError::NotFound(_) => "NOT_FOUND",
            CloudError::BadRequest(_) => "BAD_REQUEST",
            CloudError::Conflict(_) => "CONFLICT",
            CloudError::DatabaseError(_) => "DATABASE_ERROR",
            CloudError::Internal(_) => "INTERNAL_ERROR",
        }
    }
}

impl fmt::Display for CloudError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CloudError::Unauthorized(msg) => write!(f, "Unauthorized: {}", msg),
            CloudError::TokenExpired(msg) => write!(f, "Token expired: {}", msg),
            CloudError::TokenRevoked(msg) => write!(f, "Token revoked: {}", msg),
            CloudError::Forbidden(msg) => write!(f, "Forbidden: {}", msg),
            CloudError::AccountInactive(msg) => write!(f, "Account inactive: {}", msg),
            CloudError::BusinessInactive(msg) => write!(f, "Business inactive: {}", msg),
            CloudError::UserInactive(msg) => write!(f, "User inactive: {}", msg),
            CloudError::DeviceRevoked(msg) => write!(f, "Device revoked: {}", msg),
            CloudError::DeviceMismatch(msg) => write!(f, "Device mismatch: {}", msg),
            CloudError::NotFound(msg) => write!(f, "Not found: {}", msg),
            CloudError::BadRequest(msg) => write!(f, "Bad request: {}", msg),
            CloudError::Conflict(msg) => write!(f, "Conflict: {}", msg),
            CloudError::DatabaseError(_) => write!(f, "Database error: operation failed"),
            CloudError::Internal(msg) => write!(f, "Internal error: {}", msg),
        }
    }
}

impl std::error::Error for CloudError {}

impl From<rusqlite::Error> for CloudError {
    fn from(err: rusqlite::Error) -> Self {
        CloudError::DatabaseError(err.to_string())
    }
}
