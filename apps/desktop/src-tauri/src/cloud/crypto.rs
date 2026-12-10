use argon2::password_hash::rand_core::{OsRng, RngCore};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};

/// Generates a cryptographically secure 256-bit cloud bearer token.
/// Always prefixed with "tok_cloud_".
pub fn generate_cloud_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    format!("tok_cloud_{}", hex::encode(bytes))
}

/// Computes the SHA-256 cryptographic hash of a cloud bearer token.
/// Plaintext tokens are NEVER stored in the database.
pub fn hash_cloud_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.trim().as_bytes());
    hex::encode(hasher.finalize())
}

/// Generates a cryptographically secure 256-bit initial device bootstrap token.
/// Always prefixed with "tok_boot_".
pub fn generate_bootstrap_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    format!("tok_boot_{}", hex::encode(bytes))
}

/// Generates a cryptographically secure 128-bit random salt for challenge token hashing.
pub fn generate_salt() -> String {
    let mut bytes = [0u8; 16];
    OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

/// Computes the salted SHA-256 cryptographic hash of a bootstrap challenge token.
/// Plaintext bootstrap tokens are NEVER stored in the database.
pub fn hash_bootstrap_token(token: &str, salt: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(salt.trim().as_bytes());
    hasher.update(b":");
    hasher.update(token.trim().as_bytes());
    hex::encode(hasher.finalize())
}

/// Generates a cryptographically secure random 6-digit numeric PIN using OsRng.
pub fn generate_pairing_pin() -> String {
    let mut bytes = [0u8; 4];
    OsRng.fill_bytes(&mut bytes);
    let num = u32::from_be_bytes(bytes) % 1_000_000;
    format!("{:06}", num)
}

/// Generates a cryptographically secure 256-bit pairing token prefixed with "tok_pair_".
pub fn generate_pairing_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    format!("tok_pair_{}", hex::encode(bytes))
}

/// Computes the salted SHA-256 cryptographic hash of a pairing PIN.
pub fn hash_pairing_pin(salt: &str, challenge_id: &str, pin: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(salt.trim().as_bytes());
    hasher.update(b":pin:");
    hasher.update(challenge_id.trim().as_bytes());
    hasher.update(b":");
    hasher.update(pin.trim().as_bytes());
    hex::encode(hasher.finalize())
}

/// Computes the salted SHA-256 cryptographic hash of a pairing token.
pub fn hash_pairing_token(salt: &str, challenge_id: &str, token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(salt.trim().as_bytes());
    hasher.update(b":tok:");
    hasher.update(challenge_id.trim().as_bytes());
    hasher.update(b":");
    hasher.update(token.trim().as_bytes());
    hex::encode(hasher.finalize())
}

/// Generates a cryptographically secure 256-bit authentication challenge nonce.
/// Exactly 64 lowercase hexadecimal characters.
pub fn generate_auth_challenge_nonce() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

/// Safely masks a token for non-sensitive error or log inspection.
/// Never outputs the full token.
pub fn mask_token(token: &str) -> String {
    let trimmed = token.trim();
    if trimmed.len() <= 14 {
        return "[REDACTED_TOKEN]".to_string();
    }
    format!("{}...{}", &trimmed[..10], &trimmed[trimmed.len() - 4..])
}

/// Compares two strings in constant time to prevent timing attacks.
pub fn constant_time_compare(a: &str, b: &str) -> bool {
    let a_bytes = a.as_bytes();
    let b_bytes = b.as_bytes();
    if a_bytes.len() != b_bytes.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a_bytes.iter().zip(b_bytes.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Unambiguous uppercase alphanumeric character set for recovery codes (32 chars = 5 bits/char).
/// Excludes easily confused characters: 0/O, 1/I/L.
const RECOVERY_CODE_ALPHABET: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";

/// Generates a single cryptographically secure random emergency recovery code in format MOS-RC-XXXX-XXXX-XXXX-XXXX.
/// Provides 80 bits of true cryptographic entropy (16 chars * 5 bits/char) with zero modulo bias (256 % 32 == 0),
/// guaranteeing strong offline brute-force resistance even if the hashed recovery database is leaked.
pub fn generate_recovery_code() -> String {
    let mut bytes = [0u8; 16];
    OsRng.fill_bytes(&mut bytes);
    let mut code = String::with_capacity(26);
    code.push_str("MOS-RC-");
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && i % 4 == 0 {
            code.push('-');
        }
        let idx = (b as usize) % RECOVERY_CODE_ALPHABET.len();
        code.push(RECOVERY_CODE_ALPHABET[idx] as char);
    }
    code
}

/// Generates a batch of unique cryptographically secure emergency recovery codes.
pub fn generate_recovery_codes_batch(count: usize) -> Vec<String> {
    let mut codes = Vec::with_capacity(count);
    while codes.len() < count {
        let code = generate_recovery_code();
        if !codes.contains(&code) {
            codes.push(code);
        }
    }
    codes
}

/// Computes the SHA-256 hash of a normalized recovery code.
/// Plaintext recovery codes are NEVER persisted.
pub fn hash_recovery_code(code: &str) -> String {
    let normalized = code.trim().to_uppercase();
    let mut hasher = Sha256::new();
    hasher.update(normalized.as_bytes());
    hex::encode(hasher.finalize())
}

/// Generates a collision-resistant UUID-like identifier for cloud entities.
pub fn generate_entity_id(prefix: &str) -> String {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let mut random_bytes = [0u8; 8];
    OsRng.fill_bytes(&mut random_bytes);
    format!("{}_{}_{}", prefix, timestamp, hex::encode(random_bytes))
}

/// Returns current UNIX timestamp in seconds.
pub fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Formats a UNIX epoch timestamp in seconds to an RFC3339 UTC ISO string (YYYY-MM-DDTHH:MM:SSZ).
pub fn format_epoch_iso(epoch_secs: u64) -> String {
    let secs_per_day = 86400;
    let days = epoch_secs / secs_per_day;
    let rem_secs = epoch_secs % secs_per_day;

    let hours = rem_secs / 3600;
    let minutes = (rem_secs % 3600) / 60;
    let seconds = rem_secs % 60;

    let mut y = 1970;
    let mut d = days as i64;
    loop {
        let leap = if (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0) {
            366
        } else {
            365
        };
        if d >= leap {
            d -= leap;
            y += 1;
        } else {
            break;
        }
    }

    let leap = (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0);
    let month_days = [
        31,
        if leap { 29 } else { 28 },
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

    let mut m = 1;
    for &md in &month_days {
        if d >= md {
            d -= md;
            m += 1;
        } else {
            break;
        }
    }
    let day = d + 1;

    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        y, m, day, hours, minutes, seconds
    )
}

/// Generates an RFC3339-compatible UTC ISO timestamp string.
pub fn now_iso() -> String {
    format_epoch_iso(now_epoch_secs())
}

/// Computes an expiration timestamp string given validity duration in seconds.
pub fn expires_at_iso(duration_seconds: u64) -> String {
    format_epoch_iso(now_epoch_secs().saturating_add(duration_seconds))
}

/// Computes a past timestamp string given elapsed duration in seconds.
pub fn ago_iso(duration_seconds: u64) -> String {
    format_epoch_iso(now_epoch_secs().saturating_sub(duration_seconds))
}

/// Checks whether an ISO timestamp string has passed compared to current UTC time.
pub fn is_expired(iso_timestamp: &str) -> bool {
    // Lexicographical comparison works because ISO 8601 YYYY-MM-DDTHH:MM:SSZ is monotonic
    let now = now_iso();
    iso_timestamp <= now.as_str()
}

// ================================================================================================
// STAGE 2.3B: ED25519 DEVICE AUTHENTICATION CRYPTOGRAPHIC PRIMITIVES
// ================================================================================================

/// Errors originating from cryptographic verification, payload generation, or key parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CryptoError {
    InvalidIdentifier { field: String, reason: String },
    InvalidChallenge(String),
    InvalidTimestamp(String),
    InvalidPublicKeyEncoding(String),
    InvalidPublicKeyLength { expected: usize, actual: usize },
    InvalidSignatureEncoding(String),
    InvalidSignatureLength { expected: usize, actual: usize },
    SignatureVerificationFailed,
}

impl std::fmt::Display for CryptoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CryptoError::InvalidIdentifier { field, reason } => {
                write!(f, "Invalid {}: {}", field, reason)
            }
            CryptoError::InvalidChallenge(msg) => write!(f, "Invalid challenge: {}", msg),
            CryptoError::InvalidTimestamp(msg) => write!(f, "Invalid timestamp: {}", msg),
            CryptoError::InvalidPublicKeyEncoding(msg) => {
                write!(f, "Invalid public key encoding: {}", msg)
            }
            CryptoError::InvalidPublicKeyLength { expected, actual } => {
                write!(
                    f,
                    "Invalid public key length: expected {} chars, got {}",
                    expected, actual
                )
            }
            CryptoError::InvalidSignatureEncoding(msg) => {
                write!(f, "Invalid signature encoding: {}", msg)
            }
            CryptoError::InvalidSignatureLength { expected, actual } => {
                write!(
                    f,
                    "Invalid signature length: expected {} chars, got {}",
                    expected, actual
                )
            }
            CryptoError::SignatureVerificationFailed => {
                write!(f, "Cryptographic signature verification failed")
            }
        }
    }
}

impl std::error::Error for CryptoError {}

impl From<CryptoError> for crate::cloud::error::CloudError {
    fn from(err: CryptoError) -> Self {
        match err {
            CryptoError::SignatureVerificationFailed => {
                crate::cloud::error::CloudError::Unauthorized(err.to_string())
            }
            _ => crate::cloud::error::CloudError::BadRequest(err.to_string()),
        }
    }
}

/// Determines if a Gregorian year is a leap year.
pub fn is_leap_year(year: u32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

/// Returns the number of days in a given Gregorian month (1..=12).
pub fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// Validates that an identifier (merchant_account_id, device_id) is non-empty,
/// within length constraints, contains no whitespace, and contains no delimiter or control characters.
pub fn validate_identifier<'a>(
    field: &str,
    val: &'a str,
    max_len: usize,
) -> Result<&'a str, CryptoError> {
    if val.is_empty() {
        return Err(CryptoError::InvalidIdentifier {
            field: field.to_string(),
            reason: "Identifier cannot be empty".to_string(),
        });
    }
    if val.chars().any(|c| c.is_whitespace()) {
        return Err(CryptoError::InvalidIdentifier {
            field: field.to_string(),
            reason: "Contains whitespace characters".to_string(),
        });
    }
    if val.len() < 3 {
        return Err(CryptoError::InvalidIdentifier {
            field: field.to_string(),
            reason: format!("Identifier too short ({} chars, minimum 3)", val.len()),
        });
    }
    if val.len() > max_len {
        return Err(CryptoError::InvalidIdentifier {
            field: field.to_string(),
            reason: format!(
                "Identifier exceeds maximum length of {} characters (got {})",
                max_len,
                val.len()
            ),
        });
    }
    for c in val.chars() {
        if c == '|' || c == '=' {
            return Err(CryptoError::InvalidIdentifier {
                field: field.to_string(),
                reason: "Contains forbidden delimiter character ('|' or '=')".to_string(),
            });
        }
        if c.is_ascii_control() {
            return Err(CryptoError::InvalidIdentifier {
                field: field.to_string(),
                reason: "Contains control characters".to_string(),
            });
        }
        if !(c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.') {
            return Err(CryptoError::InvalidIdentifier {
                field: field.to_string(),
                reason: format!("Contains forbidden character '{}'", c),
            });
        }
    }
    Ok(val)
}

/// Validates that an authentication challenge is exactly 64 lowercase hexadecimal characters
/// representing 32 bytes. Rejects whitespace, uppercase hexadecimal, delimiters, non-hex characters,
/// and incorrect lengths without trimming or normalization.
pub fn validate_challenge(val: &str) -> Result<&str, CryptoError> {
    if val.is_empty() {
        return Err(CryptoError::InvalidChallenge(
            "Challenge cannot be empty".to_string(),
        ));
    }
    if val.chars().any(|c| c.is_whitespace()) {
        return Err(CryptoError::InvalidChallenge(
            "Challenge contains whitespace".to_string(),
        ));
    }
    if val.contains('|') || val.contains('=') {
        return Err(CryptoError::InvalidChallenge(
            "Challenge contains forbidden delimiter character ('|' or '=')".to_string(),
        ));
    }
    if val.len() != 64 {
        return Err(CryptoError::InvalidChallenge(format!(
            "Challenge length {} invalid (expected exactly 64 lowercase hex characters)",
            val.len()
        )));
    }
    for (i, &b) in val.as_bytes().iter().enumerate() {
        if b.is_ascii_uppercase() {
            return Err(CryptoError::InvalidChallenge(format!(
                "Challenge contains uppercase hexadecimal character '{}' at position {} (expected lowercase hex)",
                b as char, i
            )));
        }
        if !(b.is_ascii_digit() || (b >= b'a' && b <= b'f')) {
            return Err(CryptoError::InvalidChallenge(format!(
                "Challenge contains non-hex character '{}' at position {}",
                b as char, i
            )));
        }
    }
    Ok(val)
}

/// Validates that a timestamp adheres strictly to the canonical UTC format `YYYY-MM-DDTHH:MM:SSZ`
/// (exactly 20 ASCII characters). Rejects fractional seconds, timezone offsets, whitespace,
/// delimiters, malformed separators, and out-of-range calendar and clock values.
pub fn validate_timestamp(val: &str) -> Result<&str, CryptoError> {
    if val.is_empty() {
        return Err(CryptoError::InvalidTimestamp(
            "Timestamp cannot be empty".to_string(),
        ));
    }
    if val.chars().any(|c| c.is_whitespace()) {
        return Err(CryptoError::InvalidTimestamp(
            "Timestamp contains whitespace".to_string(),
        ));
    }
    if val.contains('|') || val.contains('=') {
        return Err(CryptoError::InvalidTimestamp(
            "Timestamp contains forbidden delimiter character ('|' or '=')".to_string(),
        ));
    }
    if val.contains('.') {
        return Err(CryptoError::InvalidTimestamp(
            "Timestamp contains fractional seconds (expected exact format YYYY-MM-DDTHH:MM:SSZ)"
                .to_string(),
        ));
    }
    if val.contains('+') || (val.len() > 19 && val[19..].contains('-')) {
        return Err(CryptoError::InvalidTimestamp(
            "Timestamp contains timezone offset; only UTC with literal trailing 'Z' is accepted"
                .to_string(),
        ));
    }
    if val.len() != 20 {
        return Err(CryptoError::InvalidTimestamp(format!(
            "Timestamp length {} invalid (expected exact 20-character format YYYY-MM-DDTHH:MM:SSZ)",
            val.len()
        )));
    }

    let bytes = val.as_bytes();

    if bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return Err(CryptoError::InvalidTimestamp(
            "Timestamp does not conform to ISO-8601 format (YYYY-MM-DDTHH:MM:SSZ)".to_string(),
        ));
    }

    if bytes[19] != b'Z' {
        return Err(CryptoError::InvalidTimestamp(
            "Timestamp must end with literal uppercase 'Z' (UTC)".to_string(),
        ));
    }

    if !bytes[0..4].iter().all(|b| b.is_ascii_digit())
        || !bytes[5..7].iter().all(|b| b.is_ascii_digit())
        || !bytes[8..10].iter().all(|b| b.is_ascii_digit())
        || !bytes[11..13].iter().all(|b| b.is_ascii_digit())
        || !bytes[14..16].iter().all(|b| b.is_ascii_digit())
        || !bytes[17..19].iter().all(|b| b.is_ascii_digit())
    {
        return Err(CryptoError::InvalidTimestamp(
            "Timestamp date/time components must be numeric digits".to_string(),
        ));
    }

    let year = val[0..4]
        .parse::<u32>()
        .map_err(|_| CryptoError::InvalidTimestamp("Failed to parse year component".to_string()))?;
    let month = val[5..7].parse::<u32>().map_err(|_| {
        CryptoError::InvalidTimestamp("Failed to parse month component".to_string())
    })?;
    let day = val[8..10]
        .parse::<u32>()
        .map_err(|_| CryptoError::InvalidTimestamp("Failed to parse day component".to_string()))?;
    let hour = val[11..13]
        .parse::<u32>()
        .map_err(|_| CryptoError::InvalidTimestamp("Failed to parse hour component".to_string()))?;
    let minute = val[14..16].parse::<u32>().map_err(|_| {
        CryptoError::InvalidTimestamp("Failed to parse minute component".to_string())
    })?;
    let second = val[17..19].parse::<u32>().map_err(|_| {
        CryptoError::InvalidTimestamp("Failed to parse second component".to_string())
    })?;

    if year == 0 {
        return Err(CryptoError::InvalidTimestamp(
            "Year 0000 is invalid".to_string(),
        ));
    }

    if !(1..=12).contains(&month) {
        return Err(CryptoError::InvalidTimestamp(format!(
            "Month {} out of range (01-12)",
            month
        )));
    }

    let max_days = days_in_month(year, month);
    if day < 1 || day > max_days {
        return Err(CryptoError::InvalidTimestamp(format!(
            "Day {} invalid for month {} in year {} (max {})",
            day, month, year, max_days
        )));
    }

    if hour > 23 {
        return Err(CryptoError::InvalidTimestamp(format!(
            "Hour {} out of range (00-23)",
            hour
        )));
    }

    if minute > 59 {
        return Err(CryptoError::InvalidTimestamp(format!(
            "Minute {} out of range (00-59)",
            minute
        )));
    }

    if second > 59 {
        return Err(CryptoError::InvalidTimestamp(format!(
            "Second {} out of range (00-59)",
            second
        )));
    }

    Ok(val)
}

/// Constructs the canonical, deterministic string representation of a device authentication challenge bound to a specific user.
/// Format: `v=1|type=DEVICE_AUTH|merchant={merchant_account_id}|device={device_id}|user={user_id}|challenge={challenge}|timestamp={timestamp}`
pub fn build_canonical_device_auth_payload(
    merchant_account_id: &str,
    device_id: &str,
    user_id: &str,
    challenge: &str,
    timestamp: &str,
) -> Result<String, CryptoError> {
    let m = validate_identifier("merchant_account_id", merchant_account_id, 64)?;
    let d = validate_identifier("device_id", device_id, 64)?;
    let u = validate_identifier("user_id", user_id, 64)?;
    let c = validate_challenge(challenge)?;
    let t = validate_timestamp(timestamp)?;

    Ok(format!(
        "v=1|type=DEVICE_AUTH|merchant={}|device={}|user={}|challenge={}|timestamp={}",
        m, d, u, c, t
    ))
}

/// Parses an Ed25519 verifying key from a 64-character lowercase or uppercase hex string.
pub fn parse_verifying_key_hex(hex_str: &str) -> Result<VerifyingKey, CryptoError> {
    if hex_str.len() != 64 {
        return Err(CryptoError::InvalidPublicKeyLength {
            expected: 64,
            actual: hex_str.len(),
        });
    }
    let raw = hex::decode(hex_str)
        .map_err(|e| CryptoError::InvalidPublicKeyEncoding(format!("Hex decode failed: {}", e)))?;
    let mut key_bytes = [0u8; 32];
    key_bytes.copy_from_slice(&raw);
    VerifyingKey::from_bytes(&key_bytes)
        .map_err(|e| CryptoError::InvalidPublicKeyEncoding(format!("Invalid Ed25519 point: {}", e)))
}

/// Parses an Ed25519 signature from a 128-character hex string.
pub fn parse_signature_hex(hex_str: &str) -> Result<Signature, CryptoError> {
    if hex_str.len() != 128 {
        return Err(CryptoError::InvalidSignatureLength {
            expected: 128,
            actual: hex_str.len(),
        });
    }
    let raw = hex::decode(hex_str)
        .map_err(|e| CryptoError::InvalidSignatureEncoding(format!("Hex decode failed: {}", e)))?;
    Signature::from_slice(&raw).map_err(|e| {
        CryptoError::InvalidSignatureEncoding(format!("Invalid signature structure: {}", e))
    })
}

/// Verifies an Ed25519 signature over a canonical payload against a hex-encoded public key.
pub fn verify_device_auth_signature(
    public_key_hex: &str,
    canonical_payload: &str,
    signature_hex: &str,
) -> Result<(), CryptoError> {
    let verifying_key = parse_verifying_key_hex(public_key_hex)?;
    let signature = parse_signature_hex(signature_hex)?;

    verifying_key
        .verify(canonical_payload.as_bytes(), &signature)
        .map_err(|_| CryptoError::SignatureVerificationFailed)?;

    Ok(())
}

/// Generates an Ed25519 keypair for local device identity or testing.
pub fn generate_ed25519_keypair() -> (SigningKey, String) {
    let mut seed = [0u8; 32];
    OsRng.fill_bytes(&mut seed);
    let signing_key = SigningKey::from_bytes(&seed);
    let pub_hex = hex::encode(signing_key.verifying_key().to_bytes());
    (signing_key, pub_hex)
}

/// Signs a canonical string payload using an Ed25519 signing key.
pub fn sign_canonical_payload(signing_key: &SigningKey, payload: &str) -> String {
    let sig = signing_key.sign(payload.as_bytes());
    hex::encode(sig.to_bytes())
}

// ================================================================================================
// UNIT TESTS
// ================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    const VALID_CHALLENGE: &str =
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const VALID_TIMESTAMP: &str = "2026-10-12T22:30:15Z";
    const VALID_USER: &str = "cuser_valid_01";

    #[test]
    fn test_canonical_payload_builder_valid() {
        let payload = build_canonical_device_auth_payload(
            "cma_test_merchant_01",
            "cdev_terminal_99",
            VALID_USER,
            VALID_CHALLENGE,
            VALID_TIMESTAMP,
        )
        .expect("Payload construction must succeed for valid inputs");

        assert_eq!(
            payload,
            format!(
                "v=1|type=DEVICE_AUTH|merchant=cma_test_merchant_01|device=cdev_terminal_99|user={}|challenge={}|timestamp={}",
                VALID_USER, VALID_CHALLENGE, VALID_TIMESTAMP
            )
        );
    }

    #[test]
    fn test_canonical_payload_builder_rejects_delimiter_injection() {
        // Delimiter '|' in merchant ID
        let err1 = build_canonical_device_auth_payload(
            "cma|evil",
            "cdev_01",
            VALID_USER,
            VALID_CHALLENGE,
            VALID_TIMESTAMP,
        );
        assert!(matches!(err1, Err(CryptoError::InvalidIdentifier { .. })));

        // Delimiter '=' in device ID
        let err2 = build_canonical_device_auth_payload(
            "cma_valid",
            "cdev=evil",
            VALID_USER,
            VALID_CHALLENGE,
            VALID_TIMESTAMP,
        );
        assert!(matches!(err2, Err(CryptoError::InvalidIdentifier { .. })));

        // Delimiter '|' in user ID
        let err_u = build_canonical_device_auth_payload(
            "cma_valid",
            "cdev_01",
            "user|evil",
            VALID_CHALLENGE,
            VALID_TIMESTAMP,
        );
        assert!(matches!(err_u, Err(CryptoError::InvalidIdentifier { .. })));

        // Delimiter '|' in challenge
        let mut chal_with_pipe = VALID_CHALLENGE.to_string();
        chal_with_pipe.replace_range(10..11, "|");
        let err3 = build_canonical_device_auth_payload(
            "cma_valid",
            "cdev_valid",
            VALID_USER,
            &chal_with_pipe,
            VALID_TIMESTAMP,
        );
        assert!(matches!(err3, Err(CryptoError::InvalidChallenge(_))));

        // Delimiter '=' in challenge
        let mut chal_with_eq = VALID_CHALLENGE.to_string();
        chal_with_eq.replace_range(10..11, "=");
        let err3b = build_canonical_device_auth_payload(
            "cma_valid",
            "cdev_valid",
            VALID_USER,
            &chal_with_eq,
            VALID_TIMESTAMP,
        );
        assert!(matches!(err3b, Err(CryptoError::InvalidChallenge(_))));

        // Delimiter '=' in timestamp
        let err4 = build_canonical_device_auth_payload(
            "cma_valid",
            "cdev_valid",
            VALID_USER,
            VALID_CHALLENGE,
            "2026-10-12=22:30:15Z",
        );
        assert!(matches!(err4, Err(CryptoError::InvalidTimestamp(_))));

        // Delimiter '|' in timestamp
        let err4b = build_canonical_device_auth_payload(
            "cma_valid",
            "cdev_valid",
            VALID_USER,
            VALID_CHALLENGE,
            "2026-10-12|22:30:15Z",
        );
        assert!(matches!(err4b, Err(CryptoError::InvalidTimestamp(_))));
    }

    #[test]
    fn test_canonical_payload_builder_rejects_empty_and_oversized() {
        // Empty merchant ID
        let err_empty_m =
            build_canonical_device_auth_payload("", "cdev_01", VALID_USER, VALID_CHALLENGE, VALID_TIMESTAMP);
        assert!(matches!(
            err_empty_m,
            Err(CryptoError::InvalidIdentifier { .. })
        ));

        // Oversized merchant ID (> 64 chars)
        let long_m = "m".repeat(65);
        let err_long_m = build_canonical_device_auth_payload(
            &long_m,
            "cdev_01",
            VALID_USER,
            VALID_CHALLENGE,
            VALID_TIMESTAMP,
        );
        assert!(matches!(
            err_long_m,
            Err(CryptoError::InvalidIdentifier { .. })
        ));

        // Empty device ID
        let err_empty_d =
            build_canonical_device_auth_payload("cma_valid", "", VALID_USER, VALID_CHALLENGE, VALID_TIMESTAMP);
        assert!(matches!(
            err_empty_d,
            Err(CryptoError::InvalidIdentifier { .. })
        ));

        // Oversized device ID (> 64 chars)
        let long_d = "d".repeat(65);
        let err_long_d = build_canonical_device_auth_payload(
            "cma_valid",
            &long_d,
            VALID_USER,
            VALID_CHALLENGE,
            VALID_TIMESTAMP,
        );
        assert!(matches!(
            err_long_d,
            Err(CryptoError::InvalidIdentifier { .. })
        ));

        // Empty user ID
        let err_empty_u =
            build_canonical_device_auth_payload("cma_valid", "cdev_01", "", VALID_CHALLENGE, VALID_TIMESTAMP);
        assert!(matches!(
            err_empty_u,
            Err(CryptoError::InvalidIdentifier { .. })
        ));

        // Oversized user ID (> 64 chars)
        let long_u = "u".repeat(65);
        let err_long_u = build_canonical_device_auth_payload(
            "cma_valid",
            "cdev_01",
            &long_u,
            VALID_CHALLENGE,
            VALID_TIMESTAMP,
        );
        assert!(matches!(
            err_long_u,
            Err(CryptoError::InvalidIdentifier { .. })
        ));

        // Short challenge (< 64 chars)
        let err_short_c = build_canonical_device_auth_payload(
            "cma_valid",
            "cdev_01",
            VALID_USER,
            "short_nonce",
            VALID_TIMESTAMP,
        );
        assert!(matches!(err_short_c, Err(CryptoError::InvalidChallenge(_))));

        // Oversized challenge (> 64 chars)
        let long_c = "a".repeat(65);
        let err_long_c =
            build_canonical_device_auth_payload("cma_valid", "cdev_01", VALID_USER, &long_c, VALID_TIMESTAMP);
        assert!(matches!(err_long_c, Err(CryptoError::InvalidChallenge(_))));

        // Malformed timestamp (not ISO-8601)
        let err_bad_t = build_canonical_device_auth_payload(
            "cma_valid",
            "cdev_01",
            VALID_USER,
            VALID_CHALLENGE,
            "not-a-timestamp",
        );
        assert!(matches!(err_bad_t, Err(CryptoError::InvalidTimestamp(_))));
    }

    #[test]
    fn test_canonical_payload_builder_rejects_invalid_chars() {
        // Whitespace in device ID
        let err_space = build_canonical_device_auth_payload(
            "cma_valid",
            "cdev terminal 01",
            VALID_USER,
            VALID_CHALLENGE,
            VALID_TIMESTAMP,
        );
        assert!(matches!(
            err_space,
            Err(CryptoError::InvalidIdentifier { .. })
        ));

        // Control characters in challenge
        let mut ctrl_chal = VALID_CHALLENGE.to_string();
        ctrl_chal.replace_range(10..11, "\0");
        let err_ctrl = build_canonical_device_auth_payload(
            "cma_valid",
            "cdev_01",
            VALID_USER,
            &ctrl_chal,
            VALID_TIMESTAMP,
        );
        assert!(matches!(err_ctrl, Err(CryptoError::InvalidChallenge(_))));
    }

    #[test]
    fn test_timestamp_valid_canonical_utc() {
        // Standard canonical timestamp
        assert_eq!(
            validate_timestamp("2026-10-12T22:30:15Z").unwrap(),
            "2026-10-12T22:30:15Z"
        );

        // Epoch start
        assert_eq!(
            validate_timestamp("1970-01-01T00:00:00Z").unwrap(),
            "1970-01-01T00:00:00Z"
        );

        // Valid leap day in leap year (2024)
        assert_eq!(
            validate_timestamp("2024-02-29T12:00:00Z").unwrap(),
            "2024-02-29T12:00:00Z"
        );

        // Valid leap day in century leap year divisible by 400 (2000)
        assert_eq!(
            validate_timestamp("2000-02-29T23:59:59Z").unwrap(),
            "2000-02-29T23:59:59Z"
        );

        // End of 30-day month (April)
        assert_eq!(
            validate_timestamp("2026-04-30T10:20:30Z").unwrap(),
            "2026-04-30T10:20:30Z"
        );

        // End of year (December 31)
        assert_eq!(
            validate_timestamp("2026-12-31T23:59:59Z").unwrap(),
            "2026-12-31T23:59:59Z"
        );
    }

    #[test]
    fn test_timestamp_rejects_impossible_month_and_day_and_leap() {
        // Month 13
        assert!(matches!(
            validate_timestamp("2026-13-01T22:30:15Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // Month 00
        assert!(matches!(
            validate_timestamp("2026-00-10T22:30:15Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // Day 00
        assert!(matches!(
            validate_timestamp("2026-01-00T22:30:15Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // January 32
        assert!(matches!(
            validate_timestamp("2026-01-32T22:30:15Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // April 31 (April has 30 days)
        assert!(matches!(
            validate_timestamp("2026-04-31T22:30:15Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // June 31 (June has 30 days)
        assert!(matches!(
            validate_timestamp("2026-06-31T22:30:15Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // September 31 (September has 30 days)
        assert!(matches!(
            validate_timestamp("2026-09-31T22:30:15Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // November 31 (November has 30 days)
        assert!(matches!(
            validate_timestamp("2026-11-31T22:30:15Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // February 30
        assert!(matches!(
            validate_timestamp("2026-02-30T22:30:15Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // February 29 on non-leap year (2025)
        assert!(matches!(
            validate_timestamp("2025-02-29T22:30:15Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // February 29 on century non-leap year (1900 - divisible by 100, not 400)
        assert!(matches!(
            validate_timestamp("1900-02-29T22:30:15Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // February 29 on century non-leap year (2100 - divisible by 100, not 400)
        assert!(matches!(
            validate_timestamp("2100-02-29T22:30:15Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // Year 0000
        assert!(matches!(
            validate_timestamp("0000-01-01T00:00:00Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));
    }

    #[test]
    fn test_timestamp_rejects_invalid_hour_minute_second() {
        // Hour 24
        assert!(matches!(
            validate_timestamp("2026-10-12T24:00:00Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // Hour 99
        assert!(matches!(
            validate_timestamp("2026-10-12T99:00:00Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // Minute 60
        assert!(matches!(
            validate_timestamp("2026-10-12T23:60:00Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // Minute 99
        assert!(matches!(
            validate_timestamp("2026-10-12T23:99:00Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // Second 60
        assert!(matches!(
            validate_timestamp("2026-10-12T23:59:60Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // Second 99
        assert!(matches!(
            validate_timestamp("2026-10-12T23:59:99Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));
    }

    #[test]
    fn test_timestamp_rejects_fractional_seconds_and_timezone_offsets() {
        // Fractional seconds (.123)
        assert!(matches!(
            validate_timestamp("2026-10-12T22:30:15.123Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // Fractional seconds (.000)
        assert!(matches!(
            validate_timestamp("2026-10-12T22:30:15.000Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // Fractional seconds (.1)
        assert!(matches!(
            validate_timestamp("2026-10-12T22:30:15.1Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // Positive timezone offset (+00:00)
        assert!(matches!(
            validate_timestamp("2026-10-12T22:30:15+00:00"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // Negative timezone offset (-05:00)
        assert!(matches!(
            validate_timestamp("2026-10-12T22:30:15-05:00"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // Positive compact timezone offset (+0530)
        assert!(matches!(
            validate_timestamp("2026-10-12T22:30:15+0530"),
            Err(CryptoError::InvalidTimestamp(_))
        ));
    }

    #[test]
    fn test_timestamp_rejects_missing_z_and_malformed_separators() {
        // Missing trailing Z
        assert!(matches!(
            validate_timestamp("2026-10-12T22:30:15"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // Lowercase z
        assert!(matches!(
            validate_timestamp("2026-10-12T22:30:15z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // Wrong trailing character 'X'
        assert!(matches!(
            validate_timestamp("2026-10-12T22:30:15X"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // Slash in date
        assert!(matches!(
            validate_timestamp("2026/10/12T22:30:15Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // Space separator instead of 'T'
        assert!(matches!(
            validate_timestamp("2026-10-12 22:30:15Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // Lowercase 't' separator
        assert!(matches!(
            validate_timestamp("2026-10-12t22:30:15Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // Dot in time separator
        assert!(matches!(
            validate_timestamp("2026-10-12T22.30.15Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // Dash in time separator
        assert!(matches!(
            validate_timestamp("2026-10-12T22-30-15Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // Unexpected trailing characters
        assert!(matches!(
            validate_timestamp("2026-10-12T22:30:15Zextra"),
            Err(CryptoError::InvalidTimestamp(_))
        ));
    }

    #[test]
    fn test_challenge_valid_64_char_lowercase_hex() {
        assert_eq!(
            validate_challenge(VALID_CHALLENGE).unwrap(),
            VALID_CHALLENGE
        );

        let zeros = "0".repeat(64);
        assert_eq!(validate_challenge(&zeros).unwrap(), zeros.as_str());

        let fs = "f".repeat(64);
        assert_eq!(validate_challenge(&fs).unwrap(), fs.as_str());
    }

    #[test]
    fn test_challenge_rejects_wrong_lengths_uppercase_and_non_hex() {
        // Empty
        assert!(matches!(
            validate_challenge(""),
            Err(CryptoError::InvalidChallenge(_))
        ));

        // 63 characters (1 short)
        let short = "a".repeat(63);
        assert!(matches!(
            validate_challenge(&short),
            Err(CryptoError::InvalidChallenge(_))
        ));

        // 65 characters (1 too long)
        let long = "a".repeat(65);
        assert!(matches!(
            validate_challenge(&long),
            Err(CryptoError::InvalidChallenge(_))
        ));

        // 32 characters (16 bytes hex)
        let half = "a".repeat(32);
        assert!(matches!(
            validate_challenge(&half),
            Err(CryptoError::InvalidChallenge(_))
        ));

        // Uppercase hexadecimal
        let mut upper = VALID_CHALLENGE.to_string();
        upper.replace_range(10..14, "ABCD");
        assert!(matches!(
            validate_challenge(&upper),
            Err(CryptoError::InvalidChallenge(_))
        ));

        // Non-hex character 'g'
        let mut non_hex_g = VALID_CHALLENGE.to_string();
        non_hex_g.replace_range(63..64, "g");
        assert!(matches!(
            validate_challenge(&non_hex_g),
            Err(CryptoError::InvalidChallenge(_))
        ));

        // Non-hex character 'z'
        let mut non_hex_z = VALID_CHALLENGE.to_string();
        non_hex_z.replace_range(0..1, "z");
        assert!(matches!(
            validate_challenge(&non_hex_z),
            Err(CryptoError::InvalidChallenge(_))
        ));

        // Delimiter '|' injection
        let mut with_pipe = VALID_CHALLENGE.to_string();
        with_pipe.replace_range(30..31, "|");
        assert!(matches!(
            validate_challenge(&with_pipe),
            Err(CryptoError::InvalidChallenge(_))
        ));

        // Delimiter '=' injection
        let mut with_eq = VALID_CHALLENGE.to_string();
        with_eq.replace_range(30..31, "=");
        assert!(matches!(
            validate_challenge(&with_eq),
            Err(CryptoError::InvalidChallenge(_))
        ));
    }

    #[test]
    fn test_rejects_leading_and_trailing_whitespace() {
        // Timestamp with leading space
        assert!(matches!(
            validate_timestamp(" 2026-10-12T22:30:15Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // Timestamp with trailing space
        assert!(matches!(
            validate_timestamp("2026-10-12T22:30:15Z "),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // Timestamp with internal space
        assert!(matches!(
            validate_timestamp("2026-10-12 22:30:15Z"),
            Err(CryptoError::InvalidTimestamp(_))
        ));

        // Challenge with leading space
        let chal_leading_space = format!(" {}", VALID_CHALLENGE);
        assert!(matches!(
            validate_challenge(&chal_leading_space),
            Err(CryptoError::InvalidChallenge(_))
        ));

        // Challenge with trailing space
        let chal_trailing_space = format!("{} ", VALID_CHALLENGE);
        assert!(matches!(
            validate_challenge(&chal_trailing_space),
            Err(CryptoError::InvalidChallenge(_))
        ));

        // Identifier with leading space
        assert!(matches!(
            validate_identifier("merchant_account_id", " cma_valid", 64),
            Err(CryptoError::InvalidIdentifier { .. })
        ));

        // Identifier with trailing space
        assert!(matches!(
            validate_identifier("device_id", "cdev_valid ", 64),
            Err(CryptoError::InvalidIdentifier { .. })
        ));

        // Payload builder rejects inputs with whitespace rather than silently trimming
        assert!(matches!(
            build_canonical_device_auth_payload(
                " cma_valid",
                "cdev_valid",
                VALID_USER,
                VALID_CHALLENGE,
                VALID_TIMESTAMP,
            ),
            Err(CryptoError::InvalidIdentifier { .. })
        ));

        assert!(matches!(
            build_canonical_device_auth_payload(
                "cma_valid",
                "cdev_valid ",
                VALID_USER,
                VALID_CHALLENGE,
                VALID_TIMESTAMP,
            ),
            Err(CryptoError::InvalidIdentifier { .. })
        ));

        assert!(matches!(
            build_canonical_device_auth_payload(
                "cma_valid",
                "cdev_valid",
                VALID_USER,
                &chal_leading_space,
                VALID_TIMESTAMP,
            ),
            Err(CryptoError::InvalidChallenge(_))
        ));

        assert!(matches!(
            build_canonical_device_auth_payload(
                "cma_valid",
                "cdev_valid",
                VALID_USER,
                VALID_CHALLENGE,
                "2026-10-12T22:30:15Z ",
            ),
            Err(CryptoError::InvalidTimestamp(_))
        ));
    }

    #[test]
    fn test_ed25519_valid_signature_verification() {
        let (signing_key, pub_hex) = generate_ed25519_keypair();
        let payload = build_canonical_device_auth_payload(
            "cma_merchant_valid",
            "cdev_register_01",
            VALID_USER,
            VALID_CHALLENGE,
            VALID_TIMESTAMP,
        )
        .unwrap();

        let sig_hex = sign_canonical_payload(&signing_key, &payload);

        let res = verify_device_auth_signature(&pub_hex, &payload, &sig_hex);
        assert!(
            res.is_ok(),
            "Valid signature over canonical payload must succeed"
        );
    }

    #[test]
    fn test_ed25519_invalid_signature_rejected() {
        let (signing_key, pub_hex) = generate_ed25519_keypair();
        let payload = build_canonical_device_auth_payload(
            "cma_merchant_valid",
            "cdev_register_01",
            VALID_USER,
            VALID_CHALLENGE,
            VALID_TIMESTAMP,
        )
        .unwrap();

        let mut sig_hex = sign_canonical_payload(&signing_key, &payload);
        // Tamper with the last character of the signature
        let last_char = sig_hex.pop().unwrap();
        let flipped_char = if last_char == '0' { '1' } else { '0' };
        sig_hex.push(flipped_char);

        let res = verify_device_auth_signature(&pub_hex, &payload, &sig_hex);
        assert_eq!(res, Err(CryptoError::SignatureVerificationFailed));
    }

    #[test]
    fn test_ed25519_wrong_public_key_rejected() {
        let (key_a, _pub_a) = generate_ed25519_keypair();
        let (_key_b, pub_b) = generate_ed25519_keypair();

        let payload = build_canonical_device_auth_payload(
            "cma_merchant_valid",
            "cdev_register_01",
            VALID_USER,
            VALID_CHALLENGE,
            VALID_TIMESTAMP,
        )
        .unwrap();

        let sig_a = sign_canonical_payload(&key_a, &payload);

        // Verify key_a's signature against key_b's public key
        let res = verify_device_auth_signature(&pub_b, &payload, &sig_a);
        assert_eq!(res, Err(CryptoError::SignatureVerificationFailed));
    }

    #[test]
    fn test_ed25519_modified_payload_rejected() {
        let (signing_key, pub_hex) = generate_ed25519_keypair();
        let payload = build_canonical_device_auth_payload(
            "cma_merchant_valid",
            "cdev_register_01",
            VALID_USER,
            VALID_CHALLENGE,
            VALID_TIMESTAMP,
        )
        .unwrap();

        let sig_hex = sign_canonical_payload(&signing_key, &payload);

        // Tampered payload (different device)
        let tampered_payload = build_canonical_device_auth_payload(
            "cma_merchant_valid",
            "cdev_register_02",
            VALID_USER,
            VALID_CHALLENGE,
            VALID_TIMESTAMP,
        )
        .unwrap();

        let res = verify_device_auth_signature(&pub_hex, &tampered_payload, &sig_hex);
        assert_eq!(res, Err(CryptoError::SignatureVerificationFailed));

        // Tampered payload (different user)
        let tampered_user_payload = build_canonical_device_auth_payload(
            "cma_merchant_valid",
            "cdev_register_01",
            "cuser_different_02",
            VALID_CHALLENGE,
            VALID_TIMESTAMP,
        )
        .unwrap();

        let res_u = verify_device_auth_signature(&pub_hex, &tampered_user_payload, &sig_hex);
        assert_eq!(res_u, Err(CryptoError::SignatureVerificationFailed));
    }

    #[test]
    fn test_malformed_public_key_encoding_and_length() {
        let payload = format!(
            "v=1|type=DEVICE_AUTH|merchant=cma_1|device=cdev_1|challenge={}|timestamp={}",
            VALID_CHALLENGE, VALID_TIMESTAMP
        );
        let dummy_sig = "a".repeat(128);

        // 63 characters (1 byte short)
        let res_short = verify_device_auth_signature(&"a".repeat(63), &payload, &dummy_sig);
        assert_eq!(
            res_short,
            Err(CryptoError::InvalidPublicKeyLength {
                expected: 64,
                actual: 63
            })
        );

        // 65 characters (1 byte too long)
        let res_long = verify_device_auth_signature(&"a".repeat(65), &payload, &dummy_sig);
        assert_eq!(
            res_long,
            Err(CryptoError::InvalidPublicKeyLength {
                expected: 64,
                actual: 65
            })
        );

        // 64 characters with invalid hex ('z')
        let mut bad_hex = "a".repeat(63);
        bad_hex.push('z');
        let res_hex = verify_device_auth_signature(&bad_hex, &payload, &dummy_sig);
        assert!(matches!(
            res_hex,
            Err(CryptoError::InvalidPublicKeyEncoding(_))
        ));
    }

    #[test]
    fn test_malformed_signature_encoding_and_length() {
        let (_key, pub_hex) = generate_ed25519_keypair();
        let payload = format!(
            "v=1|type=DEVICE_AUTH|merchant=cma_1|device=cdev_1|challenge={}|timestamp={}",
            VALID_CHALLENGE, VALID_TIMESTAMP
        );

        // 127 characters (1 byte short)
        let res_short = verify_device_auth_signature(&pub_hex, &payload, &"a".repeat(127));
        assert_eq!(
            res_short,
            Err(CryptoError::InvalidSignatureLength {
                expected: 128,
                actual: 127
            })
        );

        // 129 characters (1 byte too long)
        let res_long = verify_device_auth_signature(&pub_hex, &payload, &"a".repeat(129));
        assert_eq!(
            res_long,
            Err(CryptoError::InvalidSignatureLength {
                expected: 128,
                actual: 129
            })
        );

        // 128 characters with invalid hex ('q')
        let mut bad_hex = "0".repeat(127);
        bad_hex.push('q');
        let res_hex = verify_device_auth_signature(&pub_hex, &payload, &bad_hex);
        assert!(matches!(
            res_hex,
            Err(CryptoError::InvalidSignatureEncoding(_))
        ));
    }

    #[test]
    fn test_entity_id_collision_resistance_for_audit_logs() {
        let mut seen = HashSet::new();
        for _ in 0..1000 {
            let id = generate_entity_id("caud");
            assert!(
                id.starts_with("caud_"),
                "Entity ID must be prefixed with specified prefix"
            );
            let is_unique = seen.insert(id);
            assert!(is_unique, "Collision detected in generate_entity_id!");
        }
        assert_eq!(seen.len(), 1000);
    }

    #[test]
    fn test_bootstrap_token_generation_and_hashing() {
        let tok1 = generate_bootstrap_token();
        let tok2 = generate_bootstrap_token();
        assert!(tok1.starts_with("tok_boot_"));
        assert!(tok2.starts_with("tok_boot_"));
        assert_ne!(tok1, tok2);
        // Prefix "tok_boot_" is 9 chars + 64 hex chars = 73 chars
        assert_eq!(tok1.len(), 9 + 64);

        let salt1 = generate_salt();
        let salt2 = generate_salt();
        assert_eq!(salt1.len(), 32);
        assert_ne!(salt1, salt2);

        let hash1 = hash_bootstrap_token(&tok1, &salt1);
        let hash2 = hash_bootstrap_token(&tok1, &salt1);
        let hash3 = hash_bootstrap_token(&tok1, &salt2);
        assert_eq!(
            hash1, hash2,
            "Deterministic hash for identical token and salt"
        );
        assert_ne!(hash1, hash3, "Different salt must produce different hash");
        assert_eq!(hash1.len(), 64, "SHA-256 output must be 64 hex characters");
    }
}
