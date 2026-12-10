use crate::license::error::LicenseError;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};

/// Official embedded public key for production license verification.
/// NEVER contains or exposes the private signing key.
pub const OFFICIAL_PUBLIC_KEY_HEX: &str =
    "899f0cf8c79a86a34ce90353bf2d312679e69c94e2bcd7fe25774aebb5b3a4bf";

/// Builds the canonical, deterministic string representation of a license grant.
/// Any tampering with any constituent parameter results in a payload mismatch
/// and subsequent signature verification failure.
pub fn build_canonical_payload(
    license_id: &str,
    merchant_account_id: &str,
    subscription_id: &str,
    plan_code: &str,
    valid_from: &str,
    expires_at: Option<&str>,
    device_limit: i32,
    device_binding_mode: &str,
    license_version: u32,
) -> String {
    format!(
        "v={}|id={}|merchant={}|sub={}|plan={}|valid_from={}|expires_at={}|limit={}|mode={}",
        license_version,
        license_id.trim(),
        merchant_account_id.trim(),
        subscription_id.trim(),
        plan_code.trim(),
        valid_from.trim(),
        expires_at.unwrap_or("").trim(),
        device_limit,
        device_binding_mode.trim()
    )
}

/// Parses an Ed25519 verifying key from 64-character hex string.
pub fn parse_verifying_key_hex(hex_str: &str) -> Result<VerifyingKey, LicenseError> {
    let raw = hex::decode(hex_str.trim())
        .map_err(|_| LicenseError::InvalidSignatureFormat)?;
    if raw.len() != 32 {
        return Err(LicenseError::InvalidSignatureFormat);
    }
    let mut key_bytes = [0u8; 32];
    key_bytes.copy_from_slice(&raw);
    VerifyingKey::from_bytes(&key_bytes)
        .map_err(|_| LicenseError::InvalidSignatureFormat)
}

/// Verifies an Ed25519 signature against the canonical payload.
pub fn verify_signature(
    verifying_key: &VerifyingKey,
    canonical_payload: &str,
    signature_hex: &str,
) -> Result<(), LicenseError> {
    let sig_bytes = hex::decode(signature_hex.trim())
        .map_err(|_| LicenseError::InvalidSignatureFormat)?;
    if sig_bytes.len() != 64 {
        return Err(LicenseError::InvalidSignatureFormat);
    }
    let signature = Signature::from_slice(&sig_bytes)
        .map_err(|_| LicenseError::InvalidSignatureFormat)?;

    verifying_key
        .verify(canonical_payload.as_bytes(), &signature)
        .map_err(|_| LicenseError::CryptographicSignatureInvalid)?;

    Ok(())
}

/// Helper for test fixtures and simulated authority issuance.
/// Does NOT embed or persist private keys in the application.
pub fn sign_canonical_payload_with_key(
    signing_key: &ed25519_dalek::SigningKey,
    canonical_payload: &str,
) -> String {
    use ed25519_dalek::Signer;
    let sig = signing_key.sign(canonical_payload.as_bytes());
    hex::encode(sig.to_bytes())
}
