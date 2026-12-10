use argon2::password_hash::rand_core::{OsRng, RngCore};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ed25519_dalek::{Signature as Ed25519Signature, Verifier as EdVerifier, VerifyingKey as EdVerifyingKey};
use p256::ecdsa::signature::Verifier as EcVerifier;
use p256::ecdsa::{Signature as EcSignature, VerifyingKey as EcVerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Deserialized W3C WebAuthn CollectedClientData structure.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectedClientData {
    pub r#type: String,
    pub challenge: String,
    pub origin: String,
    #[serde(default)]
    pub cross_origin: Option<bool>,
}

/// Generates a cryptographically secure 256-bit WebAuthn challenge encoded as URL-safe Base64 without padding.
pub fn generate_webauthn_challenge() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Decodes a URL-safe Base64 string with optional padding.
pub fn base64_url_decode(s: &str) -> Result<Vec<u8>, String> {
    let clean = s.trim().trim_end_matches('=');
    URL_SAFE_NO_PAD
        .decode(clean)
        .map_err(|e| format!("Base64URL decode error: {}", e))
}

/// Parses an explicit WebAuthn origin of the form `scheme://host[:port]` (RFC 6454).
/// Rejects wildcards, paths, query strings, fragments, userinfo, and unsupported schemes.
/// Returns `(scheme_lower, host_lower, optional_port)`.
pub fn parse_webauthn_origin(raw: &str) -> Result<(String, String, Option<u16>), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("WebAuthn origin cannot be empty".to_string());
    }
    if trimmed.contains('*')
        || trimmed
            .chars()
            .any(|c| c.is_whitespace() || c.is_ascii_control())
    {
        return Err(format!(
            "WebAuthn origin '{}' contains forbidden wildcard, whitespace, or control characters",
            trimmed
        ));
    }

    let (scheme_raw, authority) = trimmed.split_once("://").ok_or_else(|| {
        format!(
            "WebAuthn origin '{}' must include an explicit scheme (e.g., https://example.com)",
            trimmed
        )
    })?;

    let scheme = scheme_raw.to_ascii_lowercase();
    if scheme != "https" && scheme != "http" {
        return Err(format!(
            "Unsupported WebAuthn origin scheme '{}' in '{}'; expected https or http",
            scheme, trimmed
        ));
    }

    if authority.is_empty()
        || authority.contains('/')
        || authority.contains('?')
        || authority.contains('#')
        || authority.contains('@')
    {
        return Err(format!(
            "WebAuthn origin '{}' must not contain paths, query strings, fragments, or userinfo",
            trimmed
        ));
    }

    let (host_lower, port) = if let Some(rest) = authority.strip_prefix('[') {
        let close_idx = rest.find(']').ok_or_else(|| {
            format!("Malformed IPv6 literal in WebAuthn origin '{}'", trimmed)
        })?;
        let ipv6_host = rest[..close_idx].to_ascii_lowercase();
        if ipv6_host.is_empty()
            || !ipv6_host
                .chars()
                .all(|c| c.is_ascii_hexdigit() || c == ':')
        {
            return Err(format!(
                "Invalid IPv6 host in WebAuthn origin '{}'",
                trimmed
            ));
        }
        let remainder = &rest[close_idx + 1..];
        let parsed_port = if remainder.is_empty() {
            None
        } else if let Some(port_str) = remainder.strip_prefix(':') {
            let p = port_str.parse::<u16>().map_err(|_| {
                format!("Invalid port in WebAuthn origin '{}'", trimmed)
            })?;
            if p == 0 {
                return Err(format!("Port cannot be 0 in WebAuthn origin '{}'", trimmed));
            }
            Some(p)
        } else {
            return Err(format!("Malformed authority in WebAuthn origin '{}'", trimmed));
        };
        (ipv6_host, parsed_port)
    } else if let Some((h, port_str)) = authority.split_once(':') {
        if port_str.contains(':') || port_str.is_empty() {
            return Err(format!("Malformed host:port in WebAuthn origin '{}'", trimmed));
        }
        let p = port_str
            .parse::<u16>()
            .map_err(|_| format!("Invalid port in WebAuthn origin '{}'", trimmed))?;
        if p == 0 {
            return Err(format!("Port cannot be 0 in WebAuthn origin '{}'", trimmed));
        }
        (h.to_ascii_lowercase(), Some(p))
    } else {
        (authority.to_ascii_lowercase(), None)
    };

    if !is_valid_hostname_or_ip(&host_lower) {
        return Err(format!(
            "Invalid host '{}' in WebAuthn origin '{}'",
            host_lower, trimmed
        ));
    }

    Ok((scheme, host_lower, port))
}

fn is_ipv4_literal(host: &str) -> bool {
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() == 4
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) && p.parse::<u8>().is_ok())
}

fn is_valid_hostname_or_ip(host: &str) -> bool {
    if host.is_empty() || host.len() > 253 {
        return false;
    }
    if host.contains(':') {
        return host.chars().all(|c| c.is_ascii_hexdigit() || c == ':');
    }
    if host.starts_with('.') || host.ends_with('.') || host.contains("..") {
        return false;
    }
    for label in host.split('.') {
        if label.is_empty()
            || label.len() > 63
            || label.starts_with('-')
            || label.ends_with('-')
            || !label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        {
            return false;
        }
    }
    true
}

/// Returns true if a hostname refers to localhost, loopback (127.0.0.0/8, ::1, 0.0.0.0),
/// or a local-only `.local` / `.localhost` domain (including `merchantos.local`).
pub fn is_loopback_or_local_host(host: &str) -> bool {
    let clean = host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    clean == "localhost"
        || clean.ends_with(".localhost")
        || clean == "127.0.0.1"
        || (is_ipv4_literal(&clean) && clean.starts_with("127."))
        || clean == "::1"
        || clean == "0:0:0:0:0:0:0:1"
        || clean == "0.0.0.0"
        || clean == "merchantos.local"
        || clean.ends_with(".local")
}

/// Validates a WebAuthn Relying Party ID (RP ID) according to W3C WebAuthn and environment policy.
/// In production: must be an explicit, valid multi-label domain (never empty, localhost, IP, `.local`, or wildcard).
pub fn validate_webauthn_rp_id(rp_id: &str, is_production: bool) -> Result<String, String> {
    let trimmed = rp_id.trim();
    if trimmed.is_empty() {
        return Err("WebAuthn RP ID must be explicitly configured and cannot be empty".to_string());
    }
    if trimmed.contains("://")
        || trimmed.contains('/')
        || trimmed.contains(':')
        || trimmed.contains('?')
        || trimmed.contains('#')
        || trimmed.contains('@')
        || trimmed.contains('*')
        || trimmed
            .chars()
            .any(|c| c.is_whitespace() || c.is_ascii_control())
    {
        return Err(format!(
            "WebAuthn RP ID '{}' must be a bare domain hostname without scheme, port, path, or wildcards",
            trimmed
        ));
    }

    let normalized = trimmed.to_ascii_lowercase();
    if !is_valid_hostname_or_ip(&normalized) {
        return Err(format!("Invalid WebAuthn RP ID hostname '{}'", trimmed));
    }

    if is_production {
        if is_loopback_or_local_host(&normalized) {
            return Err(format!(
                "Production WebAuthn RP ID '{}' cannot be localhost, loopback, or a .local domain",
                trimmed
            ));
        }
        if is_ipv4_literal(&normalized) || normalized.contains(':') {
            return Err(format!(
                "Production WebAuthn RP ID '{}' must be a valid domain name, not an IP address",
                trimmed
            ));
        }
        if !normalized.contains('.') {
            return Err(format!(
                "Production WebAuthn RP ID '{}' must be a valid multi-label domain name",
                trimmed
            ));
        }
    }

    Ok(normalized)
}

/// Returns true iff `origin_host` is identical to `rp_id` or is a valid subdomain of `rp_id`
/// (W3C WebAuthn registrable domain suffix rule).
pub fn is_origin_host_consistent_with_rp_id(origin_host: &str, rp_id: &str) -> bool {
    let host = origin_host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    let rp = rp_id.trim().to_ascii_lowercase();
    if host.is_empty() || rp.is_empty() {
        return false;
    }
    if host == rp {
        return true;
    }
    if is_ipv4_literal(&rp) || rp.contains(':') {
        return false;
    }
    host.ends_with(&format!(".{}", rp))
}

/// Checks whether a full WebAuthn origin string is syntactically valid and consistent with `rp_id`.
pub fn is_origin_consistent_with_rp_id(origin: &str, rp_id: &str) -> bool {
    match parse_webauthn_origin(origin) {
        Ok((_, host, _)) => is_origin_host_consistent_with_rp_id(&host, rp_id),
        Err(_) => false,
    }
}

/// Validates a single configured WebAuthn origin against environment rules and RP ID consistency.
pub fn validate_webauthn_origin(
    origin: &str,
    rp_id: &str,
    is_production: bool,
) -> Result<String, String> {
    let (scheme, host, _port) = parse_webauthn_origin(origin)?;

    if is_production {
        if scheme != "https" {
            return Err(format!(
                "Production WebAuthn origin '{}' must use secure HTTPS protocol",
                origin.trim()
            ));
        }
        if is_loopback_or_local_host(&host) {
            return Err(format!(
                "Production WebAuthn origin '{}' must not use localhost, 127.0.0.1, loopback, or .local hosts",
                origin.trim()
            ));
        }
    } else if scheme != "https" && !is_loopback_or_local_host(&host) {
        return Err(format!(
            "Non-HTTPS WebAuthn origin '{}' is only permitted for localhost/loopback hosts in development",
            origin.trim()
        ));
    }

    if !is_origin_host_consistent_with_rp_id(&host, rp_id) {
        return Err(format!(
            "WebAuthn origin '{}' host '{}' is not consistent with configured RP ID '{}'",
            origin.trim(),
            host,
            rp_id
        ));
    }

    Ok(origin.trim().to_string())
}

/// Validates W3C clientDataJSON for challenge, ceremony type, and exact expected origin.
/// Wildcards are strictly prohibited; `allowed_origins` must contain explicit trusted origins.
pub fn verify_client_data(
    client_data_raw: &[u8],
    expected_type: &str,
    expected_challenge: &str,
    allowed_origins: &[String],
) -> Result<CollectedClientData, String> {
    if allowed_origins.is_empty() {
        return Err("WebAuthn allowed origins configuration is empty".to_string());
    }

    let client_data: CollectedClientData = serde_json::from_slice(client_data_raw)
        .map_err(|e| format!("Invalid clientDataJSON structure: {}", e))?;

    if client_data.r#type != expected_type {
        return Err(format!(
            "WebAuthn clientData type mismatch: expected '{}', got '{}'",
            expected_type, client_data.r#type
        ));
    }

    if !crate::cloud::crypto::constant_time_compare(&client_data.challenge, expected_challenge) {
        return Err("WebAuthn challenge mismatch".to_string());
    }

    // Validate syntactic integrity of the browser-reported origin
    let _ = parse_webauthn_origin(&client_data.origin)?;

    let origin_clean = client_data.origin.trim();
    let is_allowed = allowed_origins.iter().any(|allowed| {
        let clean_allowed = allowed.trim();
        !clean_allowed.is_empty()
            && !clean_allowed.contains('*')
            && clean_allowed.eq_ignore_ascii_case(origin_clean)
    });

    if !is_allowed {
        return Err(format!(
            "WebAuthn origin mismatch: '{}' is not in allowed origins list",
            client_data.origin
        ));
    }

    Ok(client_data)
}

/// Verifies authenticatorData header flags, RP ID hash, and signature counter.
/// Returns (new_sign_count, is_user_verified).
pub fn verify_authenticator_data(
    auth_data: &[u8],
    expected_rp_id: &str,
    previous_sign_count: u32,
) -> Result<(u32, bool), String> {
    if auth_data.len() < 37 {
        return Err(format!(
            "authenticatorData too short: {} bytes, minimum is 37 bytes",
            auth_data.len()
        ));
    }

    // 1. Verify RP ID SHA-256 hash (bytes 0..32)
    let rp_id_hash = &auth_data[0..32];
    let expected_hash = Sha256::digest(expected_rp_id.as_bytes());
    if rp_id_hash != expected_hash.as_slice() {
        return Err(format!(
            "authenticatorData rpIdHash does not match RP ID '{}'",
            expected_rp_id
        ));
    }

    // 2. Verify Flags (byte 32)
    let flags = auth_data[32];
    let user_present = (flags & 0x01) != 0;
    let user_verified = (flags & 0x04) != 0;

    if !user_present {
        return Err("WebAuthn User Presence (UP) flag not asserted by authenticator".to_string());
    }

    // 3. Extract and check Sign Count (bytes 33..37, big-endian)
    let sign_count_bytes: [u8; 4] = auth_data[33..37]
        .try_into()
        .map_err(|_| "Failed to parse sign_count".to_string())?;
    let sign_count = u32::from_be_bytes(sign_count_bytes);

    // W3C WebAuthn Level 2 §7.2 Step 21 (AUD-H4):
    // If either the newly received sign_count or the stored previous_sign_count is nonzero,
    // sign_count MUST be strictly greater than previous_sign_count.
    // Both equal to 0 is permitted for legitimate authenticators without counter support.
    if (sign_count > 0 || previous_sign_count > 0) && sign_count <= previous_sign_count {
        return Err(format!(
            "Possible cloned authenticator detected: sign_count {} <= previous {}",
            sign_count, previous_sign_count
        ));
    }

    Ok((sign_count, user_verified))
}

/// Verifies a WebAuthn authentication assertion signature.
/// Supported algorithms: 'ES256' (P-256 ECDSA) and 'EdDSA' (Ed25519).
pub fn verify_assertion_signature(
    public_key_bytes: &[u8],
    algorithm: &str,
    auth_data: &[u8],
    client_data_json: &[u8],
    signature_bytes: &[u8],
    previous_sign_count: u32,
    expected_rp_id: &str,
) -> Result<u32, String> {
    // 1. Verify authenticator data invariants
    let (new_sign_count, _) = verify_authenticator_data(auth_data, expected_rp_id, previous_sign_count)?;

    // 2. Compute signed payload: authenticatorData || SHA-256(clientDataJSON)
    let client_data_hash = Sha256::digest(client_data_json);
    let mut signed_message = Vec::with_capacity(auth_data.len() + 32);
    signed_message.extend_from_slice(auth_data);
    signed_message.extend_from_slice(&client_data_hash);

    // 3. Verify signature by algorithm
    match algorithm.to_uppercase().as_str() {
        "ES256" => {
            let verifying_key = EcVerifyingKey::from_sec1_bytes(public_key_bytes)
                .map_err(|e| format!("Invalid P-256 SEC1 public key: {}", e))?;

            // W3C WebAuthn produces ASN.1/DER encoded ECDSA signatures
            let signature = EcSignature::from_der(signature_bytes)
                .or_else(|_| EcSignature::from_slice(signature_bytes))
                .map_err(|e| format!("Invalid ECDSA signature encoding: {}", e))?;

            verifying_key
                .verify(&signed_message, &signature)
                .map_err(|e| format!("WebAuthn ES256 signature verification failed: {}", e))?;
        }
        "EDDSA" | "ED25519" => {
            let key_bytes: [u8; 32] = public_key_bytes
                .try_into()
                .map_err(|_| "Ed25519 public key must be exactly 32 bytes".to_string())?;
            let verifying_key = EdVerifyingKey::from_bytes(&key_bytes)
                .map_err(|e| format!("Invalid Ed25519 public key: {}", e))?;

            let sig_bytes: [u8; 64] = signature_bytes
                .try_into()
                .map_err(|_| "Ed25519 signature must be exactly 64 bytes".to_string())?;
            let signature = Ed25519Signature::from_bytes(&sig_bytes);

            verifying_key
                .verify(&signed_message, &signature)
                .map_err(|e| format!("WebAuthn EdDSA signature verification failed: {}", e))?;
        }
        other => {
            return Err(format!("Unsupported WebAuthn signature algorithm: '{}'", other));
        }
    }

    Ok(new_sign_count)
}

/// Result of successfully verifying a WebAuthn registration attestationObject.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifiedAttestation {
    pub credential_id: String,
    pub public_key_hex: String,
    pub algorithm: String,
    pub sign_count: u32,
    pub aaguid: Option<String>,
}

/// Verifies W3C WebAuthn registration CBOR `attestationObject` under an explicit 'none' attestation policy.
///
/// Attestation Policy:
/// - Enforces the standard W3C WebAuthn 'none' attestation format (`fmt == "none"`).
/// - Validates that `attStmt` is strictly an empty CBOR map (`{}`) per W3C WebAuthn Level 2 §8.7.
/// - Explicitly rejects all other formats (e.g. `packed`, `fido-u2f`, `android-key`, `tpm`, `apple`).
/// - NOTE: Under the 'none' attestation statement policy, the ceremony cryptographically binds the public key,
///   credential ID, RP ID hash, and authenticator flags without establishing hardware provenance or authenticator
///   manufacturer identity.
///
/// Attested Credential Data Invariants Enforced:
/// 1. Valid CBOR map with "fmt", "attStmt", and "authData".
/// 2. `fmt` must equal "none"; `attStmt` must be an empty map `{}`.
/// 3. Minimum authData length of 55 bytes.
/// 4. SHA-256(expected_rp_id) matches authData rpIdHash (bytes 0..32).
/// 5. Flags (byte 32): UP (User Present, bit 0) must be 1, AT (Attested Credential Data, bit 6) must be 1.
/// 6. Valid credential ID extraction (bytes 53..55 length, bytes 55..55+L value; length > 0).
/// 7. COSE public key extraction and cryptographic validation for ES256 (COSE alg -7) and EdDSA (COSE alg -8).
pub fn verify_attestation_object(
    attestation_raw: &[u8],
    expected_rp_id: &str,
) -> Result<VerifiedAttestation, String> {
    if attestation_raw.is_empty() {
        return Err("attestationObject is empty".to_string());
    }

    let val: ciborium::Value = ciborium::from_reader(attestation_raw)
        .map_err(|e| format!("Malformed CBOR attestationObject: {}", e))?;

    let map = match val {
        ciborium::Value::Map(entries) => entries,
        _ => return Err("attestationObject is not a CBOR map".to_string()),
    };

    let mut fmt: Option<String> = None;
    let mut auth_data: Option<Vec<u8>> = None;
    let mut att_stmt: Option<ciborium::Value> = None;

    for (k, v) in map {
        if let ciborium::Value::Text(key_str) = k {
            match key_str.as_str() {
                "fmt" => {
                    if let ciborium::Value::Text(f) = v {
                        fmt = Some(f);
                    }
                }
                "authData" => {
                    if let ciborium::Value::Bytes(b) = v {
                        auth_data = Some(b);
                    }
                }
                "attStmt" => {
                    att_stmt = Some(v);
                }
                _ => {}
            }
        }
    }

    let fmt = fmt.ok_or_else(|| "attestationObject missing required 'fmt' field".to_string())?;
    let auth_data = auth_data.ok_or_else(|| "attestationObject missing required 'authData' field".to_string())?;
    let att_stmt_val = att_stmt.ok_or_else(|| "attestationObject missing required 'attStmt' field".to_string())?;

    // Enforce explicit attestation format policy: strictly "none"
    if fmt != "none" {
        return Err(format!(
            "Unsupported attestation format '{}'. Server policy strictly requires 'none' attestation (W3C WebAuthn Level 2 §8.7)",
            fmt
        ));
    }

    // For "none" format, attStmt MUST be an empty map
    match att_stmt_val {
        ciborium::Value::Map(entries) => {
            if !entries.is_empty() {
                return Err("Invalid 'none' attestation: 'attStmt' must be an empty map".to_string());
            }
        }
        _ => {
            return Err("Invalid 'none' attestation: 'attStmt' must be a CBOR map".to_string());
        }
    }

    if auth_data.len() < 55 {
        return Err(format!(
            "attestation authData too short: {} bytes, minimum required is 55 bytes",
            auth_data.len()
        ));
    }

    // 1. Verify RP ID SHA-256 hash (bytes 0..32)
    let rp_id_hash = &auth_data[0..32];
    let expected_hash = Sha256::digest(expected_rp_id.as_bytes());
    if rp_id_hash != expected_hash.as_slice() {
        return Err(format!(
            "attestation authData rpIdHash does not match expected RP ID '{}'",
            expected_rp_id
        ));
    }

    // 2. Verify Flags (byte 32)
    let flags = auth_data[32];
    let up = (flags & 0x01) != 0;
    let at = (flags & 0x40) != 0;

    if !up {
        return Err("WebAuthn User Presence (UP) flag not asserted in attestation authData".to_string());
    }
    if !at {
        return Err("WebAuthn Attested Credential Data (AT) flag not set in registration authData".to_string());
    }

    // 3. Extract Sign Count (bytes 33..37, big-endian)
    let sign_count_bytes: [u8; 4] = auth_data[33..37]
        .try_into()
        .map_err(|_| "Failed to parse sign_count from attestation authData".to_string())?;
    let sign_count = u32::from_be_bytes(sign_count_bytes);

    // 4. Extract AAGUID (bytes 37..53)
    let aaguid_bytes = &auth_data[37..53];
    let aaguid_hex = hex::encode(aaguid_bytes);

    // 5. Extract Credential ID (bytes 53..55 length, 55..55+L bytes)
    let cred_id_len = u16::from_be_bytes([auth_data[53], auth_data[54]]) as usize;
    if cred_id_len == 0 {
        return Err("Attested credential ID length cannot be zero".to_string());
    }
    if auth_data.len() < 55 + cred_id_len {
        return Err(format!(
            "attestation authData truncated: credential length is {}, but only {} bytes remain",
            cred_id_len,
            auth_data.len() - 55
        ));
    }
    let cred_id_bytes = &auth_data[55..55 + cred_id_len];
    let credential_id = URL_SAFE_NO_PAD.encode(cred_id_bytes);

    // 6. Extract and parse COSE Key (bytes 55+L..)
    let cose_bytes = &auth_data[55 + cred_id_len..];
    if cose_bytes.is_empty() {
        return Err("attestation authData missing credentialPublicKey COSE structure".to_string());
    }

    let cose_val: ciborium::Value = ciborium::from_reader(cose_bytes)
        .map_err(|e| format!("Failed to parse COSE credentialPublicKey CBOR: {}", e))?;

    let cose_map = match cose_val {
        ciborium::Value::Map(entries) => entries,
        _ => return Err("COSE credentialPublicKey is not a CBOR map".to_string()),
    };

    let mut kty: Option<i64> = None;
    let mut alg: Option<i64> = None;
    let mut crv: Option<i64> = None;
    let mut x_bytes: Option<Vec<u8>> = None;
    let mut y_bytes: Option<Vec<u8>> = None;

    for (k, v) in cose_map {
        let key_num = match k {
            ciborium::Value::Integer(i) => i.try_into().unwrap_or(0),
            _ => continue,
        };
        match key_num {
            1 => {
                if let ciborium::Value::Integer(i) = v {
                    kty = Some(i.try_into().unwrap_or(0));
                }
            }
            3 => {
                if let ciborium::Value::Integer(i) = v {
                    alg = Some(i.try_into().unwrap_or(0));
                }
            }
            -1 => {
                if let ciborium::Value::Integer(i) = v {
                    crv = Some(i.try_into().unwrap_or(0));
                }
            }
            -2 => {
                if let ciborium::Value::Bytes(b) = v {
                    x_bytes = Some(b);
                }
            }
            -3 => {
                if let ciborium::Value::Bytes(b) = v {
                    y_bytes = Some(b);
                }
            }
            _ => {}
        }
    }

    let (public_key_hex, algorithm) = match (alg, kty, crv) {
        // ES256 (alg -7, kty 2 = EC2, crv 1 = P-256)
        (Some(-7), _, _) | (_, Some(2), Some(1)) => {
            let x = x_bytes.ok_or_else(|| "COSE P-256 public key missing x-coordinate (key -2)".to_string())?;
            let y = y_bytes.ok_or_else(|| "COSE P-256 public key missing y-coordinate (key -3)".to_string())?;

            if x.len() != 32 || y.len() != 32 {
                return Err(format!(
                    "Invalid P-256 coordinate lengths: x={} bytes, y={} bytes; expected 32 bytes each",
                    x.len(),
                    y.len()
                ));
            }

            let mut sec1 = Vec::with_capacity(65);
            sec1.push(0x04); // uncompressed SEC1
            sec1.extend_from_slice(&x);
            sec1.extend_from_slice(&y);

            // Verify with p256 to ensure valid point on curve
            EcVerifyingKey::from_sec1_bytes(&sec1)
                .map_err(|e| format!("Invalid P-256 elliptic curve point: {}", e))?;

            (hex::encode(sec1), "ES256".to_string())
        }
        // EdDSA (alg -8, kty 1 = OKP, crv 6 = Ed25519)
        (Some(-8), _, _) | (_, Some(1), Some(6)) => {
            let x = x_bytes.ok_or_else(|| "COSE Ed25519 public key missing x (key -2)".to_string())?;
            if x.len() != 32 {
                return Err(format!(
                    "Invalid Ed25519 public key length: {} bytes; expected 32 bytes",
                    x.len()
                ));
            }

            let key_bytes: [u8; 32] = x
                .try_into()
                .map_err(|_| "Failed to convert Ed25519 key bytes".to_string())?;
            EdVerifyingKey::from_bytes(&key_bytes)
                .map_err(|e| format!("Invalid Ed25519 public key point: {}", e))?;

            (hex::encode(key_bytes), "EdDSA".to_string())
        }
        _ => {
            return Err(format!(
                "Unsupported or unrecognized COSE key parameters: alg={:?}, kty={:?}, crv={:?}",
                alg, kty, crv
            ));
        }
    };

    Ok(VerifiedAttestation {
        credential_id,
        public_key_hex,
        algorithm,
        sign_count,
        aaguid: Some(aaguid_hex),
    })
}

/// Helper function to build a valid CBOR `attestationObject` with `fmt: "none"` for testing and fixture creation.
pub fn build_test_attestation_object(
    rp_id: &str,
    credential_id: &[u8],
    algorithm: &str,
    public_key_bytes: &[u8],
    sign_count: u32,
) -> Result<Vec<u8>, String> {
    // 1. Build COSE key CBOR
    let cose_cbor = match algorithm.to_uppercase().as_str() {
        "ES256" => {
            // public_key_bytes should be 65-byte uncompressed SEC1 (0x04 || x || y)
            if public_key_bytes.len() != 65 || public_key_bytes[0] != 0x04 {
                return Err("P-256 SEC1 public key must be 65 bytes starting with 0x04".to_string());
            }
            let x = public_key_bytes[1..33].to_vec();
            let y = public_key_bytes[33..65].to_vec();

            let cose_map: Vec<(ciborium::Value, ciborium::Value)> = vec![
                (ciborium::Value::Integer(1.into()), ciborium::Value::Integer(2.into())), // kty: EC2
                (ciborium::Value::Integer(3.into()), ciborium::Value::Integer((-7).into())), // alg: ES256
                (ciborium::Value::Integer((-1).into()), ciborium::Value::Integer(1.into())), // crv: P-256
                (ciborium::Value::Integer((-2).into()), ciborium::Value::Bytes(x)),
                (ciborium::Value::Integer((-3).into()), ciborium::Value::Bytes(y)),
            ];

            let mut buf = Vec::new();
            ciborium::into_writer(&ciborium::Value::Map(cose_map), &mut buf)
                .map_err(|e| format!("Failed to serialize COSE key: {}", e))?;
            buf
        }
        "EDDSA" | "ED25519" => {
            if public_key_bytes.len() != 32 {
                return Err("Ed25519 public key must be 32 bytes".to_string());
            }
            let x = public_key_bytes.to_vec();

            let cose_map: Vec<(ciborium::Value, ciborium::Value)> = vec![
                (ciborium::Value::Integer(1.into()), ciborium::Value::Integer(1.into())), // kty: OKP
                (ciborium::Value::Integer(3.into()), ciborium::Value::Integer((-8).into())), // alg: EdDSA
                (ciborium::Value::Integer((-1).into()), ciborium::Value::Integer(6.into())), // crv: Ed25519
                (ciborium::Value::Integer((-2).into()), ciborium::Value::Bytes(x)),
            ];

            let mut buf = Vec::new();
            ciborium::into_writer(&ciborium::Value::Map(cose_map), &mut buf)
                .map_err(|e| format!("Failed to serialize COSE key: {}", e))?;
            buf
        }
        other => return Err(format!("Unsupported algorithm for test attestation: {}", other)),
    };

    // 2. Build authData
    let rp_id_hash = Sha256::digest(rp_id.as_bytes());
    let flags: u8 = 0x41; // UP (0x01) + AT (0x40)
    let aaguid = [0u8; 16];
    let cred_len = (credential_id.len() as u16).to_be_bytes();

    let mut auth_data = Vec::with_capacity(55 + credential_id.len() + cose_cbor.len());
    auth_data.extend_from_slice(&rp_id_hash);
    auth_data.push(flags);
    auth_data.extend_from_slice(&sign_count.to_be_bytes());
    auth_data.extend_from_slice(&aaguid);
    auth_data.extend_from_slice(&cred_len);
    auth_data.extend_from_slice(credential_id);
    auth_data.extend_from_slice(&cose_cbor);

    // 3. Build attestationObject CBOR map: { "fmt": "none", "attStmt": {}, "authData": auth_data }
    let att_map: Vec<(ciborium::Value, ciborium::Value)> = vec![
        (ciborium::Value::Text("fmt".to_string()), ciborium::Value::Text("none".to_string())),
        (ciborium::Value::Text("attStmt".to_string()), ciborium::Value::Map(Vec::new())),
        (ciborium::Value::Text("authData".to_string()), ciborium::Value::Bytes(auth_data)),
    ];

    let mut att_bytes = Vec::new();
    ciborium::into_writer(&ciborium::Value::Map(att_map), &mut att_bytes)
        .map_err(|e| format!("Failed to serialize attestationObject CBOR: {}", e))?;

    Ok(att_bytes)
}

/// Helper function to build custom CBOR `attestationObject` with arbitrary fmt, attStmt, and flags for testing.
pub fn build_test_attestation_object_custom(
    rp_id: &str,
    credential_id: &[u8],
    algorithm: &str,
    public_key_bytes: &[u8],
    sign_count: u32,
    fmt: &str,
    att_stmt: ciborium::Value,
    flags: u8,
) -> Result<Vec<u8>, String> {
    // 1. Build COSE key CBOR
    let cose_cbor = match algorithm.to_uppercase().as_str() {
        "ES256" => {
            if public_key_bytes.len() != 65 || public_key_bytes[0] != 0x04 {
                return Err("P-256 SEC1 public key must be 65 bytes starting with 0x04".to_string());
            }
            let x = public_key_bytes[1..33].to_vec();
            let y = public_key_bytes[33..65].to_vec();

            let cose_map: Vec<(ciborium::Value, ciborium::Value)> = vec![
                (ciborium::Value::Integer(1.into()), ciborium::Value::Integer(2.into())),
                (ciborium::Value::Integer(3.into()), ciborium::Value::Integer((-7).into())),
                (ciborium::Value::Integer((-1).into()), ciborium::Value::Integer(1.into())),
                (ciborium::Value::Integer((-2).into()), ciborium::Value::Bytes(x)),
                (ciborium::Value::Integer((-3).into()), ciborium::Value::Bytes(y)),
            ];

            let mut buf = Vec::new();
            ciborium::into_writer(&ciborium::Value::Map(cose_map), &mut buf)
                .map_err(|e| format!("Failed to serialize COSE key: {}", e))?;
            buf
        }
        "EDDSA" | "ED25519" => {
            if public_key_bytes.len() != 32 {
                return Err("Ed25519 public key must be 32 bytes".to_string());
            }
            let x = public_key_bytes.to_vec();

            let cose_map: Vec<(ciborium::Value, ciborium::Value)> = vec![
                (ciborium::Value::Integer(1.into()), ciborium::Value::Integer(1.into())),
                (ciborium::Value::Integer(3.into()), ciborium::Value::Integer((-8).into())),
                (ciborium::Value::Integer((-1).into()), ciborium::Value::Integer(6.into())),
                (ciborium::Value::Integer((-2).into()), ciborium::Value::Bytes(x)),
            ];

            let mut buf = Vec::new();
            ciborium::into_writer(&ciborium::Value::Map(cose_map), &mut buf)
                .map_err(|e| format!("Failed to serialize COSE key: {}", e))?;
            buf
        }
        other => return Err(format!("Unsupported algorithm for test attestation: {}", other)),
    };

    // 2. Build authData
    let rp_id_hash = Sha256::digest(rp_id.as_bytes());
    let aaguid = [0u8; 16];
    let cred_len = (credential_id.len() as u16).to_be_bytes();

    let mut auth_data = Vec::with_capacity(55 + credential_id.len() + cose_cbor.len());
    auth_data.extend_from_slice(&rp_id_hash);
    auth_data.push(flags);
    auth_data.extend_from_slice(&sign_count.to_be_bytes());
    auth_data.extend_from_slice(&aaguid);
    auth_data.extend_from_slice(&cred_len);
    auth_data.extend_from_slice(credential_id);
    auth_data.extend_from_slice(&cose_cbor);

    // 3. Build attestationObject CBOR map
    let att_map: Vec<(ciborium::Value, ciborium::Value)> = vec![
        (ciborium::Value::Text("fmt".to_string()), ciborium::Value::Text(fmt.to_string())),
        (ciborium::Value::Text("attStmt".to_string()), att_stmt),
        (ciborium::Value::Text("authData".to_string()), ciborium::Value::Bytes(auth_data)),
    ];

    let mut att_bytes = Vec::new();
    ciborium::into_writer(&ciborium::Value::Map(att_map), &mut att_bytes)
        .map_err(|e| format!("Failed to serialize attestationObject CBOR: {}", e))?;

    Ok(att_bytes)
}
