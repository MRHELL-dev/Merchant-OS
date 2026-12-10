use crate::engine::EngineError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "details")]
pub enum LicenseError {
    LicenseNotFound,
    LicenseAlreadyActive,
    LicenseExpired,
    LicenseRevoked,
    LicenseInvalidVersion(u32),
    InvalidSignatureFormat,
    CryptographicSignatureInvalid,
    TamperedPayload,
    MerchantAccountMismatch,
    SubscriptionMismatch,
    DeviceBindingMismatch,
    SeatLimitExceeded { limit: i32, current: i32 },
    DeviceNotAuthorized,
    DeviceRevoked,
    DeviceEntitlementRevoked,
    LicenseUnauthorized,
    SubscriptionInvalid,
    AccountEntitlementInactive,
    UserDisabled,
    ClockRollbackDetected {
        max_observed_timestamp: String,
        current_timestamp: String,
    },
    Database(String),
    Json(String),
}

impl std::fmt::Display for LicenseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LicenseError::ClockRollbackDetected {
                max_observed_timestamp,
                current_timestamp,
            } => {
                write!(
                    f,
                    "System clock rollback detected: current system time ({}) is suspiciously behind last verified monotonic time ({}). System clock must be restored to resume access.",
                    current_timestamp, max_observed_timestamp
                )
            }
            LicenseError::LicenseNotFound => write!(f, "License grant not found"),
            LicenseError::LicenseAlreadyActive => write!(f, "License grant is already active"),
            LicenseError::LicenseExpired => write!(f, "License grant has expired"),
            LicenseError::LicenseRevoked => write!(f, "License grant has been revoked"),
            LicenseError::LicenseInvalidVersion(v) => {
                write!(f, "Unsupported license format version: {}", v)
            }
            LicenseError::InvalidSignatureFormat => {
                write!(f, "Invalid cryptographic signature encoding or length")
            }
            LicenseError::CryptographicSignatureInvalid => {
                write!(f, "Cryptographic signature verification failed")
            }
            LicenseError::TamperedPayload => {
                write!(f, "License payload does not match canonical signature attributes")
            }
            LicenseError::MerchantAccountMismatch => {
                write!(f, "License grant does not match the active Merchant Account")
            }
            LicenseError::SubscriptionMismatch => {
                write!(f, "License grant does not match the active account subscription")
            }
            LicenseError::DeviceBindingMismatch => {
                write!(f, "Device is not authorized under this license binding mode")
            }
            LicenseError::SeatLimitExceeded { limit, current } => {
                write!(
                    f,
                    "License device seat limit exceeded: {} of {} seats occupied",
                    current, limit
                )
            }
            LicenseError::DeviceNotAuthorized => write!(f, "Physical device is not authorized"),
            LicenseError::DeviceRevoked => write!(f, "Physical device authorization is revoked"),
            LicenseError::DeviceEntitlementRevoked => {
                write!(f, "Device access entitlement is inactive or revoked")
            }
            LicenseError::LicenseUnauthorized => {
                write!(f, "Only Owner or Admin users may administer license grants")
            }
            LicenseError::SubscriptionInvalid => {
                write!(f, "Underlying commercial subscription is inactive or cancelled")
            }
            LicenseError::AccountEntitlementInactive => {
                write!(f, "Merchant account entitlement is inactive")
            }
            LicenseError::UserDisabled => write!(f, "User account is disabled"),
            LicenseError::Database(msg) => write!(f, "Database error: {}", msg),
            LicenseError::Json(msg) => write!(f, "JSON parsing error: {}", msg),
        }
    }
}

impl std::error::Error for LicenseError {}

impl From<rusqlite::Error> for LicenseError {
    fn from(e: rusqlite::Error) -> Self {
        LicenseError::Database(e.to_string())
    }
}

impl From<serde_json::Error> for LicenseError {
    fn from(e: serde_json::Error) -> Self {
        LicenseError::Json(e.to_string())
    }
}

impl From<LicenseError> for EngineError {
    fn from(err: LicenseError) -> Self {
        EngineError::DatabaseError(err.to_string())
    }
}

impl From<LicenseError> for String {
    fn from(err: LicenseError) -> Self {
        err.to_string()
    }
}
