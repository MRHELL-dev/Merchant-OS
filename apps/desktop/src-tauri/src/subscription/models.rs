use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

// ================================================================================================
// TIMESTAMP HELPERS (ISO-8601 UTC)
// ================================================================================================

pub fn now_timestamp() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let total_secs = now.as_secs();
    let millis = now.subsec_millis();

    let days = total_secs / 86400;
    let rem_secs = total_secs % 86400;

    let hours = rem_secs / 3600;
    let minutes = (rem_secs % 3600) / 60;
    let seconds = rem_secs % 60;

    // Approximate date conversion for UTC
    let mut year = 1970i64;
    let mut day_count = days as i64;
    loop {
        let leap = if (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0) { 1 } else { 0 };
        let days_in_year = 365 + leap;
        if day_count < days_in_year {
            break;
        }
        day_count -= days_in_year;
        year += 1;
    }

    let leap = if (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0) { 1 } else { 0 };
    let days_in_months = [31, 28 + leap, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut month = 1usize;
    for &dim in days_in_months.iter() {
        if day_count < dim as i64 {
            break;
        }
        day_count -= dim as i64;
        month += 1;
    }
    let day = day_count + 1;

    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        year, month, day, hours, minutes, seconds, millis
    )
}

pub fn timestamp_plus_days(days: u32) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let total_secs = now.as_secs() + (days as u64 * 86400);
    let millis = now.subsec_millis();

    let total_days = total_secs / 86400;
    let rem_secs = total_secs % 86400;

    let hours = rem_secs / 3600;
    let minutes = (rem_secs % 3600) / 60;
    let seconds = rem_secs % 60;

    let mut year = 1970i64;
    let mut day_count = total_days as i64;
    loop {
        let leap = if (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0) { 1 } else { 0 };
        let days_in_year = 365 + leap;
        if day_count < days_in_year {
            break;
        }
        day_count -= days_in_year;
        year += 1;
    }

    let leap = if (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0) { 1 } else { 0 };
    let days_in_months = [31, 28 + leap, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut month = 1usize;
    for &dim in days_in_months.iter() {
        if day_count < dim as i64 {
            break;
        }
        day_count -= dim as i64;
        month += 1;
    }
    let day = day_count + 1;

    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        year, month, day, hours, minutes, seconds, millis
    )
}

// ================================================================================================
// ENUMS & IDENTIFIERS
// ================================================================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubscriptionPlanCode {
    #[serde(rename = "FREE")]
    Free,
    #[serde(rename = "TRIAL")]
    Trial,
    #[serde(rename = "BASIC")]
    Basic,
    #[serde(rename = "PRO")]
    Pro,
    #[serde(rename = "BUSINESS")]
    Business,
    #[serde(rename = "LEGACY_ACCESS")]
    LegacyAccess,
    #[serde(untagged)]
    Custom(String),
}

impl SubscriptionPlanCode {
    pub fn as_str(&self) -> &str {
        match self {
            SubscriptionPlanCode::Free => "FREE",
            SubscriptionPlanCode::Trial => "TRIAL",
            SubscriptionPlanCode::Basic => "BASIC",
            SubscriptionPlanCode::Pro => "PRO",
            SubscriptionPlanCode::Business => "BUSINESS",
            SubscriptionPlanCode::LegacyAccess => "LEGACY_ACCESS",
            SubscriptionPlanCode::Custom(s) => s.as_str(),
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.to_uppercase().as_str() {
            "FREE" => SubscriptionPlanCode::Free,
            "TRIAL" => SubscriptionPlanCode::Trial,
            "BASIC" => SubscriptionPlanCode::Basic,
            "PRO" => SubscriptionPlanCode::Pro,
            "BUSINESS" => SubscriptionPlanCode::Business,
            "LEGACY_ACCESS" => SubscriptionPlanCode::LegacyAccess,
            other => SubscriptionPlanCode::Custom(other.to_string()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubscriptionStatus {
    #[serde(rename = "TRIAL")]
    Trial,
    #[serde(rename = "ACTIVE")]
    Active,
    #[serde(rename = "EXPIRED")]
    Expired,
    #[serde(rename = "CANCELLED")]
    Cancelled,
}

impl SubscriptionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            SubscriptionStatus::Trial => "TRIAL",
            SubscriptionStatus::Active => "ACTIVE",
            SubscriptionStatus::Expired => "EXPIRED",
            SubscriptionStatus::Cancelled => "CANCELLED",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_uppercase().as_str() {
            "TRIAL" => Some(SubscriptionStatus::Trial),
            "ACTIVE" => Some(SubscriptionStatus::Active),
            "EXPIRED" => Some(SubscriptionStatus::Expired),
            "CANCELLED" => Some(SubscriptionStatus::Cancelled),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccountEntitlementState {
    #[serde(rename = "ACTIVE")]
    Active,
    #[serde(rename = "EXPIRED")]
    Expired,
    #[serde(rename = "REVOKED")]
    Revoked,
}

impl AccountEntitlementState {
    pub fn as_str(&self) -> &'static str {
        match self {
            AccountEntitlementState::Active => "ACTIVE",
            AccountEntitlementState::Expired => "EXPIRED",
            AccountEntitlementState::Revoked => "REVOKED",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_uppercase().as_str() {
            "ACTIVE" => Some(AccountEntitlementState::Active),
            "EXPIRED" => Some(AccountEntitlementState::Expired),
            "REVOKED" => Some(AccountEntitlementState::Revoked),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccountEntitlementSource {
    #[serde(rename = "SUBSCRIPTION")]
    Subscription,
    #[serde(rename = "LEGACY_ACCESS")]
    LegacyAccess,
    #[serde(rename = "ADMIN_GRANT")]
    AdminGrant,
}

impl AccountEntitlementSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            AccountEntitlementSource::Subscription => "SUBSCRIPTION",
            AccountEntitlementSource::LegacyAccess => "LEGACY_ACCESS",
            AccountEntitlementSource::AdminGrant => "ADMIN_GRANT",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_uppercase().as_str() {
            "SUBSCRIPTION" => Some(AccountEntitlementSource::Subscription),
            "LEGACY_ACCESS" => Some(AccountEntitlementSource::LegacyAccess),
            "ADMIN_GRANT" => Some(AccountEntitlementSource::AdminGrant),
            _ => None,
        }
    }
}

// ================================================================================================
// DOMAIN ENTITIES
// ================================================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubscriptionPlan {
    pub id: String,
    pub code: SubscriptionPlanCode,
    pub name: String,
    pub description: Option<String>,
    pub is_active: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Subscription {
    pub id: String,
    pub merchant_account_id: String,
    pub plan_id: String,
    pub status: SubscriptionStatus,
    pub started_at: String,
    pub expires_at: Option<String>,
    pub cancelled_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MerchantAccountEntitlement {
    pub id: String,
    pub merchant_account_id: String,
    pub subscription_id: Option<String>,
    pub state: AccountEntitlementState,
    pub source: AccountEntitlementSource,
    pub granted_at: String,
    pub expires_at: Option<String>,
    pub revoked_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

// ================================================================================================
// DTOs & VIEW MODELS
// ================================================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionPlanDto {
    pub id: String,
    pub code: String,
    pub name: String,
    pub description: Option<String>,
    #[serde(alias = "is_active")]
    pub is_active: bool,
    #[serde(alias = "created_at")]
    pub created_at: String,
    #[serde(alias = "updated_at")]
    pub updated_at: String,
}

impl From<SubscriptionPlan> for SubscriptionPlanDto {
    fn from(p: SubscriptionPlan) -> Self {
        Self {
            id: p.id,
            code: p.code.as_str().to_string(),
            name: p.name,
            description: p.description,
            is_active: p.is_active,
            created_at: p.created_at,
            updated_at: p.updated_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionDto {
    pub id: String,
    #[serde(alias = "merchant_account_id")]
    pub merchant_account_id: String,
    #[serde(alias = "plan_id")]
    pub plan_id: String,
    #[serde(alias = "plan_code")]
    pub plan_code: Option<String>,
    #[serde(alias = "plan_name")]
    pub plan_name: Option<String>,
    pub status: String,
    #[serde(alias = "started_at")]
    pub started_at: String,
    #[serde(alias = "expires_at")]
    pub expires_at: Option<String>,
    #[serde(alias = "cancelled_at")]
    pub cancelled_at: Option<String>,
    #[serde(alias = "created_at")]
    pub created_at: String,
    #[serde(alias = "updated_at")]
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MerchantAccountEntitlementDto {
    pub id: String,
    #[serde(alias = "merchant_account_id")]
    pub merchant_account_id: String,
    #[serde(alias = "subscription_id")]
    pub subscription_id: Option<String>,
    pub state: String,
    pub source: String,
    #[serde(alias = "granted_at")]
    pub granted_at: String,
    #[serde(alias = "expires_at")]
    pub expires_at: Option<String>,
    #[serde(alias = "revoked_at")]
    pub revoked_at: Option<String>,
    #[serde(alias = "created_at")]
    pub created_at: String,
    #[serde(alias = "updated_at")]
    pub updated_at: String,
}

impl From<MerchantAccountEntitlement> for MerchantAccountEntitlementDto {
    fn from(e: MerchantAccountEntitlement) -> Self {
        Self {
            id: e.id,
            merchant_account_id: e.merchant_account_id,
            subscription_id: e.subscription_id,
            state: e.state.as_str().to_string(),
            source: e.source.as_str().to_string(),
            granted_at: e.granted_at,
            expires_at: e.expires_at,
            revoked_at: e.revoked_at,
            created_at: e.created_at,
            updated_at: e.updated_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionOverviewDto {
    #[serde(alias = "merchant_account_id")]
    pub merchant_account_id: String,
    pub plan: Option<SubscriptionPlanDto>,
    pub subscription: Option<SubscriptionDto>,
    #[serde(alias = "account_entitlement")]
    pub account_entitlement: Option<MerchantAccountEntitlementDto>,
    #[serde(alias = "effective_subscription_status")]
    pub effective_subscription_status: String,
    #[serde(alias = "effective_entitlement_state")]
    pub effective_entitlement_state: String,
    #[serde(alias = "can_access")]
    pub can_access: bool,
    #[serde(default, alias = "is_trial_eligible")]
    pub is_trial_eligible: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessEvaluationResult {
    pub allowed: bool,
    pub reason: Option<String>,
    #[serde(alias = "merchant_account_id")]
    pub merchant_account_id: String,
    #[serde(alias = "device_id")]
    pub device_id: Option<String>,
    #[serde(alias = "subscription_status")]
    pub subscription_status: Option<String>,
    #[serde(alias = "account_entitlement_state")]
    pub account_entitlement_state: Option<String>,
    #[serde(alias = "device_status")]
    pub device_status: Option<String>,
    #[serde(alias = "device_entitlement_state")]
    pub device_entitlement_state: Option<String>,
    #[serde(default, alias = "clock_warning")]
    pub clock_warning: Option<String>,
}
