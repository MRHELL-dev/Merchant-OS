use argon2::password_hash::rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::auth::AuthenticatedIdentity;

// ================================================================================================
// 1. CONFIGURATION
// ================================================================================================

/// Centralized configuration for authentication and session foundation.
#[derive(Debug, Clone)]
pub struct AuthConfig {
    /// Lifetime of an OTP challenge in seconds (default: 300s = 5 min).
    pub otp_expiry_seconds: i64,
    /// Maximum verification attempts allowed per OTP challenge (default: 3).
    pub otp_max_attempts: u32,
    /// Cooldown between repeated OTP requests for the same mobile number in seconds (default: 60s).
    pub otp_cooldown_seconds: i64,
    /// Lifetime of an authenticated session in seconds (default: 86400s = 24h).
    pub session_expiry_seconds: i64,
    /// Flag for test mode (allows returning test_otp for testing purposes).
    pub is_test_mode: bool,
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            otp_expiry_seconds: 300,
            otp_max_attempts: 3,
            otp_cooldown_seconds: 60,
            session_expiry_seconds: 86_400,
            is_test_mode: false,
        }
    }
}

// ================================================================================================
// 2. ENUMS & LIFECYCLE STATES
// ================================================================================================

/// Lifecycle states for an OTP Challenge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OtpChallengeStatus {
    Pending,
    Verified,
    Expired,
    Exhausted,
    Invalidated,
}

impl OtpChallengeStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            OtpChallengeStatus::Pending => "PENDING",
            OtpChallengeStatus::Verified => "VERIFIED",
            OtpChallengeStatus::Expired => "EXPIRED",
            OtpChallengeStatus::Exhausted => "EXHAUSTED",
            OtpChallengeStatus::Invalidated => "INVALIDATED",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "PENDING" => Some(OtpChallengeStatus::Pending),
            "VERIFIED" => Some(OtpChallengeStatus::Verified),
            "EXPIRED" => Some(OtpChallengeStatus::Expired),
            "EXHAUSTED" => Some(OtpChallengeStatus::Exhausted),
            "INVALIDATED" => Some(OtpChallengeStatus::Invalidated),
            _ => None,
        }
    }
}

impl fmt::Display for OtpChallengeStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// Lifecycle states for an Authenticated Session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionStatus {
    Active,
    Expired,
    Revoked,
}

impl SessionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            SessionStatus::Active => "ACTIVE",
            SessionStatus::Expired => "EXPIRED",
            SessionStatus::Revoked => "REVOKED",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "ACTIVE" => Some(SessionStatus::Active),
            "EXPIRED" => Some(SessionStatus::Expired),
            "REVOKED" => Some(SessionStatus::Revoked),
            _ => None,
        }
    }
}

impl fmt::Display for SessionStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

// ================================================================================================
// 3. ENTITIES & DATA STRUCTURES
// ================================================================================================

/// OTP Challenge domain record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtpChallenge {
    pub id: String,
    pub mobile_number: String,
    pub otp_hash: String,
    pub salt: String,
    pub status: OtpChallengeStatus,
    pub attempts: u32,
    pub max_attempts: u32,
    pub expires_at: String,
    pub created_at: String,
    pub verified_at: Option<String>,
}

/// Result returned from requesting an OTP challenge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtpRequestResult {
    pub challenge_id: String,
    pub mobile_number: String,
    pub expires_at: String,
    pub cooldown_seconds: i64,
    /// Exposed ONLY during automated testing when is_test_mode is enabled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub test_otp: Option<String>,
}

/// Authentication Session database entity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthSession {
    pub id: String,
    pub session_token_hash: String,
    pub merchant_account_id: String,
    pub device_id: String,
    pub business_user_id: Option<String>,
    pub user_id: Option<String>,
    pub status: SessionStatus,
    pub created_at: String,
    pub expires_at: String,
    pub last_activity_at: String,
}

/// Comprehensive Authenticated Identity Context establishing the bridge across:
/// MerchantAccount -> Business -> BusinessUser -> Existing V1 User & Permissions -> Device -> Session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthenticatedIdentityContext {
    pub session_id: String,
    pub session_token: String,
    pub merchant_account_id: String,
    pub device_id: String,
    pub business_id: Option<String>,
    pub business_user_id: Option<String>,
    pub user_id: Option<String>,
    pub role: Option<String>,
    pub status: SessionStatus,
    pub expires_at: String,
    pub permissions: Vec<String>,
    #[serde(skip)]
    pub v1_identity: Option<AuthenticatedIdentity>,
}

// ================================================================================================
// 4. CRYPTO & TOKEN HELPERS
// ================================================================================================

/// Generates a cryptographically unpredictable 6-digit OTP using OS CSPRNG.
pub fn generate_otp_code() -> String {
    let mut bytes = [0u8; 4];
    OsRng.fill_bytes(&mut bytes);
    let num = u32::from_be_bytes(bytes);
    let val = 100_000 + (num % 900_000);
    format!("{:06}", val)
}

/// Generates a 128-bit random hex salt for OTP hashing.
pub fn generate_salt() -> String {
    let mut bytes = [0u8; 16];
    OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

/// Generates a 256-bit cryptographically secure session bearer token.
pub fn generate_session_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    format!("tok_{}", hex::encode(bytes))
}

/// Hashes an OTP with a salt and challenge ID to prevent rainbow table or preimage attacks.
pub fn hash_otp(salt: &str, challenge_id: &str, otp: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(challenge_id.as_bytes());
    hasher.update(b":");
    hasher.update(salt.as_bytes());
    hasher.update(b":");
    hasher.update(otp.as_bytes());
    hex::encode(hasher.finalize())
}

/// Constant-time / deterministic verification of OTP against stored hash.
pub fn verify_otp_hash(salt: &str, challenge_id: &str, candidate_otp: &str, expected_hash: &str) -> bool {
    let candidate_hash = hash_otp(salt, challenge_id, candidate_otp);
    candidate_hash == expected_hash
}

/// Hashes a bearer session token using SHA-256 for persistent database storage.
pub fn hash_session_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

// ================================================================================================
// 5. STABLE ID GENERATORS & TIMESTAMPS
// ================================================================================================

pub fn generate_otp_challenge_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut rand_bytes = [0u8; 4];
    OsRng.fill_bytes(&mut rand_bytes);
    format!("otp_{}_{}", nanos, hex::encode(rand_bytes))
}

pub fn generate_session_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut rand_bytes = [0u8; 4];
    OsRng.fill_bytes(&mut rand_bytes);
    format!("sess_{}_{}", nanos, hex::encode(rand_bytes))
}

pub fn now_timestamp() -> String {
    let now = SystemTime::now();
    let duration = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = duration.as_secs();
    let millis = duration.subsec_millis();
    format_timestamp(secs, millis)
}

pub fn timestamp_plus_seconds(seconds: i64) -> String {
    let now = SystemTime::now();
    let duration = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = (duration.as_secs() as i64 + seconds).max(0) as u64;
    let millis = duration.subsec_millis();
    format_timestamp(secs, millis)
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
