use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubscriptionError {
    SubscriptionNotFound(String),
    SubscriptionAlreadyActive(String),
    SubscriptionExpired(String),
    SubscriptionCancelled(String),
    PlanNotFound(String),
    PlanInactive(String),
    EntitlementNotFound(String),
    EntitlementInactive(String),
    EntitlementExpired(String),
    EntitlementRevoked(String),
    SubscriptionUnauthorized(String),
    MerchantAccountNotFound(String),
    MerchantAccountInactive(String),
    MerchantAccountMismatch,
    DeviceNotFound(String),
    DeviceRevoked(String),
    DeviceNotAuthorized(String),
    DeviceEntitlementNotFound(String),
    DeviceEntitlementRevoked(String),
    DeviceEntitlementExpired(String),
    UnauthorizedRole(String),
    UserInactive(String),
    BusinessUserDisabled(String),
    SessionExpired,
    SessionRevoked,
    DatabaseError(String),
    ValidationError(String),
    InternalError(String),
    TrialIneligible(String),
    SubscriptionRequired(String),
    ClockRollbackDetected(String),
}

impl fmt::Display for SubscriptionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SubscriptionError::ClockRollbackDetected(msg) => write!(f, "CLOCK_ROLLBACK_DETECTED: {}", msg),
            SubscriptionError::SubscriptionNotFound(id) => write!(f, "SUBSCRIPTION_NOT_FOUND: Subscription '{}' not found", id),
            SubscriptionError::SubscriptionAlreadyActive(id) => write!(f, "SUBSCRIPTION_ALREADY_ACTIVE: Merchant Account already has an active subscription '{}'", id),
            SubscriptionError::SubscriptionExpired(id) => write!(f, "SUBSCRIPTION_EXPIRED: Subscription '{}' has expired", id),
            SubscriptionError::SubscriptionCancelled(id) => write!(f, "SUBSCRIPTION_CANCELLED: Subscription '{}' has been cancelled", id),
            SubscriptionError::PlanNotFound(code_or_id) => write!(f, "PLAN_NOT_FOUND: Subscription plan '{}' not found", code_or_id),
            SubscriptionError::PlanInactive(code_or_id) => write!(f, "PLAN_INACTIVE: Subscription plan '{}' is inactive and cannot be newly assigned", code_or_id),
            SubscriptionError::EntitlementNotFound(id) => write!(f, "ENTITLEMENT_NOT_FOUND: No account entitlement found for Merchant Account '{}'", id),
            SubscriptionError::EntitlementInactive(id) => write!(f, "ENTITLEMENT_INACTIVE: Account entitlement for Merchant Account '{}' is inactive", id),
            SubscriptionError::EntitlementExpired(id) => write!(f, "ENTITLEMENT_EXPIRED: Account entitlement for Merchant Account '{}' has expired", id),
            SubscriptionError::EntitlementRevoked(id) => write!(f, "ENTITLEMENT_REVOKED: Account entitlement for Merchant Account '{}' is revoked", id),
            SubscriptionError::SubscriptionUnauthorized(msg) => write!(f, "SUBSCRIPTION_UNAUTHORIZED: {}", msg),
            SubscriptionError::MerchantAccountNotFound(id) => write!(f, "MERCHANT_ACCOUNT_NOT_FOUND: Merchant account '{}' not found", id),
            SubscriptionError::MerchantAccountInactive(id) => write!(f, "MERCHANT_ACCOUNT_INACTIVE: Merchant account '{}' is not active", id),
            SubscriptionError::MerchantAccountMismatch => write!(f, "MERCHANT_ACCOUNT_MISMATCH: Resource does not belong to the target Merchant Account"),
            SubscriptionError::DeviceNotFound(id) => write!(f, "DEVICE_NOT_FOUND: Device '{}' not found", id),
            SubscriptionError::DeviceRevoked(id) => write!(f, "DEVICE_REVOKED: Device '{}' is revoked", id),
            SubscriptionError::DeviceNotAuthorized(id) => write!(f, "DEVICE_NOT_AUTHORIZED: Device '{}' is not authorized for this Merchant Account", id),
            SubscriptionError::DeviceEntitlementNotFound(id) => write!(f, "DEVICE_ENTITLEMENT_NOT_FOUND: Device '{}' has no local access entitlement", id),
            SubscriptionError::DeviceEntitlementRevoked(id) => write!(f, "DEVICE_ENTITLEMENT_REVOKED: Device entitlement for '{}' is revoked", id),
            SubscriptionError::DeviceEntitlementExpired(id) => write!(f, "DEVICE_ENTITLEMENT_EXPIRED: Device entitlement for '{}' has expired", id),
            SubscriptionError::UnauthorizedRole(role) => write!(f, "UNAUTHORIZED_ROLE: Role '{}' is not authorized to manage subscriptions", role),
            SubscriptionError::UserInactive(id) => write!(f, "USER_INACTIVE: User '{}' is inactive", id),
            SubscriptionError::BusinessUserDisabled(id) => write!(f, "BUSINESS_USER_DISABLED: Business user '{}' is disabled", id),
            SubscriptionError::SessionExpired => write!(f, "SESSION_EXPIRED: Authenticated session has expired"),
            SubscriptionError::SessionRevoked => write!(f, "SESSION_REVOKED: Authenticated session has been revoked"),
            SubscriptionError::DatabaseError(msg) => write!(f, "DATABASE_ERROR: {}", msg),
            SubscriptionError::ValidationError(msg) => write!(f, "VALIDATION_ERROR: {}", msg),
            SubscriptionError::InternalError(msg) => write!(f, "INTERNAL_ERROR: {}", msg),
            SubscriptionError::TrialIneligible(msg) => write!(f, "TRIAL_INELIGIBLE: {}", msg),
            SubscriptionError::SubscriptionRequired(msg) => write!(f, "SUBSCRIPTION_REQUIRED: {}", msg),
        }
    }
}

impl std::error::Error for SubscriptionError {}

impl From<rusqlite::Error> for SubscriptionError {
    fn from(err: rusqlite::Error) -> Self {
        SubscriptionError::DatabaseError(err.to_string())
    }
}

impl From<crate::auth_session::error::AuthSessionError> for SubscriptionError {
    fn from(err: crate::auth_session::error::AuthSessionError) -> Self {
        match err {
            crate::auth_session::error::AuthSessionError::SessionNotFound(_) => SubscriptionError::SubscriptionUnauthorized("Invalid or inactive session".to_string()),
            crate::auth_session::error::AuthSessionError::SessionExpired => SubscriptionError::SessionExpired,
            crate::auth_session::error::AuthSessionError::SessionRevoked => SubscriptionError::SessionRevoked,
            crate::auth_session::error::AuthSessionError::AccountSuspended(id) => SubscriptionError::MerchantAccountInactive(id),
            crate::auth_session::error::AuthSessionError::AccountClosed(id) => SubscriptionError::MerchantAccountInactive(id),
            crate::auth_session::error::AuthSessionError::DeviceNotFound(id) => SubscriptionError::DeviceNotFound(id),
            crate::auth_session::error::AuthSessionError::DeviceRevoked(id) => SubscriptionError::DeviceRevoked(id),
            crate::auth_session::error::AuthSessionError::DeviceAccountMismatch => SubscriptionError::MerchantAccountMismatch,
            crate::auth_session::error::AuthSessionError::UserInactive(id) => SubscriptionError::UserInactive(id),
            crate::auth_session::error::AuthSessionError::BusinessUserDisabled(id) => SubscriptionError::BusinessUserDisabled(id),
            crate::auth_session::error::AuthSessionError::DatabaseError(msg) => SubscriptionError::DatabaseError(msg),
            other => SubscriptionError::SubscriptionUnauthorized(other.to_string()),
        }
    }
}

impl From<SubscriptionError> for crate::engine::EngineError {
    fn from(err: SubscriptionError) -> Self {
        crate::engine::EngineError::DatabaseError(err.to_string())
    }
}
