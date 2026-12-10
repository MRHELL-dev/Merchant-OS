use rusqlite::{params, Connection, Result};

use crate::device_auth::error::DeviceAuthError;
use crate::device_auth::models::{
    DeviceAccessEntitlement, DeviceEntitlementSource, DeviceEntitlementState,
    DeviceWithEntitlementDto, PairingRequest, PairingRequestStatus,
};
use crate::identity::models::{DeviceStatus, DeviceType};

pub struct DeviceAuthRepository;

impl DeviceAuthRepository {
    pub fn new() -> Self {
        Self
    }

    // ============================================================================================
    // 1. PAIRING REQUESTS
    // ============================================================================================

    pub fn create_pairing_request(&self, conn: &Connection, req: &PairingRequest) -> Result<(), DeviceAuthError> {
        conn.execute(
            "INSERT INTO pairing_requests (
                id, merchant_account_id, pairing_pin_hash, pairing_token_hash, salt,
                target_device_name, target_device_type, target_device_fingerprint,
                status, attempts, max_attempts, expires_at, approved_by_user_id,
                approved_at, consumed_device_id, consumed_at, created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
            params![
                req.id,
                req.merchant_account_id,
                req.pairing_pin_hash,
                req.pairing_token_hash,
                req.salt,
                req.target_device_name,
                req.target_device_type.as_str(),
                req.target_device_fingerprint,
                req.status.as_str(),
                req.attempts,
                req.max_attempts,
                req.expires_at,
                req.approved_by_user_id,
                req.approved_at,
                req.consumed_device_id,
                req.consumed_at,
                req.created_at,
                req.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_pairing_request_by_id(&self, conn: &Connection, id: &str) -> Result<Option<PairingRequest>, DeviceAuthError> {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_account_id, pairing_pin_hash, pairing_token_hash, salt,
                    target_device_name, target_device_type, target_device_fingerprint,
                    status, attempts, max_attempts, expires_at, approved_by_user_id,
                    approved_at, consumed_device_id, consumed_at, created_at, updated_at
             FROM pairing_requests WHERE id = ?1",
        )?;
        let mut rows = stmt.query(params![id])?;
        if let Some(row) = rows.next()? {
            Ok(Some(Self::map_pairing_request(row)?))
        } else {
            Ok(None)
        }
    }

    pub fn get_pairing_request_by_token_hash(&self, conn: &Connection, token_hash: &str) -> Result<Option<PairingRequest>, DeviceAuthError> {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_account_id, pairing_pin_hash, pairing_token_hash, salt,
                    target_device_name, target_device_type, target_device_fingerprint,
                    status, attempts, max_attempts, expires_at, approved_by_user_id,
                    approved_at, consumed_device_id, consumed_at, created_at, updated_at
             FROM pairing_requests WHERE pairing_token_hash = ?1",
        )?;
        let mut rows = stmt.query(params![token_hash])?;
        if let Some(row) = rows.next()? {
            Ok(Some(Self::map_pairing_request(row)?))
        } else {
            Ok(None)
        }
    }

    pub fn update_pairing_request_attempts(
        &self,
        conn: &Connection,
        id: &str,
        new_attempts: u32,
        new_status: Option<PairingRequestStatus>,
        updated_at: &str,
    ) -> Result<(), DeviceAuthError> {
        if let Some(status) = new_status {
            conn.execute(
                "UPDATE pairing_requests SET attempts = ?1, status = ?2, updated_at = ?3 WHERE id = ?4",
                params![new_attempts, status.as_str(), updated_at, id],
            )?;
        } else {
            conn.execute(
                "UPDATE pairing_requests SET attempts = ?1, updated_at = ?2 WHERE id = ?3",
                params![new_attempts, updated_at, id],
            )?;
        }
        Ok(())
    }

    pub fn update_pairing_request_status(
        &self,
        conn: &Connection,
        id: &str,
        status: PairingRequestStatus,
        updated_at: &str,
    ) -> Result<(), DeviceAuthError> {
        conn.execute(
            "UPDATE pairing_requests SET status = ?1, updated_at = ?2 WHERE id = ?3",
            params![status.as_str(), updated_at, id],
        )?;
        Ok(())
    }

    pub fn approve_pairing_request(
        &self,
        conn: &Connection,
        id: &str,
        user_id: &str,
        approved_at: &str,
    ) -> Result<(), DeviceAuthError> {
        conn.execute(
            "UPDATE pairing_requests
             SET status = 'APPROVED', approved_by_user_id = ?1, approved_at = ?2, updated_at = ?2
             WHERE id = ?3 AND status = 'PENDING'",
            params![user_id, approved_at, id],
        )?;
        Ok(())
    }

    /// Atomically transitions pairing request from APPROVED to CONSUMED.
    /// Returns true if successfully updated, or false if already consumed/raced.
    pub fn consume_pairing_request_atomically(
        &self,
        conn: &Connection,
        id: &str,
        device_id: &str,
        consumed_at: &str,
    ) -> Result<bool, DeviceAuthError> {
        let rows_affected = conn.execute(
            "UPDATE pairing_requests
             SET status = 'CONSUMED', consumed_device_id = ?1, consumed_at = ?2, updated_at = ?2
             WHERE id = ?3 AND status = 'APPROVED'",
            params![device_id, consumed_at, id],
        )?;
        Ok(rows_affected == 1)
    }

    pub fn list_pairing_requests_for_account(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
    ) -> Result<Vec<PairingRequest>, DeviceAuthError> {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_account_id, pairing_pin_hash, pairing_token_hash, salt,
                    target_device_name, target_device_type, target_device_fingerprint,
                    status, attempts, max_attempts, expires_at, approved_by_user_id,
                    approved_at, consumed_device_id, consumed_at, created_at, updated_at
             FROM pairing_requests WHERE merchant_account_id = ?1 ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map(params![merchant_account_id], |row| Self::map_pairing_request(row))?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    fn map_pairing_request(row: &rusqlite::Row<'_>) -> rusqlite::Result<PairingRequest> {
        let dev_type_str: String = row.get(6)?;
        let status_str: String = row.get(8)?;

        let target_device_type = DeviceType::from_str(&dev_type_str)
            .unwrap_or(DeviceType::Desktop);
        let status = PairingRequestStatus::from_str(&status_str)
            .unwrap_or(PairingRequestStatus::Pending);

        Ok(PairingRequest {
            id: row.get(0)?,
            merchant_account_id: row.get(1)?,
            pairing_pin_hash: row.get(2)?,
            pairing_token_hash: row.get(3)?,
            salt: row.get(4)?,
            target_device_name: row.get(5)?,
            target_device_type,
            target_device_fingerprint: row.get(7)?,
            status,
            attempts: row.get(9)?,
            max_attempts: row.get(10)?,
            expires_at: row.get(11)?,
            approved_by_user_id: row.get(12)?,
            approved_at: row.get(13)?,
            consumed_device_id: row.get(14)?,
            consumed_at: row.get(15)?,
            created_at: row.get(16)?,
            updated_at: row.get(17)?,
        })
    }

    // ============================================================================================
    // 2. DEVICE ACCESS ENTITLEMENTS
    // ============================================================================================

    pub fn create_entitlement(&self, conn: &Connection, ent: &DeviceAccessEntitlement) -> Result<(), DeviceAuthError> {
        conn.execute(
            "INSERT INTO device_access_entitlements (
                id, merchant_account_id, device_id, state, source,
                issued_at, expires_at, revoked_at, created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                ent.id,
                ent.merchant_account_id,
                ent.device_id,
                ent.state.as_str(),
                ent.source.as_str(),
                ent.issued_at,
                ent.expires_at,
                ent.revoked_at,
                ent.created_at,
                ent.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_entitlement_by_account_and_device(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        device_id: &str,
    ) -> Result<Option<DeviceAccessEntitlement>, DeviceAuthError> {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_account_id, device_id, state, source,
                    issued_at, expires_at, revoked_at, created_at, updated_at
             FROM device_access_entitlements
             WHERE merchant_account_id = ?1 AND device_id = ?2
             ORDER BY created_at DESC LIMIT 1",
        )?;
        let mut rows = stmt.query(params![merchant_account_id, device_id])?;
        if let Some(row) = rows.next()? {
            Ok(Some(Self::map_entitlement(row)?))
        } else {
            Ok(None)
        }
    }

    pub fn get_entitlement_by_device(
        &self,
        conn: &Connection,
        device_id: &str,
    ) -> Result<Option<DeviceAccessEntitlement>, DeviceAuthError> {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_account_id, device_id, state, source,
                    issued_at, expires_at, revoked_at, created_at, updated_at
             FROM device_access_entitlements
             WHERE device_id = ?1
             ORDER BY created_at DESC LIMIT 1",
        )?;
        let mut rows = stmt.query(params![device_id])?;
        if let Some(row) = rows.next()? {
            Ok(Some(Self::map_entitlement(row)?))
        } else {
            Ok(None)
        }
    }

    pub fn update_entitlement_state(
        &self,
        conn: &Connection,
        id: &str,
        state: DeviceEntitlementState,
        revoked_at: Option<&str>,
        updated_at: &str,
    ) -> Result<(), DeviceAuthError> {
        conn.execute(
            "UPDATE device_access_entitlements
             SET state = ?1, revoked_at = ?2, updated_at = ?3
             WHERE id = ?4",
            params![state.as_str(), revoked_at, updated_at, id],
        )?;
        Ok(())
    }

    pub fn revoke_entitlements_for_device(
        &self,
        conn: &Connection,
        device_id: &str,
        revoked_at: &str,
    ) -> Result<usize, DeviceAuthError> {
        let rows = conn.execute(
            "UPDATE device_access_entitlements
             SET state = 'REVOKED', revoked_at = ?1, updated_at = ?1
             WHERE device_id = ?2 AND state = 'ACTIVE'",
            params![revoked_at, device_id],
        )?;
        Ok(rows)
    }

    fn map_entitlement(row: &rusqlite::Row<'_>) -> rusqlite::Result<DeviceAccessEntitlement> {
        let state_str: String = row.get(3)?;
        let source_str: String = row.get(4)?;

        let state = DeviceEntitlementState::from_str(&state_str)
            .unwrap_or(DeviceEntitlementState::Active);
        let source = DeviceEntitlementSource::from_str(&source_str)
            .unwrap_or(DeviceEntitlementSource::DeviceAuthorization);

        Ok(DeviceAccessEntitlement {
            id: row.get(0)?,
            merchant_account_id: row.get(1)?,
            device_id: row.get(2)?,
            state,
            source,
            issued_at: row.get(5)?,
            expires_at: row.get(6)?,
            revoked_at: row.get(7)?,
            created_at: row.get(8)?,
            updated_at: row.get(9)?,
        })
    }

    // ============================================================================================
    // 3. DEVICE & SESSION HELPERS
    // ============================================================================================

    pub fn list_devices_with_entitlements_for_account(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
    ) -> Result<Vec<DeviceWithEntitlementDto>, DeviceAuthError> {
        let mut stmt = conn.prepare(
            "SELECT d.id, d.merchant_account_id, d.device_type, d.device_name, d.status,
                    d.registered_at, d.last_seen_at,
                    COALESCE(e.state, 'ACTIVE') AS ent_state,
                    COALESCE(e.source, 'DEVICE_AUTHORIZATION') AS ent_source
             FROM devices d
             LEFT JOIN device_access_entitlements e ON d.id = e.device_id
             WHERE d.merchant_account_id = ?1
             ORDER BY d.registered_at DESC",
        )?;
        let rows = stmt.query_map(params![merchant_account_id], |row| {
            let dev_type_str: String = row.get(2)?;
            let status_str: String = row.get(4)?;
            let ent_state_str: String = row.get(7)?;
            let ent_source_str: String = row.get(8)?;

            let device_type = DeviceType::from_str(&dev_type_str).unwrap_or(DeviceType::Desktop);
            let status = DeviceStatus::from_str(&status_str).unwrap_or(DeviceStatus::Active);
            let entitlement_state = DeviceEntitlementState::from_str(&ent_state_str).unwrap_or(DeviceEntitlementState::Active);
            let entitlement_source = DeviceEntitlementSource::from_str(&ent_source_str).unwrap_or(DeviceEntitlementSource::DeviceAuthorization);

            Ok(DeviceWithEntitlementDto {
                id: row.get(0)?,
                merchant_account_id: row.get(1)?,
                device_type,
                device_name: row.get(3)?,
                status,
                registered_at: row.get(5)?,
                last_seen_at: row.get(6)?,
                entitlement_state,
                entitlement_source,
            })
        })?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn revoke_device(&self, conn: &Connection, device_id: &str) -> Result<(), DeviceAuthError> {
        conn.execute(
            "UPDATE devices SET status = 'REVOKED' WHERE id = ?1",
            params![device_id],
        )?;
        Ok(())
    }

    pub fn revoke_sessions_for_device(&self, conn: &Connection, device_id: &str) -> Result<usize, DeviceAuthError> {
        let count = conn.execute(
            "UPDATE auth_sessions SET status = 'REVOKED' WHERE device_id = ?1 AND status = 'ACTIVE'",
            params![device_id],
        )?;
        Ok(count)
    }

    pub fn merchant_account_exists_and_active(&self, conn: &Connection, account_id: &str) -> Result<bool, DeviceAuthError> {
        let mut stmt = conn.prepare("SELECT status FROM merchant_accounts WHERE id = ?1")?;
        let mut rows = stmt.query(params![account_id])?;
        if let Some(row) = rows.next()? {
            let status: String = row.get(0)?;
            Ok(status == "ACTIVE")
        } else {
            Ok(false)
        }
    }

    pub fn user_exists(&self, conn: &Connection, user_id: &str) -> Result<bool, DeviceAuthError> {
        let mut stmt = conn.prepare("SELECT COUNT(*) FROM users WHERE id = ?1")?;
        let count: i64 = stmt.query_row(params![user_id], |row| row.get(0))?;
        Ok(count > 0)
    }
}
