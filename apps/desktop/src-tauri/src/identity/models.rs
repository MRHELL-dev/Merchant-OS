use serde::{Deserialize, Serialize};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::error::IdentityError;

static ACCOUNT_COUNTER: AtomicU64 = AtomicU64::new(1);
static BUSINESS_COUNTER: AtomicU64 = AtomicU64::new(1);
static BUSINESS_USER_COUNTER: AtomicU64 = AtomicU64::new(1);
static DEVICE_COUNTER: AtomicU64 = AtomicU64::new(1);

pub fn now_timestamp() -> String {
    let now = SystemTime::now();
    let duration = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = duration.as_secs();
    let millis = duration.subsec_millis();

    // Calculate approximate UTC date/time components for standard ISO-8601 formatting
    let days = secs / 86400;
    let rem_secs = secs % 86400;
    let hours = rem_secs / 3600;
    let minutes = (rem_secs % 3600) / 60;
    let seconds = rem_secs % 60;

    // Convert days since Jan 1 1970 to year-month-day
    let mut year = 1970i64;
    let mut d = days as i64;
    loop {
        let leap = if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) { 366 } else { 365 };
        if d >= leap {
            d -= leap;
            year += 1;
        } else {
            break;
        }
    }
    let leap_year = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let month_days = [
        31, if leap_year { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31,
    ];
    let mut month = 1;
    for &md in &month_days {
        if d >= md {
            d -= md;
            month += 1;
        } else {
            break;
        }
    }
    let day = d + 1;

    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        year, month, day, hours, minutes, seconds, millis
    )
}

pub fn generate_account_id() -> String {
    let count = ACCOUNT_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("acct_{}_{}", nanos, count)
}

pub fn generate_business_id() -> String {
    let count = BUSINESS_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("biz_{}_{}", nanos, count)
}

pub fn generate_business_user_id() -> String {
    let count = BUSINESS_USER_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("bu_{}_{}", nanos, count)
}

pub fn generate_device_id() -> String {
    let count = DEVICE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("dev_{}_{}", nanos, count)
}

/// Normalizes and validates a raw mobile number into standard E.164 format (+<country><digits>).
///
/// Rules:
/// - Strips whitespace, hyphens, parentheses, and dots.
/// - Rejects non-digit characters (other than optional leading '+').
/// - Rejects numbers that are too short (< 10 digits) or too long (> 15 digits).
/// - If input has 10 digits (e.g. '9876543210'), prepends '+91' (default national code).
/// - If input has 11 digits starting with '0', strips '0' and prepends '+91'.
/// - If input has 10-15 digits without '+', prepends '+'.
/// - Validates final E.164 length (10 to 15 digits total after '+').
pub fn normalize_mobile_number(raw: &str) -> Result<String, IdentityError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(IdentityError::InvalidMobileNumber("Mobile number cannot be empty".to_string()));
    }

    let has_plus = trimmed.starts_with('+');
    let clean_str: String = trimmed
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '(' && *c != ')' && *c != '.')
        .collect();

    if clean_str.is_empty() {
        return Err(IdentityError::InvalidMobileNumber("Mobile number has no digits".to_string()));
    }

    let digits_part = if clean_str.starts_with('+') {
        &clean_str[1..]
    } else {
        &clean_str
    };

    if !digits_part.chars().all(|c| c.is_ascii_digit()) {
        return Err(IdentityError::InvalidMobileNumber(
            format!("Mobile number '{}' contains invalid characters", raw)
        ));
    }

    let normalized = if has_plus {
        let len = digits_part.len();
        if !(10..=15).contains(&len) {
            return Err(IdentityError::InvalidMobileNumber(
                format!("E.164 mobile number must have between 10 and 15 digits, found {}", len)
            ));
        }
        format!("+{}", digits_part)
    } else {
        match digits_part.len() {
            10 => {
                // Standard 10-digit national number
                format!("+91{}", digits_part)
            }
            11 if digits_part.starts_with('0') => {
                // 11 digits with trunk prefix 0
                format!("+91{}", &digits_part[1..])
            }
            11..=15 => {
                format!("+{}", digits_part)
            }
            other => {
                return Err(IdentityError::InvalidMobileNumber(
                    format!("Invalid mobile number length: {} digits (expected 10 to 15)", other)
                ));
            }
        }
    };

    Ok(normalized)
}

// ================================================================================================
// LIFECYCLE ENUMS
// ================================================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccountStatus {
    Active,
    Suspended,
    Closed,
}

impl AccountStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            AccountStatus::Active => "ACTIVE",
            AccountStatus::Suspended => "SUSPENDED",
            AccountStatus::Closed => "CLOSED",
        }
    }

    pub fn from_str(s: &str) -> Result<Self, IdentityError> {
        match s.trim().to_uppercase().as_str() {
            "ACTIVE" => Ok(AccountStatus::Active),
            "SUSPENDED" => Ok(AccountStatus::Suspended),
            "CLOSED" => Ok(AccountStatus::Closed),
            _ => Err(IdentityError::InvalidAccountStatus(s.to_string())),
        }
    }
}

impl fmt::Display for AccountStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BusinessStatus {
    Active,
    Archived,
}

impl BusinessStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            BusinessStatus::Active => "ACTIVE",
            BusinessStatus::Archived => "ARCHIVED",
        }
    }

    pub fn from_str(s: &str) -> Result<Self, IdentityError> {
        match s.trim().to_uppercase().as_str() {
            "ACTIVE" => Ok(BusinessStatus::Active),
            "ARCHIVED" => Ok(BusinessStatus::Archived),
            _ => Err(IdentityError::InvalidBusinessStatus(s.to_string())),
        }
    }
}

impl fmt::Display for BusinessStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BusinessUserRole {
    Owner,
    Employee,
}

impl BusinessUserRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            BusinessUserRole::Owner => "OWNER",
            BusinessUserRole::Employee => "EMPLOYEE",
        }
    }

    pub fn from_str(s: &str) -> Result<Self, IdentityError> {
        match s.trim().to_uppercase().as_str() {
            "OWNER" => Ok(BusinessUserRole::Owner),
            "EMPLOYEE" => Ok(BusinessUserRole::Employee),
            _ => Err(IdentityError::InvalidBusinessUserRole(s.to_string())),
        }
    }
}

impl fmt::Display for BusinessUserRole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BusinessUserStatus {
    Active,
    Disabled,
}

impl BusinessUserStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            BusinessUserStatus::Active => "ACTIVE",
            BusinessUserStatus::Disabled => "DISABLED",
        }
    }

    pub fn from_str(s: &str) -> Result<Self, IdentityError> {
        match s.trim().to_uppercase().as_str() {
            "ACTIVE" => Ok(BusinessUserStatus::Active),
            "DISABLED" => Ok(BusinessUserStatus::Disabled),
            _ => Err(IdentityError::InvalidBusinessUserStatus(s.to_string())),
        }
    }
}

impl fmt::Display for BusinessUserStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceType {
    Desktop,
    Mobile,
    Tablet,
}

impl DeviceType {
    pub fn as_str(&self) -> &'static str {
        match self {
            DeviceType::Desktop => "DESKTOP",
            DeviceType::Mobile => "MOBILE",
            DeviceType::Tablet => "TABLET",
        }
    }

    pub fn from_str(s: &str) -> Result<Self, IdentityError> {
        match s.trim().to_uppercase().as_str() {
            "DESKTOP" => Ok(DeviceType::Desktop),
            "MOBILE" => Ok(DeviceType::Mobile),
            "TABLET" => Ok(DeviceType::Tablet),
            _ => Err(IdentityError::InvalidDeviceType(s.to_string())),
        }
    }
}

impl fmt::Display for DeviceType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceStatus {
    Active,
    Revoked,
}

impl DeviceStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            DeviceStatus::Active => "ACTIVE",
            DeviceStatus::Revoked => "REVOKED",
        }
    }

    pub fn from_str(s: &str) -> Result<Self, IdentityError> {
        match s.trim().to_uppercase().as_str() {
            "ACTIVE" => Ok(DeviceStatus::Active),
            "REVOKED" => Ok(DeviceStatus::Revoked),
            _ => Err(IdentityError::InvalidDeviceStatus(s.to_string())),
        }
    }
}

impl fmt::Display for DeviceStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

// ================================================================================================
// DOMAIN ENTITIES
// ================================================================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MerchantAccount {
    pub id: String,
    pub mobile_number: String,
    pub mobile_verified: bool,
    pub status: AccountStatus,
    pub created_at: String,
    pub updated_at: String,
}

impl MerchantAccount {
    pub fn new(
        id: String,
        mobile_number: String,
        status: AccountStatus,
    ) -> Result<Self, IdentityError> {
        let normalized = normalize_mobile_number(&mobile_number)?;
        let trimmed_id = id.trim();
        if trimmed_id.is_empty() {
            return Err(IdentityError::ValidationError("account_id cannot be empty".to_string()));
        }
        let now = now_timestamp();
        Ok(Self {
            id: trimmed_id.to_string(),
            mobile_number: normalized,
            mobile_verified: false,
            status,
            created_at: now.clone(),
            updated_at: now,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Business {
    pub id: String,
    pub merchant_account_id: String,
    pub name: String,
    pub phone: String,
    pub address: String,
    pub status: BusinessStatus,
    pub created_at: String,
    pub updated_at: String,
}

impl Business {
    pub fn new(
        id: String,
        merchant_account_id: String,
        name: String,
        phone: String,
        address: String,
        status: BusinessStatus,
    ) -> Result<Self, IdentityError> {
        let trimmed_id = id.trim();
        if trimmed_id.is_empty() {
            return Err(IdentityError::ValidationError("business_id cannot be empty".to_string()));
        }
        let trimmed_acc = merchant_account_id.trim();
        if trimmed_acc.is_empty() {
            return Err(IdentityError::ValidationError("merchant_account_id cannot be empty".to_string()));
        }
        let trimmed_name = name.trim();
        if trimmed_name.is_empty() {
            return Err(IdentityError::ValidationError("business name cannot be empty".to_string()));
        }
        let trimmed_phone = phone.trim();
        if trimmed_phone.is_empty() {
            return Err(IdentityError::ValidationError("phone cannot be empty".to_string()));
        }
        let trimmed_addr = address.trim();
        if trimmed_addr.is_empty() {
            return Err(IdentityError::ValidationError("address cannot be empty".to_string()));
        }
        let now = now_timestamp();
        Ok(Self {
            id: trimmed_id.to_string(),
            merchant_account_id: trimmed_acc.to_string(),
            name: trimmed_name.to_string(),
            phone: trimmed_phone.to_string(),
            address: trimmed_addr.to_string(),
            status,
            created_at: now.clone(),
            updated_at: now,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BusinessUser {
    pub id: String,
    pub user_id: String,
    pub business_id: String,
    pub role: BusinessUserRole,
    pub status: BusinessUserStatus,
    pub created_at: String,
    pub updated_at: String,
}

impl BusinessUser {
    pub fn new(
        id: String,
        user_id: String,
        business_id: String,
        role: BusinessUserRole,
        status: BusinessUserStatus,
    ) -> Result<Self, IdentityError> {
        let trimmed_id = id.trim();
        if trimmed_id.is_empty() {
            return Err(IdentityError::ValidationError("id cannot be empty".to_string()));
        }
        let trimmed_user = user_id.trim();
        if trimmed_user.is_empty() {
            return Err(IdentityError::ValidationError("user_id cannot be empty".to_string()));
        }
        let trimmed_biz = business_id.trim();
        if trimmed_biz.is_empty() {
            return Err(IdentityError::ValidationError("business_id cannot be empty".to_string()));
        }
        let now = now_timestamp();
        Ok(Self {
            id: trimmed_id.to_string(),
            user_id: trimmed_user.to_string(),
            business_id: trimmed_biz.to_string(),
            role,
            status,
            created_at: now.clone(),
            updated_at: now,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub merchant_account_id: String,
    pub device_type: DeviceType,
    pub device_name: String,
    pub status: DeviceStatus,
    pub registered_at: String,
    pub last_seen_at: String,
}

impl Device {
    pub fn new(
        id: String,
        merchant_account_id: String,
        device_type: DeviceType,
        device_name: String,
        status: DeviceStatus,
    ) -> Result<Self, IdentityError> {
        let trimmed_id = id.trim();
        if trimmed_id.is_empty() {
            return Err(IdentityError::ValidationError("device_id cannot be empty".to_string()));
        }
        let trimmed_acc = merchant_account_id.trim();
        if trimmed_acc.is_empty() {
            return Err(IdentityError::ValidationError("merchant_account_id cannot be empty".to_string()));
        }
        let trimmed_name = device_name.trim();
        if trimmed_name.is_empty() {
            return Err(IdentityError::ValidationError("device_name cannot be empty".to_string()));
        }
        let now = now_timestamp();
        Ok(Self {
            id: trimmed_id.to_string(),
            merchant_account_id: trimmed_acc.to_string(),
            device_type,
            device_name: trimmed_name.to_string(),
            status,
            registered_at: now.clone(),
            last_seen_at: now,
        })
    }
}
