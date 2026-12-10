use argon2::password_hash::rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::identity::models::{DeviceStatus, DeviceType};

// ================================================================================================
// 1. ENUMS & LIFECYCLE STATES
// ================================================================================================

/// Lifecycle states for a Device Pairing Request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PairingRequestStatus {
    Pending,
    Approved,
    Consumed,
    Expired,
    Revoked,
}

impl PairingRequestStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            PairingRequestStatus::Pending => "PENDING",
            PairingRequestStatus::Approved => "APPROVED",
            PairingRequestStatus::Consumed => "CONSUMED",
            PairingRequestStatus::Expired => "EXPIRED",
            PairingRequestStatus::Revoked => "REVOKED",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "PENDING" => Some(PairingRequestStatus::Pending),
            "APPROVED" => Some(PairingRequestStatus::Approved),
            "CONSUMED" => Some(PairingRequestStatus::Consumed),
            "EXPIRED" => Some(PairingRequestStatus::Expired),
            "REVOKED" => Some(PairingRequestStatus::Revoked),
            _ => None,
        }
    }
}

impl fmt::Display for PairingRequestStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// Lifecycle states for Device Access Entitlements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceEntitlementState {
    Active,
    Revoked,
    Expired,
}

impl DeviceEntitlementState {
    pub fn as_str(&self) -> &'static str {
        match self {
            DeviceEntitlementState::Active => "ACTIVE",
            DeviceEntitlementState::Revoked => "REVOKED",
            DeviceEntitlementState::Expired => "EXPIRED",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "ACTIVE" => Some(DeviceEntitlementState::Active),
            "REVOKED" => Some(DeviceEntitlementState::Revoked),
            "EXPIRED" => Some(DeviceEntitlementState::Expired),
            _ => None,
        }
    }
}

impl fmt::Display for DeviceEntitlementState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// Source grant for Device Access Entitlement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceEntitlementSource {
    DeviceAuthorization,
}

impl DeviceEntitlementSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            DeviceEntitlementSource::DeviceAuthorization => "DEVICE_AUTHORIZATION",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "DEVICE_AUTHORIZATION" => Some(DeviceEntitlementSource::DeviceAuthorization),
            _ => None,
        }
    }
}

impl fmt::Display for DeviceEntitlementSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

// ================================================================================================
// 2. DOMAIN ENTITIES & RECORDS
// ================================================================================================

/// Internal domain record for a pairing request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingRequest {
    pub id: String,
    pub merchant_account_id: String,
    pub pairing_pin_hash: String,
    pub pairing_token_hash: String,
    pub salt: String,
    pub target_device_name: String,
    pub target_device_type: DeviceType,
    pub target_device_fingerprint: Option<String>,
    pub status: PairingRequestStatus,
    pub attempts: u32,
    pub max_attempts: u32,
    pub expires_at: String,
    pub approved_by_user_id: Option<String>,
    pub approved_at: Option<String>,
    pub consumed_device_id: Option<String>,
    pub consumed_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// Internal domain record for device access entitlement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceAccessEntitlement {
    pub id: String,
    pub merchant_account_id: String,
    pub device_id: String,
    pub state: DeviceEntitlementState,
    pub source: DeviceEntitlementSource,
    pub issued_at: String,
    pub expires_at: Option<String>,
    pub revoked_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

// ================================================================================================
// 3. DTOs
// ================================================================================================

/// Result returned to requesting device upon initiating pairing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingRequestCreatedDto {
    pub pairing_request_id: String,
    pub merchant_account_id: String,
    pub pairing_pin: String,
    pub pairing_token: String,
    pub qr_payload: String,
    pub expires_at: String,
    pub target_device_name: String,
    pub target_device_type: DeviceType,
}

/// Safe view of a pairing request (strictly omitting raw secrets and hashes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingRequestDto {
    pub id: String,
    pub merchant_account_id: String,
    pub target_device_name: String,
    pub target_device_type: DeviceType,
    pub target_device_fingerprint: Option<String>,
    pub status: PairingRequestStatus,
    pub attempts: u32,
    pub max_attempts: u32,
    pub expires_at: String,
    pub approved_by_user_id: Option<String>,
    pub approved_at: Option<String>,
    pub consumed_device_id: Option<String>,
    pub consumed_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// Safe DTO for an entitlement record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceAccessEntitlementDto {
    pub id: String,
    pub merchant_account_id: String,
    pub device_id: String,
    pub state: DeviceEntitlementState,
    pub source: DeviceEntitlementSource,
    pub issued_at: String,
    pub expires_at: Option<String>,
    pub revoked_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// Device view enriched with entitlement state for administrative list management.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceWithEntitlementDto {
    pub id: String,
    pub merchant_account_id: String,
    pub device_type: DeviceType,
    pub device_name: String,
    pub status: DeviceStatus,
    pub registered_at: String,
    pub last_seen_at: String,
    pub entitlement_state: DeviceEntitlementState,
    pub entitlement_source: DeviceEntitlementSource,
}

// ================================================================================================
// 4. CRYPTO HELPERS & SECURITY PRIMITIVES
// ================================================================================================

/// Generates a cryptographically secure random 6-digit PIN using OsRng.
pub fn generate_pairing_pin() -> String {
    let mut bytes = [0u8; 4];
    OsRng.fill_bytes(&mut bytes);
    let num = u32::from_be_bytes(bytes);
    let val = 100_000 + (num % 900_000);
    format!("{:06}", val)
}

/// Generates a 256-bit cryptographically secure pairing bearer secret.
pub fn generate_pairing_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    format!("pair_tok_{}", hex::encode(bytes))
}

/// Generates a 128-bit random hex salt.
pub fn generate_salt() -> String {
    let mut bytes = [0u8; 16];
    OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

/// Hashes pairing PIN with salt and request ID using SHA-256.
pub fn hash_pairing_pin(salt: &str, req_id: &str, pin: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(req_id.as_bytes());
    hasher.update(b":pin:");
    hasher.update(salt.as_bytes());
    hasher.update(b":");
    hasher.update(pin.as_bytes());
    hex::encode(hasher.finalize())
}

/// Hashes pairing token with salt and request ID using SHA-256.
pub fn hash_pairing_token(salt: &str, req_id: &str, token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(req_id.as_bytes());
    hasher.update(b":tok:");
    hasher.update(salt.as_bytes());
    hasher.update(b":");
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

/// Constant-time comparison between byte slices to prevent timing side-channels.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Verifies candidate pairing PIN against stored hash in constant time.
pub fn verify_pin_hash(salt: &str, req_id: &str, candidate_pin: &str, expected_hash: &str) -> bool {
    let candidate_hash = hash_pairing_pin(salt, req_id, candidate_pin);
    constant_time_eq(candidate_hash.as_bytes(), expected_hash.as_bytes())
}

/// Verifies candidate pairing token against stored hash in constant time.
pub fn verify_token_hash(salt: &str, req_id: &str, candidate_token: &str, expected_hash: &str) -> bool {
    let candidate_hash = hash_pairing_token(salt, req_id, candidate_token);
    constant_time_eq(candidate_hash.as_bytes(), expected_hash.as_bytes())
}

// ================================================================================================
// 5. STABLE ID GENERATORS & TIMESTAMPS
// ================================================================================================

pub fn generate_pairing_request_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut rand_bytes = [0u8; 4];
    OsRng.fill_bytes(&mut rand_bytes);
    format!("pair_req_{}_{}", nanos, hex::encode(rand_bytes))
}

pub fn generate_entitlement_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut rand_bytes = [0u8; 4];
    OsRng.fill_bytes(&mut rand_bytes);
    format!("ent_{}_{}", nanos, hex::encode(rand_bytes))
}

pub fn now_timestamp() -> String {
    let now = SystemTime::now();
    let duration = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = duration.as_secs();
    let millis = duration.subsec_millis();
    format_timestamp(secs, millis)
}

pub fn timestamp_plus_seconds(secs: i64) -> String {
    let now = SystemTime::now();
    let duration = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let target_secs = (duration.as_secs() as i64 + secs).max(0) as u64;
    format_timestamp(target_secs, duration.subsec_millis())
}

fn format_timestamp(secs: u64, millis: u32) -> String {
    let days = secs / 86400;
    let rem_secs = secs % 86400;
    let hours = rem_secs / 3600;
    let rem_secs2 = rem_secs % 3600;
    let minutes = rem_secs2 / 60;
    let seconds = rem_secs2 % 60;

    let mut year = 1970;
    let mut d = days;
    loop {
        let is_leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
        let days_in_year = if is_leap { 366 } else { 365 };
        if d < days_in_year {
            break;
        }
        d -= days_in_year;
        year += 1;
    }

    let is_leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
    let days_in_months: [u64; 12] = [
        31,
        if is_leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];

    let mut month = 1;
    for &dim in &days_in_months {
        if d < dim {
            break;
        }
        d -= dim;
        month += 1;
    }
    let day = d + 1;

    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        year, month, day, hours, minutes, seconds, millis
    )
}
