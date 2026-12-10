use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum IdentityError {
    MerchantAccountNotFound(String),
    BusinessNotFound(String),
    UserNotFound(String),
    DeviceNotFound(String),
    DuplicateMobileNumber(String),
    InvalidMobileNumber(String),
    DuplicateDeviceId(String),
    DuplicateBusinessUser(String),
    InvalidAccountStatus(String),
    InvalidBusinessStatus(String),
    InvalidBusinessUserRole(String),
    InvalidBusinessUserStatus(String),
    InvalidDeviceType(String),
    InvalidDeviceStatus(String),
    ValidationError(String),
    DatabaseError(String),
}

impl fmt::Display for IdentityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IdentityError::MerchantAccountNotFound(id) => write!(f, "Merchant Account '{}' not found", id),
            IdentityError::BusinessNotFound(id) => write!(f, "Business '{}' not found", id),
            IdentityError::UserNotFound(id) => write!(f, "User '{}' not found", id),
            IdentityError::DeviceNotFound(id) => write!(f, "Device '{}' not found", id),
            IdentityError::DuplicateMobileNumber(num) => write!(f, "Mobile number '{}' is already registered to an existing account", num),
            IdentityError::InvalidMobileNumber(msg) => write!(f, "Invalid mobile number: {}", msg),
            IdentityError::DuplicateDeviceId(id) => write!(f, "Device ID '{}' is already registered", id),
            IdentityError::DuplicateBusinessUser(msg) => write!(f, "Business user membership already exists: {}", msg),
            IdentityError::InvalidAccountStatus(s) => write!(f, "Invalid account status '{}'. Supported: ACTIVE, SUSPENDED, CLOSED", s),
            IdentityError::InvalidBusinessStatus(s) => write!(f, "Invalid business status '{}'. Supported: ACTIVE, ARCHIVED", s),
            IdentityError::InvalidBusinessUserRole(r) => write!(f, "Invalid business user role '{}'. Supported: OWNER, EMPLOYEE", r),
            IdentityError::InvalidBusinessUserStatus(s) => write!(f, "Invalid business user status '{}'. Supported: ACTIVE, DISABLED", s),
            IdentityError::InvalidDeviceType(t) => write!(f, "Invalid device type '{}'. Supported: DESKTOP, MOBILE, TABLET", t),
            IdentityError::InvalidDeviceStatus(s) => write!(f, "Invalid device status '{}'. Supported: ACTIVE, REVOKED", s),
            IdentityError::ValidationError(msg) => write!(f, "Validation error: {}", msg),
            IdentityError::DatabaseError(msg) => write!(f, "Database error: {}", msg),
        }
    }
}

impl std::error::Error for IdentityError {}

impl From<rusqlite::Error> for IdentityError {
    fn from(err: rusqlite::Error) -> Self {
        IdentityError::DatabaseError(err.to_string())
    }
}

impl From<IdentityError> for crate::db::operations::BusinessError {
    fn from(err: IdentityError) -> Self {
        crate::db::operations::BusinessError::DatabaseError(err.to_string())
    }
}
