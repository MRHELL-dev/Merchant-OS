use serde::{Deserialize, Serialize};
use std::fmt;


#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuthSessionError {
    InvalidMobileNumber(String),
    RateLimitExceeded { retry_after_seconds: i64 },
    NoPendingChallenge,
    InvalidOtp { remaining_attempts: u32 },
    OtpExpired,
    MaxAttemptsExceeded,
    OtpAlreadyVerified,
    MerchantAccountNotFound(String),
    AccountSuspended(String),
    AccountClosed(String),
    DeviceNotFound(String),
    DeviceRevoked(String),
    DeviceAccountMismatch,
    BusinessUserDisabled(String),
    UserInactive(String),
    SessionNotFound(String),
    SessionExpired,
    SessionRevoked,
    EntitlementNotFound(String),
    EntitlementRevoked(String),
    EntitlementExpired(String),
    SubscriptionExpired(String),
    SubscriptionCancelled(String),
    AccountEntitlementInactive(String),
    LicenseExpired(String),
    LicenseInactive(String),
    SmsDeliveryFailed(String),
    DatabaseError(String),
    InternalError(String),
}

impl fmt::Display for AuthSessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AuthSessionError::InvalidMobileNumber(msg) => write!(f, "Invalid mobile number: {}", msg),
            AuthSessionError::RateLimitExceeded { retry_after_seconds } => {
                write!(f, "Rate limit exceeded. Please wait {} seconds before requesting a new OTP.", retry_after_seconds)
            }
            AuthSessionError::NoPendingChallenge => write!(f, "No pending OTP challenge found for this mobile number"),
            AuthSessionError::InvalidOtp { remaining_attempts } => {
                write!(f, "Invalid OTP code. {} attempts remaining.", remaining_attempts)
            }
            AuthSessionError::OtpExpired => write!(f, "OTP has expired. Please request a new one."),
            AuthSessionError::MaxAttemptsExceeded => write!(f, "Maximum verification attempts exceeded. Challenge invalidated."),
            AuthSessionError::OtpAlreadyVerified => write!(f, "OTP challenge has already been verified and cannot be reused."),
            AuthSessionError::MerchantAccountNotFound(id) => write!(f, "Merchant account '{}' not found", id),
            AuthSessionError::AccountSuspended(id) => write!(f, "Merchant account '{}' is SUSPENDED. Authentication rejected.", id),
            AuthSessionError::AccountClosed(id) => write!(f, "Merchant account '{}' is CLOSED. Authentication rejected.", id),
            AuthSessionError::DeviceNotFound(id) => write!(f, "Device '{}' not found", id),
            AuthSessionError::DeviceRevoked(id) => write!(f, "Device '{}' is REVOKED. Authentication and session rejected.", id),
            AuthSessionError::DeviceAccountMismatch => write!(f, "Device does not belong to the target Merchant Account"),
            AuthSessionError::BusinessUserDisabled(id) => write!(f, "Business user '{}' is DISABLED. Session rejected.", id),
            AuthSessionError::UserInactive(id) => write!(f, "Underlying user account '{}' is inactive. Session rejected.", id),
            AuthSessionError::SessionNotFound(_) => write!(f, "Authenticated session not found"),
            AuthSessionError::SessionExpired => write!(f, "Session has expired"),
            AuthSessionError::SessionRevoked => write!(f, "Session has been revoked"),
            AuthSessionError::EntitlementNotFound(id) => write!(f, "Device '{}' has no active access entitlement", id),
            AuthSessionError::EntitlementRevoked(id) => write!(f, "Access entitlement for device '{}' has been revoked", id),
            AuthSessionError::EntitlementExpired(id) => write!(f, "Access entitlement for device '{}' has expired", id),
            AuthSessionError::SubscriptionExpired(id) => write!(f, "Subscription for Merchant Account '{}' has expired", id),
            AuthSessionError::SubscriptionCancelled(id) => write!(f, "Subscription for Merchant Account '{}' has been cancelled", id),
            AuthSessionError::AccountEntitlementInactive(id) => write!(f, "Account entitlement for Merchant Account '{}' is inactive", id),
            AuthSessionError::LicenseExpired(id) => write!(f, "License grant for Merchant Account '{}' has expired", id),
            AuthSessionError::LicenseInactive(id) => write!(f, "License grant for Merchant Account '{}' is inactive or revoked", id),
            AuthSessionError::SmsDeliveryFailed(msg) => write!(f, "SMS delivery failed: {}", msg),
            AuthSessionError::DatabaseError(msg) => write!(f, "Database error: {}", msg),
            AuthSessionError::InternalError(msg) => write!(f, "Internal error: {}", msg),
        }
    }
}

impl std::error::Error for AuthSessionError {}

impl From<rusqlite::Error> for AuthSessionError {
    fn from(err: rusqlite::Error) -> Self {
        AuthSessionError::DatabaseError(err.to_string())
    }
}

impl From<crate::identity::IdentityError> for AuthSessionError {
    fn from(err: crate::identity::IdentityError) -> Self {
        match err {
            crate::identity::IdentityError::InvalidMobileNumber(msg) => AuthSessionError::InvalidMobileNumber(msg),
            crate::identity::IdentityError::MerchantAccountNotFound(id) => AuthSessionError::MerchantAccountNotFound(id),
            crate::identity::IdentityError::DeviceNotFound(id) => AuthSessionError::DeviceNotFound(id),
            crate::identity::IdentityError::DatabaseError(msg) => AuthSessionError::DatabaseError(msg),
            other => AuthSessionError::InternalError(other.to_string()),
        }
    }
}

impl From<AuthSessionError> for crate::engine::EngineError {
    fn from(err: AuthSessionError) -> Self {
        crate::engine::EngineError::DatabaseError(err.to_string())
    }
}
