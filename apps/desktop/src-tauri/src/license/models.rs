use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LicenseStatus {
    Active,
    Expired,
    Revoked,
}

impl LicenseStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            LicenseStatus::Active => "ACTIVE",
            LicenseStatus::Expired => "EXPIRED",
            LicenseStatus::Revoked => "REVOKED",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim().to_uppercase().as_str() {
            "ACTIVE" => Some(LicenseStatus::Active),
            "EXPIRED" => Some(LicenseStatus::Expired),
            "REVOKED" => Some(LicenseStatus::Revoked),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DeviceBindingMode {
    AccountLevel,
    DeviceBound,
}

impl DeviceBindingMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            DeviceBindingMode::AccountLevel => "ACCOUNT_LEVEL",
            DeviceBindingMode::DeviceBound => "DEVICE_BOUND",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim().to_uppercase().as_str() {
            "ACCOUNT_LEVEL" => Some(DeviceBindingMode::AccountLevel),
            "DEVICE_BOUND" => Some(DeviceBindingMode::DeviceBound),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LicenseActivationStatus {
    Active,
    Revoked,
}

impl LicenseActivationStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            LicenseActivationStatus::Active => "ACTIVE",
            LicenseActivationStatus::Revoked => "REVOKED",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim().to_uppercase().as_str() {
            "ACTIVE" => Some(LicenseActivationStatus::Active),
            "REVOKED" => Some(LicenseActivationStatus::Revoked),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenseGrant {
    pub id: String,
    pub merchant_account_id: String,
    pub subscription_id: String,
    pub plan_code: String,
    pub issued_at: String,
    pub valid_from: String,
    pub expires_at: Option<String>,
    pub device_limit: i32,
    pub device_binding_mode: DeviceBindingMode,
    pub status: LicenseStatus,
    pub payload: String,
    pub signature: String,
    pub license_version: u32,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenseActivation {
    pub id: String,
    pub license_grant_id: String,
    pub merchant_account_id: String,
    pub device_id: String,
    pub activated_at: String,
    pub last_verified_at: String,
    pub status: LicenseActivationStatus,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenseGrantDto {
    pub id: String,
    pub merchant_account_id: String,
    pub subscription_id: String,
    pub plan_code: String,
    pub issued_at: String,
    pub valid_from: String,
    pub expires_at: Option<String>,
    pub device_limit: i32,
    pub device_binding_mode: DeviceBindingMode,
    pub status: LicenseStatus,
    pub payload: String,
    pub signature: String,
    pub license_version: u32,
    pub created_at: String,
    pub updated_at: String,
}

impl From<LicenseGrant> for LicenseGrantDto {
    fn from(g: LicenseGrant) -> Self {
        Self {
            id: g.id,
            merchant_account_id: g.merchant_account_id,
            subscription_id: g.subscription_id,
            plan_code: g.plan_code,
            issued_at: g.issued_at,
            valid_from: g.valid_from,
            expires_at: g.expires_at,
            device_limit: g.device_limit,
            device_binding_mode: g.device_binding_mode,
            status: g.status,
            payload: g.payload,
            signature: g.signature,
            license_version: g.license_version,
            created_at: g.created_at,
            updated_at: g.updated_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenseActivationDto {
    pub id: String,
    pub license_grant_id: String,
    pub merchant_account_id: String,
    pub device_id: String,
    pub activated_at: String,
    pub last_verified_at: String,
    pub status: LicenseActivationStatus,
    pub created_at: String,
    pub updated_at: String,
}

impl From<LicenseActivation> for LicenseActivationDto {
    fn from(a: LicenseActivation) -> Self {
        Self {
            id: a.id,
            license_grant_id: a.license_grant_id,
            merchant_account_id: a.merchant_account_id,
            device_id: a.device_id,
            activated_at: a.activated_at,
            last_verified_at: a.last_verified_at,
            status: a.status,
            created_at: a.created_at,
            updated_at: a.updated_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenseOverviewDto {
    pub merchant_account_id: String,
    pub has_license: bool,
    pub license: Option<LicenseGrantDto>,
    pub activations_count: i32,
    pub device_limit: i32,
    pub is_expired: bool,
    pub is_valid: bool,
    pub current_device_activated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenseAccessDecision {
    pub allowed: bool,
    pub reason: Option<String>,
    pub merchant_account_id: String,
    pub device_id: Option<String>,
    pub license_status: Option<LicenseStatus>,
    pub seats_used: i32,
    pub seat_limit: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportLicenseTokenPayload {
    pub license_id: String,
    pub merchant_account_id: String,
    pub subscription_id: String,
    pub plan_code: String,
    pub issued_at: String,
    pub valid_from: String,
    pub expires_at: Option<String>,
    pub device_limit: i32,
    #[serde(default = "default_device_binding_mode")]
    pub device_binding_mode: String,
    #[serde(default = "default_license_version")]
    pub license_version: u32,
    pub signature: String,
}

fn default_device_binding_mode() -> String {
    "ACCOUNT_LEVEL".to_string()
}

fn default_license_version() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportLicenseInput {
    pub session_token: Option<String>,
    pub license_token_or_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivateLicenseInput {
    pub session_token: Option<String>,
    pub license_grant_id: Option<String>,
    pub device_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevokeLicenseInput {
    pub session_token: Option<String>,
    pub license_grant_id: String,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyLicenseAccessInput {
    pub session_token: Option<String>,
    pub device_id: Option<String>,
}

pub fn now_iso() -> String {
    let now = std::time::SystemTime::now();
    let duration = now
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let total_secs = duration.as_secs();

    let days = (total_secs / 86400) as i64;
    let rem_secs = (total_secs % 86400) as u32;
    let hours = rem_secs / 3600;
    let mins = (rem_secs % 3600) / 60;
    let secs = rem_secs % 60;

    let (year, month, day) = days_to_ymd(days);
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", year, month, day, hours, mins, secs)
}

fn days_to_ymd(days: i64) -> (i32, u32, u32) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y as i32, m, d)
}
