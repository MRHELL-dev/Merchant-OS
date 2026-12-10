use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceAuthError {
    DeviceNotFound(String),
    DeviceRevoked(String),
    DeviceAccountMismatch,
    PairingRequestNotFound(String),
    PairingRequestExpired,
    PairingRequestAlreadyConsumed,
    PairingRequestRevoked,
    PairingAttemptsExceeded,
    PairingUnauthorized(String),
    InvalidPairingPin { remaining_attempts: u32 },
    InvalidPairingToken,
    MerchantAccountNotFound(String),
    MerchantAccountInactive(String),
    EntitlementNotFound(String),
    EntitlementRevoked(String),
    EntitlementExpired(String),
    EntitlementAccountMismatch,
    DatabaseError(String),
    ValidationError(String),
    InternalError(String),
}

impl fmt::Display for DeviceAuthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DeviceAuthError::DeviceNotFound(id) => write!(f, "DEVICE_NOT_FOUND: Device '{}' not found", id),
            DeviceAuthError::DeviceRevoked(id) => write!(f, "DEVICE_REVOKED: Device '{}' is revoked", id),
            DeviceAuthError::DeviceAccountMismatch => write!(f, "DEVICE_ACCOUNT_MISMATCH: Device does not belong to the target Merchant Account"),
            DeviceAuthError::PairingRequestNotFound(id) => write!(f, "PAIRING_REQUEST_NOT_FOUND: Pairing request '{}' not found", id),
            DeviceAuthError::PairingRequestExpired => write!(f, "PAIRING_REQUEST_EXPIRED: Pairing request has expired"),
            DeviceAuthError::PairingRequestAlreadyConsumed => write!(f, "PAIRING_REQUEST_ALREADY_CONSUMED: Pairing request has already been consumed and cannot be reused"),
            DeviceAuthError::PairingRequestRevoked => write!(f, "PAIRING_REQUEST_REVOKED: Pairing request was revoked"),
            DeviceAuthError::PairingAttemptsExceeded => write!(f, "PAIRING_ATTEMPTS_EXCEEDED: Maximum pairing verification attempts exceeded"),
            DeviceAuthError::PairingUnauthorized(msg) => write!(f, "PAIRING_UNAUTHORIZED: {}", msg),
            DeviceAuthError::InvalidPairingPin { remaining_attempts } => write!(f, "INVALID_PAIRING_PIN: Invalid pairing PIN. {} attempts remaining", remaining_attempts),
            DeviceAuthError::InvalidPairingToken => write!(f, "INVALID_PAIRING_TOKEN: Invalid pairing token challenge"),
            DeviceAuthError::MerchantAccountNotFound(id) => write!(f, "MERCHANT_ACCOUNT_NOT_FOUND: Merchant account '{}' not found", id),
            DeviceAuthError::MerchantAccountInactive(id) => write!(f, "MERCHANT_ACCOUNT_INACTIVE: Merchant account '{}' is not active", id),
            DeviceAuthError::EntitlementNotFound(id) => write!(f, "ENTITLEMENT_NOT_FOUND: Device '{}' has no access entitlement", id),
            DeviceAuthError::EntitlementRevoked(id) => write!(f, "ENTITLEMENT_REVOKED: Access entitlement for device '{}' is revoked", id),
            DeviceAuthError::EntitlementExpired(id) => write!(f, "ENTITLEMENT_EXPIRED: Access entitlement for device '{}' has expired", id),
            DeviceAuthError::EntitlementAccountMismatch => write!(f, "ENTITLEMENT_ACCOUNT_MISMATCH: Entitlement does not belong to the specified Merchant Account"),
            DeviceAuthError::DatabaseError(msg) => write!(f, "DATABASE_ERROR: {}", msg),
            DeviceAuthError::ValidationError(msg) => write!(f, "VALIDATION_ERROR: {}", msg),
            DeviceAuthError::InternalError(msg) => write!(f, "INTERNAL_ERROR: {}", msg),
        }
    }
}

impl std::error::Error for DeviceAuthError {}

impl From<rusqlite::Error> for DeviceAuthError {
    fn from(err: rusqlite::Error) -> Self {
        DeviceAuthError::DatabaseError(err.to_string())
    }
}

impl From<crate::identity::IdentityError> for DeviceAuthError {
    fn from(err: crate::identity::IdentityError) -> Self {
        match err {
            crate::identity::IdentityError::MerchantAccountNotFound(id) => DeviceAuthError::MerchantAccountNotFound(id),
            crate::identity::IdentityError::DeviceNotFound(id) => DeviceAuthError::DeviceNotFound(id),
            crate::identity::IdentityError::DatabaseError(msg) => DeviceAuthError::DatabaseError(msg),
            crate::identity::IdentityError::ValidationError(msg) => DeviceAuthError::ValidationError(msg),
            other => DeviceAuthError::InternalError(other.to_string()),
        }
    }
}

impl From<crate::auth_session::error::AuthSessionError> for DeviceAuthError {
    fn from(err: crate::auth_session::error::AuthSessionError) -> Self {
        match err {
            crate::auth_session::error::AuthSessionError::SessionNotFound(_) => DeviceAuthError::PairingUnauthorized("Invalid or inactive session".to_string()),
            crate::auth_session::error::AuthSessionError::SessionExpired => DeviceAuthError::PairingUnauthorized("Session expired".to_string()),
            crate::auth_session::error::AuthSessionError::SessionRevoked => DeviceAuthError::PairingUnauthorized("Session revoked".to_string()),
            crate::auth_session::error::AuthSessionError::MerchantAccountNotFound(id) => DeviceAuthError::MerchantAccountNotFound(id),
            crate::auth_session::error::AuthSessionError::AccountSuspended(id) => DeviceAuthError::MerchantAccountInactive(format!("Merchant account '{}' is suspended", id)),
            crate::auth_session::error::AuthSessionError::AccountClosed(id) => DeviceAuthError::MerchantAccountInactive(format!("Merchant account '{}' is closed", id)),
            crate::auth_session::error::AuthSessionError::DeviceNotFound(id) => DeviceAuthError::DeviceNotFound(id),
            crate::auth_session::error::AuthSessionError::DeviceRevoked(id) => DeviceAuthError::DeviceRevoked(id),
            crate::auth_session::error::AuthSessionError::DeviceAccountMismatch => DeviceAuthError::DeviceAccountMismatch,
            crate::auth_session::error::AuthSessionError::DatabaseError(msg) => DeviceAuthError::DatabaseError(msg),
            other => DeviceAuthError::InternalError(other.to_string()),
        }
    }
}

impl From<DeviceAuthError> for crate::engine::EngineError {
    fn from(err: DeviceAuthError) -> Self {
        crate::engine::EngineError::DatabaseError(err.to_string())
    }
}
