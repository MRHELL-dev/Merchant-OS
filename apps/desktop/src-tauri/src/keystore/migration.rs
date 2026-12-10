use ed25519_dalek::SigningKey;
use rusqlite::{params, Connection};

use crate::keystore::error::KeystoreError;
use crate::keystore::models::MigrationOutcome;
use crate::keystore::service::DeviceKeystore;

/// Key candidates checked in `system_metadata` table for legacy representations.
const LEGACY_KEY_CANDIDATES: &[&str] = &[
    "device_signing_key",
    "device_private_key",
    "device_ed25519_seed",
];

/// Safely inspects existing SQLite application state for legacy stored device keys,
/// encrypts them into the OS-backed secure keystore, verifies the stored representation,
/// and retires the legacy plaintext representation without risking data loss.
pub fn migrate_from_legacy_system_metadata(
    conn: &Connection,
    keystore: &DeviceKeystore,
) -> Result<MigrationOutcome, KeystoreError> {
    // 1. If secure keystore is already enrolled, do not alter or overwrite
    if keystore.has_enrolled_identity() {
        return Ok(MigrationOutcome::AlreadyMigrated);
    }

    // 2. Check if system_metadata table exists
    let table_exists: bool = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'system_metadata'",
            [],
            |r| r.get::<_, i64>(0).map(|c| c > 0),
        )
        .unwrap_or(false);

    if !table_exists {
        return Ok(MigrationOutcome::NoLegacyKeyFound);
    }

    // 3. Search for legacy key candidate in system_metadata
    let mut found_legacy_key: Option<(String, String)> = None; // (key_name, value)
    for &key_name in LEGACY_KEY_CANDIDATES {
        let row_res = conn.query_row(
            "SELECT value FROM system_metadata WHERE key = ?1",
            params![key_name],
            |r| r.get::<_, String>(0),
        );
        if let Ok(val) = row_res {
            let trimmed = val.trim().to_string();
            if !trimmed.is_empty() {
                found_legacy_key = Some((key_name.to_string(), trimmed));
                break;
            }
        }
    }

    let (legacy_key_name, legacy_val) = match found_legacy_key {
        Some(k) => k,
        None => return Ok(MigrationOutcome::NoLegacyKeyFound),
    };

    // 4. Parse 32-byte seed from hex or base64
    let seed_bytes = parse_legacy_key_bytes(&legacy_val).map_err(|e| {
        KeystoreError::MigrationError(format!(
            "Failed to parse legacy key from system_metadata.{}: {}",
            legacy_key_name, e
        ))
    })?;

    let signing_key = SigningKey::from_bytes(&seed_bytes);

    // 5. Look up device_id and merchant_account_id ensuring strict merchant correlation
    let (device_id, merchant_account_id) = {
        let sys_dev: Option<String> = conn
            .query_row(
                "SELECT value FROM system_metadata WHERE key = 'device_id'",
                [],
                |r| r.get(0),
            )
            .ok()
            .and_then(|v: String| {
                let t = v.trim().to_string();
                if t.is_empty() { None } else { Some(t) }
            });

        let sys_merchant: Option<String> = conn
            .query_row(
                "SELECT value FROM system_metadata WHERE key = 'merchant_account_id'",
                [],
                |r| r.get(0),
            )
            .ok()
            .and_then(|v: String| {
                let t = v.trim().to_string();
                if t.is_empty() { None } else { Some(t) }
            });

        match (sys_dev, sys_merchant) {
            (Some(d), Some(m)) => (d, m),
            (Some(d), None) => {
                // If device_id is known, resolve its corresponding merchant_account_id from devices table
                let m_opt: Option<String> = conn
                    .query_row(
                        "SELECT merchant_account_id FROM devices WHERE id = ?1",
                        params![d],
                        |r| r.get(0),
                    )
                    .ok();
                let m = m_opt.unwrap_or_else(|| "cma_migrated_merchant".to_string());
                (d, m)
            }
            (None, Some(m)) => {
                // If merchant is known, resolve the active device for that merchant
                let d_opt: Option<String> = conn
                    .query_row(
                        "SELECT id FROM devices WHERE merchant_account_id = ?1 AND status = 'ACTIVE' LIMIT 1",
                        params![m],
                        |r| r.get(0),
                    )
                    .ok();
                let d = d_opt.unwrap_or_else(|| "cdev_migrated_terminal".to_string());
                (d, m)
            }
            (None, None) => {
                // Query active device record containing correlated (id, merchant_account_id)
                let dev_row: Option<(String, String)> = conn
                    .query_row(
                        "SELECT id, merchant_account_id FROM devices WHERE status = 'ACTIVE' LIMIT 1",
                        [],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .ok();

                if let Some((d, m)) = dev_row {
                    (d, m)
                } else {
                    let m = conn
                        .query_row(
                            "SELECT id FROM merchant_accounts WHERE status = 'ACTIVE' LIMIT 1",
                            [],
                            |r| r.get::<_, String>(0),
                        )
                        .unwrap_or_else(|_| "cma_migrated_merchant".to_string());
                    ("cdev_migrated_terminal".to_string(), m)
                }
            }
        }
    };

    // 6. Enroll key into secure keystore
    let metadata = keystore
        .enroll_existing_device_key(&device_id, &merchant_account_id, &signing_key)
        .map_err(|e| {
            KeystoreError::MigrationError(format!(
                "Failed to enroll legacy key into secure keystore: {}",
                e
            ))
        })?;

    // 7. Authoritative Re-read & Verification before retiring legacy state:
    // If decryption or verification fails, abort immediately without touching SQLite.
    let verified_key = match keystore.load_signing_key() {
        Ok(k) => k,
        Err(e) => {
            // Roll back secure keystore to avoid broken state
            let _ = keystore.clear_device_identity_for_testing();
            return Err(KeystoreError::MigrationError(format!(
                "Decryption verification of newly migrated key failed: {}. Original legacy key preserved.",
                e
            )));
        }
    };

    if verified_key.to_bytes() != signing_key.to_bytes() {
        let _ = keystore.clear_device_identity_for_testing();
        return Err(KeystoreError::MigrationError(
            "Migrated key byte verification mismatch. Original legacy key preserved.".to_string(),
        ));
    }

    // 8. Safely retire the legacy key representation in SQLite within an atomic transaction
    let now = crate::cloud::crypto::now_iso();
    let tx = conn.unchecked_transaction().map_err(|e| {
        KeystoreError::StorageError(format!("Failed to start transaction to retire legacy key: {}", e))
    })?;

    tx.execute(
        "DELETE FROM system_metadata WHERE key = ?1",
        params![legacy_key_name],
    )
    .map_err(|e| KeystoreError::StorageError(e.to_string()))?;

    tx.execute(
        "INSERT INTO system_metadata (key, value, updated_at) VALUES ('device_key_migrated_at', ?1, ?1)",
        params![now],
    )
    .map_err(|e| KeystoreError::StorageError(e.to_string()))?;

    tx.commit()
        .map_err(|e| KeystoreError::StorageError(e.to_string()))?;

    Ok(MigrationOutcome::MigratedSuccessfully {
        device_id: metadata.device_id,
        public_key_hex: metadata.public_key_hex,
    })
}

fn parse_legacy_key_bytes(raw: &str) -> Result<[u8; 32], String> {
    if raw.len() == 64 {
        let bytes = hex::decode(raw).map_err(|e| format!("Invalid hex: {}", e))?;
        if bytes.len() == 32 {
            let mut arr = [0u8; 32];
            arr.copy_from_slice(&bytes);
            return Ok(arr);
        }
    }

    use base64::Engine;
    if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(raw) {
        if bytes.len() == 32 {
            let mut arr = [0u8; 32];
            arr.copy_from_slice(&bytes);
            return Ok(arr);
        }
    }

    Err("Raw string is neither 64-character hex nor 32-byte base64".to_string())
}

