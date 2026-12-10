use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use argon2::password_hash::rand_core::{OsRng, RngCore};
use hmac::{Hmac, Mac};
use sha1::Sha1;
use std::time::{SystemTime, UNIX_EPOCH};

type HmacSha1 = Hmac<Sha1>;

const BASE32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// Encodes raw bytes to a standard Base32 string (RFC 4648) without padding.
pub fn base32_encode(data: &[u8]) -> String {
    let mut result = String::new();
    let mut buffer: u64 = 0;
    let mut bits_left = 0;

    for &b in data {
        buffer = (buffer << 8) | (b as u64);
        bits_left += 8;
        while bits_left >= 5 {
            bits_left -= 5;
            let index = ((buffer >> bits_left) & 0x1F) as usize;
            result.push(BASE32_ALPHABET[index] as char);
        }
    }

    if bits_left > 0 {
        let index = ((buffer << (5 - bits_left)) & 0x1F) as usize;
        result.push(BASE32_ALPHABET[index] as char);
    }

    result
}

/// Decodes a Base32 string into raw bytes, ignoring whitespace, hyphens, and casing.
pub fn base32_decode(s: &str) -> Result<Vec<u8>, String> {
    let mut result = Vec::new();
    let mut buffer: u64 = 0;
    let mut bits_left = 0;

    for c in s.chars() {
        if c.is_whitespace() || c == '-' || c == '=' {
            continue;
        }
        let val = match c.to_ascii_uppercase() {
            'A'..='Z' => (c.to_ascii_uppercase() as u8 - b'A') as u64,
            '2'..='7' => (c as u8 - b'2' + 26) as u64,
            _ => return Err(format!("Invalid character in base32 string: '{}'", c)),
        };

        buffer = (buffer << 5) | val;
        bits_left += 5;

        if bits_left >= 8 {
            bits_left -= 8;
            result.push(((buffer >> bits_left) & 0xFF) as u8);
        }
    }

    Ok(result)
}

/// Generates a cryptographically secure 160-bit (20 bytes) Base32 secret for TOTP.
pub fn generate_totp_secret() -> String {
    let mut bytes = [0u8; 20];
    OsRng.fill_bytes(&mut bytes);
    base32_encode(&bytes)
}

/// Computes the 6-digit TOTP code for a given secret bytes and 8-byte big-endian timestep (RFC 6238 / RFC 4226).
pub fn compute_totp_code_at_timestep(secret_bytes: &[u8], timestep: u64, digits: u32) -> Result<String, String> {
    let mut mac = <HmacSha1 as Mac>::new_from_slice(secret_bytes)
        .map_err(|e| format!("Invalid HMAC key: {}", e))?;
    mac.update(&timestep.to_be_bytes());
    let result = mac.finalize().into_bytes();

    // Dynamic Truncation (RFC 4226 Section 5.4)
    let offset = (result[19] & 0x0f) as usize;
    let binary = ((result[offset] & 0x7f) as u32) << 24
        | ((result[offset + 1] as u32) << 16)
        | ((result[offset + 2] as u32) << 8)
        | (result[offset + 3] as u32);

    let modulo = 10u32.pow(digits);
    let code = binary % modulo;
    Ok(format!("{:0width$}", code, width = digits as usize))
}

/// Verifies a submitted TOTP code against the Base32 secret, enforcing time window (+/- 1 step)
/// and anti-replay protection (timestep must be strictly greater than last_used_timestep).
/// Returns Ok((true, matched_timestep)) if valid, or Ok((false, 0)) if invalid or replayed.
pub fn verify_totp_code(
    secret_base32: &str,
    submitted_code: &str,
    current_time_secs: u64,
    last_used_timestep: u64,
    window_steps: i64,
) -> Result<(bool, u64), String> {
    let trimmed_code = submitted_code.trim();
    if trimmed_code.len() != 6 || !trimmed_code.chars().all(|c| c.is_ascii_digit()) {
        return Ok((false, 0));
    }

    let secret_bytes = base32_decode(secret_base32)?;
    let current_step = (current_time_secs / 30) as i64;

    for offset in -window_steps..=window_steps {
        let test_step_signed = current_step + offset;
        if test_step_signed < 0 {
            continue;
        }
        let test_step = test_step_signed as u64;

        // Anti-replay protection: cannot accept code from an already consumed timestep
        if test_step <= last_used_timestep {
            continue;
        }

        let expected_code = compute_totp_code_at_timestep(&secret_bytes, test_step, 6)?;
        if crate::cloud::crypto::constant_time_compare(&expected_code, trimmed_code) {
            return Ok((true, test_step));
        }
    }

    Ok((false, 0))
}

/// Encrypts a TOTP secret at rest using AES-256-GCM with a 96-bit OS CSPRNG nonce.
/// Format: `<hex_nonce>:<hex_ciphertext>`
pub fn encrypt_totp_secret_at_rest(secret_base32: &str, master_key: &[u8; 32]) -> Result<String, String> {
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(master_key));
    let mut nonce_bytes = [0u8; 12];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);

    let ciphertext = cipher
        .encrypt(nonce, secret_base32.as_bytes())
        .map_err(|e| format!("AES-256-GCM encryption failed: {}", e))?;

    Ok(format!("{}:{}", hex::encode(nonce_bytes), hex::encode(ciphertext)))
}

/// Decrypts an AES-256-GCM encrypted TOTP secret.
pub fn decrypt_totp_secret_at_rest(encrypted_bundle: &str, master_key: &[u8; 32]) -> Result<String, String> {
    let parts: Vec<&str> = encrypted_bundle.split(':').collect();
    if parts.len() != 2 {
        return Err("Malformed encrypted TOTP bundle: missing delimiter".to_string());
    }

    let nonce_bytes = hex::decode(parts[0]).map_err(|e| format!("Invalid hex nonce: {}", e))?;
    let ciphertext = hex::decode(parts[1]).map_err(|e| format!("Invalid hex ciphertext: {}", e))?;

    if nonce_bytes.len() != 12 {
        return Err("Invalid nonce length: expected 12 bytes".to_string());
    }

    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(master_key));
    let nonce = Nonce::from_slice(&nonce_bytes);

    let plaintext = cipher
        .decrypt(nonce, ciphertext.as_ref())
        .map_err(|e| format!("AES-256-GCM decryption failed: {}", e))?;

    String::from_utf8(plaintext).map_err(|e| format!("Decrypted secret is not valid UTF-8: {}", e))
}

/// Validates the format and cryptographic suitability of a 32-byte TOTP master encryption key.
/// Key must be properly encoded as either:
/// - 64-character Hexadecimal string (representing exactly 32 bytes)
/// - Standard or URL-safe Base64 string representing exactly 32 bytes
///
/// Plaintext strings based only on character count, empty keys, or trivial repeating keys are rejected.
/// Never outputs key bytes in errors.
pub fn validate_totp_encryption_key_format(raw: &str) -> Result<[u8; 32], String> {
    use base64::Engine;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("TOTP master encryption key cannot be empty".to_string());
    }

    let bytes = if trimmed.len() == 64 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        hex::decode(trimmed).map_err(|_| "Failed to decode hexadecimal key".to_string())?
    } else if let Ok(b) = base64::engine::general_purpose::STANDARD.decode(trimmed) {
        b
    } else if let Ok(b) = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(trimmed) {
        b
    } else {
        return Err(
            "MOS_TOTP_ENCRYPTION_KEY must be a valid 32-byte key encoded as 64-character Hex or Base64"
                .to_string(),
        );
    };

    if bytes.len() != 32 {
        return Err(format!(
            "Decoded TOTP master key has invalid length: expected 32 bytes, got {}",
            bytes.len()
        ));
    }

    // Check for trivial / weak keys (e.g., all identical bytes)
    let first = bytes[0];
    if bytes.iter().all(|&b| b == first) {
        return Err("Cryptographically unsuitable TOTP master key: trivial repeating bytes detected".to_string());
    }

    let mut key = [0u8; 32];
    key.copy_from_slice(&bytes);
    Ok(key)
}

/// Resolves the 256-bit encryption key used to encrypt TOTP secrets at rest.
/// - In production: strictly requires `MOS_TOTP_ENCRYPTION_KEY` environment variable.
///   Missing or invalid key causes immediate error; static fallback is removed.
/// - In development / test environments: if `MOS_TOTP_ENCRYPTION_KEY` is unset, uses an explicit
///   deterministic development-only key. Never prints secrets in errors.
pub fn resolve_totp_encryption_key() -> Result<[u8; 32], String> {
    let is_prod = std::env::var("MERCHANT_OS_ENV")
        .or_else(|_| std::env::var("APP_ENV"))
        .or_else(|_| std::env::var("NODE_ENV"))
        .map(|v| {
            let s = v.trim().to_lowercase();
            s == "production" || s == "prod"
        })
        .unwrap_or(false);

    if let Ok(val) = std::env::var("MOS_TOTP_ENCRYPTION_KEY") {
        return validate_totp_encryption_key_format(&val);
    }

    if is_prod {
        return Err(
            "Production requires MOS_TOTP_ENCRYPTION_KEY to be configured with a valid 32-byte key"
                .to_string(),
        );
    }

    // Explicit deterministic development / test key (never used when is_prod is true)
    let dev_hex = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let dev_bytes = hex::decode(dev_hex).map_err(|e| e.to_string())?;
    let mut key = [0u8; 32];
    key.copy_from_slice(&dev_bytes);
    Ok(key)
}

/// Formats the standard `otpauth://` URI for QR code generation in authenticator apps.
pub fn format_otpauth_url(username: &str, secret_base32: &str, issuer: &str) -> String {
    let encoded_issuer = issuer.replace(' ', "%20");
    let encoded_username = username.replace(' ', "%20");
    format!(
        "otpauth://totp/{}:{}?secret={}&issuer={}&algorithm=SHA1&digits=6&period=30",
        encoded_issuer, encoded_username, secret_base32, encoded_issuer
    )
}

/// Returns current Unix epoch timestamp in seconds.
pub fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}