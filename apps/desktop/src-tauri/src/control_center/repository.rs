use crate::cloud::crypto;
use crate::cloud::models::*;
use crate::cloud::repository::CloudRepository;
use crate::control_center::error::ControlCenterError;
use crate::control_center::models::*;
use crate::control_center::service::ControlCenterService;
use rusqlite::{params, Connection, OptionalExtension};

#[derive(Default, Clone)]
pub struct ControlCenterRepository {
    cloud_repo: CloudRepository,
}

impl ControlCenterRepository {
    pub fn new() -> Self {
        Self {
            cloud_repo: CloudRepository::new(),
        }
    }

    // ============================================================================================
    // 1. PLATFORM ADMIN CRUD
    // ============================================================================================

    pub fn create_platform_admin(
        &self,
        conn: &Connection,
        admin: &PlatformAdmin,
    ) -> Result<(), ControlCenterError> {
        conn.execute(
            "INSERT INTO platform_admins (id, username, password_hash, full_name, role, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                admin.id,
                admin.username,
                admin.password_hash,
                admin.full_name,
                admin.role.as_str(),
                admin.status.as_str(),
                admin.created_at,
                admin.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_platform_admin_by_id(
        &self,
        conn: &Connection,
        id: &str,
    ) -> Result<Option<PlatformAdmin>, ControlCenterError> {
        let mut stmt = conn.prepare(
            "SELECT id, username, password_hash, full_name, role, status, created_at, updated_at
             FROM platform_admins WHERE id = ?1",
        )?;

        let mut rows = stmt.query(params![id])?;
        if let Some(row) = rows.next()? {
            let role_str: String = row.get(4)?;
            let status_str: String = row.get(5)?;
            let role =
                PlatformAdminRole::from_str(&role_str).unwrap_or(PlatformAdminRole::PlatformAdmin);
            let status =
                PlatformAdminStatus::from_str(&status_str).unwrap_or(PlatformAdminStatus::Active);

            Ok(Some(PlatformAdmin {
                id: row.get(0)?,
                username: row.get(1)?,
                password_hash: row.get(2)?,
                full_name: row.get(3)?,
                role,
                status,
                created_at: row.get(6)?,
                updated_at: row.get(7)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn get_platform_admin_by_username(
        &self,
        conn: &Connection,
        username: &str,
    ) -> Result<Option<PlatformAdmin>, ControlCenterError> {
        let mut stmt = conn.prepare(
            "SELECT id, username, password_hash, full_name, role, status, created_at, updated_at
             FROM platform_admins WHERE username = ?1",
        )?;

        let mut rows = stmt.query(params![username])?;
        if let Some(row) = rows.next()? {
            let role_str: String = row.get(4)?;
            let status_str: String = row.get(5)?;
            let role =
                PlatformAdminRole::from_str(&role_str).unwrap_or(PlatformAdminRole::PlatformAdmin);
            let status =
                PlatformAdminStatus::from_str(&status_str).unwrap_or(PlatformAdminStatus::Active);

            Ok(Some(PlatformAdmin {
                id: row.get(0)?,
                username: row.get(1)?,
                password_hash: row.get(2)?,
                full_name: row.get(3)?,
                role,
                status,
                created_at: row.get(6)?,
                updated_at: row.get(7)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn count_platform_admins(&self, conn: &Connection) -> Result<usize, ControlCenterError> {
        let count: i64 =
            conn.query_row("SELECT COUNT(*) FROM platform_admins", [], |r| r.get(0))?;
        Ok(count as usize)
    }

    // ============================================================================================
    // 1B. PLATFORM ADMIN EMERGENCY RECOVERY CODES
    // ============================================================================================

    pub fn insert_recovery_codes(
        &self,
        conn: &Connection,
        admin_id: &str,
        code_hashes: &[String],
    ) -> Result<(), ControlCenterError> {
        for hash in code_hashes {
            let id = crypto::generate_entity_id("rc");
            let now = crypto::now_iso();
            conn.execute(
                "INSERT INTO platform_admin_recovery_codes (id, admin_id, code_hash, is_used, used_at, created_at)
                 VALUES (?1, ?2, ?3, 0, NULL, ?4)",
                params![id, admin_id, hash, now],
            )?;
        }
        Ok(())
    }

    pub fn get_recovery_codes_by_admin(
        &self,
        conn: &Connection,
        admin_id: &str,
    ) -> Result<Vec<PlatformAdminRecoveryCode>, ControlCenterError> {
        let mut stmt = conn.prepare(
            "SELECT id, admin_id, code_hash, is_used, used_at, created_at
             FROM platform_admin_recovery_codes
             WHERE admin_id = ?1
             ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map(params![admin_id], |row| {
            let is_used_int: i64 = row.get(3)?;
            Ok(PlatformAdminRecoveryCode {
                id: row.get(0)?,
                admin_id: row.get(1)?,
                code_hash: row.get(2)?,
                is_used: is_used_int != 0,
                used_at: row.get(4)?,
                created_at: row.get(5)?,
            })
        })?;
        let mut list = Vec::new();
        for item in rows {
            list.push(item?);
        }
        Ok(list)
    }

    pub fn consume_recovery_code(
        &self,
        conn: &Connection,
        admin_id: &str,
        code_hash: &str,
    ) -> Result<Option<String>, ControlCenterError> {
        let mut stmt = conn.prepare(
            "SELECT id FROM platform_admin_recovery_codes
             WHERE admin_id = ?1 AND code_hash = ?2 AND is_used = 0",
        )?;
        let code_id: Option<String> = stmt
            .query_row(params![admin_id, code_hash], |r| r.get(0))
            .optional()?;
        drop(stmt);

        if let Some(id) = code_id {
            let now = crypto::now_iso();
            let affected = conn.execute(
                "UPDATE platform_admin_recovery_codes
                 SET is_used = 1, used_at = ?1
                 WHERE id = ?2 AND is_used = 0",
                params![now, id],
            )?;
            if affected > 0 {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }

    pub fn count_available_recovery_codes(
        &self,
        conn: &Connection,
        admin_id: &str,
    ) -> Result<usize, ControlCenterError> {
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM platform_admin_recovery_codes WHERE admin_id = ?1 AND is_used = 0",
            params![admin_id],
            |r| r.get(0),
        )?;
        Ok(count as usize)
    }

    // ============================================================================================
    // 2. PLATFORM ADMIN SESSIONS
    // ============================================================================================

    pub fn create_admin_session(
        &self,
        conn: &Connection,
        session: &PlatformAdminSession,
    ) -> Result<(), ControlCenterError> {
        conn.execute(
            "INSERT INTO platform_admin_sessions (id, admin_id, session_token_hash, role, status, expires_at, revoked_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                session.id,
                session.admin_id,
                session.session_token_hash,
                session.role.as_str(),
                session.status.as_str(),
                session.expires_at,
                session.revoked_at,
                session.created_at,
                session.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_admin_session_by_token_hash(
        &self,
        conn: &Connection,
        token_hash: &str,
    ) -> Result<Option<PlatformAdminSession>, ControlCenterError> {
        let mut stmt = conn.prepare(
            "SELECT id, admin_id, session_token_hash, role, status, expires_at, revoked_at, created_at, updated_at
             FROM platform_admin_sessions WHERE session_token_hash = ?1",
        )?;

        let mut rows = stmt.query(params![token_hash])?;
        if let Some(row) = rows.next()? {
            let role_str: String = row.get(3)?;
            let status_str: String = row.get(4)?;
            let role =
                PlatformAdminRole::from_str(&role_str).unwrap_or(PlatformAdminRole::PlatformAdmin);
            let status = PlatformAdminSessionStatus::from_str(&status_str)
                .unwrap_or(PlatformAdminSessionStatus::Active);

            Ok(Some(PlatformAdminSession {
                id: row.get(0)?,
                admin_id: row.get(1)?,
                session_token_hash: row.get(2)?,
                role,
                status,
                expires_at: row.get(5)?,
                revoked_at: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn revoke_admin_session(
        &self,
        conn: &Connection,
        session_id: &str,
        admin_id: &str,
        revoked_at: &str,
        updated_at: &str,
    ) -> Result<bool, ControlCenterError> {
        let count = conn.execute(
            "UPDATE platform_admin_sessions
             SET status = 'REVOKED', revoked_at = ?1, updated_at = ?2
             WHERE id = ?3 AND admin_id = ?4 AND status = 'ACTIVE'",
            params![revoked_at, updated_at, session_id, admin_id],
        )?;
        Ok(count == 1)
    }

    pub fn revoke_all_sessions_for_admin(
        &self,
        conn: &Connection,
        admin_id: &str,
    ) -> Result<usize, ControlCenterError> {
        let now = crypto::now_iso();
        let count = conn.execute(
            "UPDATE platform_admin_sessions SET status = 'REVOKED', revoked_at = ?1, updated_at = ?1 WHERE admin_id = ?2 AND status = 'ACTIVE'",
            params![now, admin_id],
        )?;
        Ok(count)
    }

    pub fn list_active_sessions_for_admin(
        &self,
        conn: &Connection,
        admin_id: &str,
    ) -> Result<Vec<PlatformAdminSession>, ControlCenterError> {
        let mut stmt = conn.prepare(
            "SELECT id, admin_id, session_token_hash, role, status, expires_at, revoked_at, created_at, updated_at
             FROM platform_admin_sessions
             WHERE admin_id = ?1 AND status = 'ACTIVE'
             ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map(params![admin_id], |row| {
            let role_str: String = row.get(3)?;
            let status_str: String = row.get(4)?;
            let role =
                PlatformAdminRole::from_str(&role_str).unwrap_or(PlatformAdminRole::PlatformAdmin);
            let status = PlatformAdminSessionStatus::from_str(&status_str)
                .unwrap_or(PlatformAdminSessionStatus::Active);
            Ok(PlatformAdminSession {
                id: row.get(0)?,
                admin_id: row.get(1)?,
                session_token_hash: row.get(2)?,
                role,
                status,
                expires_at: row.get(5)?,
                revoked_at: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            })
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn update_admin_password_hash(
        &self,
        conn: &Connection,
        admin_id: &str,
        password_hash: &str,
    ) -> Result<(), ControlCenterError> {
        let now = crypto::now_iso();
        conn.execute(
            "UPDATE platform_admins SET password_hash = ?1, updated_at = ?2 WHERE id = ?3",
            params![password_hash, now, admin_id],
        )?;
        Ok(())
    }

    // ============================================================================================
    // 2B. PASSKEYS (WEBAUTHN)
    // ============================================================================================

    pub fn create_passkey(
        &self,
        conn: &Connection,
        passkey: &PlatformAdminPasskey,
    ) -> Result<(), ControlCenterError> {
        conn.execute(
            "INSERT INTO platform_admin_passkeys (id, admin_id, credential_id, public_key, algorithm, sign_count, device_name, created_at, last_used_at, is_revoked, revoked_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                passkey.id,
                passkey.admin_id,
                passkey.credential_id,
                passkey.public_key,
                passkey.algorithm,
                passkey.sign_count,
                passkey.device_name,
                passkey.created_at,
                passkey.last_used_at,
                if passkey.is_revoked { 1 } else { 0 },
                passkey.revoked_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_passkey_by_id(
        &self,
        conn: &Connection,
        id: &str,
    ) -> Result<Option<PlatformAdminPasskey>, ControlCenterError> {
        let mut stmt = conn.prepare(
            "SELECT id, admin_id, credential_id, public_key, algorithm, sign_count, device_name, created_at, last_used_at, is_revoked, revoked_at
             FROM platform_admin_passkeys WHERE id = ?1",
        )?;
        let res = stmt
            .query_row(params![id], |row| {
                let is_revoked_int: i64 = row.get(9)?;
                Ok(PlatformAdminPasskey {
                    id: row.get(0)?,
                    admin_id: row.get(1)?,
                    credential_id: row.get(2)?,
                    public_key: row.get(3)?,
                    algorithm: row.get(4)?,
                    sign_count: row.get(5)?,
                    device_name: row.get(6)?,
                    created_at: row.get(7)?,
                    last_used_at: row.get(8)?,
                    is_revoked: is_revoked_int != 0,
                    revoked_at: row.get(10)?,
                })
            })
            .optional()?;
        Ok(res)
    }

    pub fn get_passkey_by_credential_id(
        &self,
        conn: &Connection,
        credential_id: &str,
    ) -> Result<Option<PlatformAdminPasskey>, ControlCenterError> {
        let mut stmt = conn.prepare(
            "SELECT id, admin_id, credential_id, public_key, algorithm, sign_count, device_name, created_at, last_used_at, is_revoked, revoked_at
             FROM platform_admin_passkeys WHERE credential_id = ?1",
        )?;
        let res = stmt
            .query_row(params![credential_id], |row| {
                let is_revoked_int: i64 = row.get(9)?;
                Ok(PlatformAdminPasskey {
                    id: row.get(0)?,
                    admin_id: row.get(1)?,
                    credential_id: row.get(2)?,
                    public_key: row.get(3)?,
                    algorithm: row.get(4)?,
                    sign_count: row.get(5)?,
                    device_name: row.get(6)?,
                    created_at: row.get(7)?,
                    last_used_at: row.get(8)?,
                    is_revoked: is_revoked_int != 0,
                    revoked_at: row.get(10)?,
                })
            })
            .optional()?;
        Ok(res)
    }

    pub fn list_passkeys_by_admin_id(
        &self,
        conn: &Connection,
        admin_id: &str,
    ) -> Result<Vec<PlatformAdminPasskey>, ControlCenterError> {
        let mut stmt = conn.prepare(
            "SELECT id, admin_id, credential_id, public_key, algorithm, sign_count, device_name, created_at, last_used_at, is_revoked, revoked_at
             FROM platform_admin_passkeys WHERE admin_id = ?1 ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map(params![admin_id], |row| {
            let is_revoked_int: i64 = row.get(9)?;
            Ok(PlatformAdminPasskey {
                id: row.get(0)?,
                admin_id: row.get(1)?,
                credential_id: row.get(2)?,
                public_key: row.get(3)?,
                algorithm: row.get(4)?,
                sign_count: row.get(5)?,
                device_name: row.get(6)?,
                created_at: row.get(7)?,
                last_used_at: row.get(8)?,
                is_revoked: is_revoked_int != 0,
                revoked_at: row.get(10)?,
            })
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn list_active_passkeys_by_admin_id(
        &self,
        conn: &Connection,
        admin_id: &str,
    ) -> Result<Vec<PlatformAdminPasskey>, ControlCenterError> {
        let mut stmt = conn.prepare(
            "SELECT id, admin_id, credential_id, public_key, algorithm, sign_count, device_name, created_at, last_used_at, is_revoked, revoked_at
             FROM platform_admin_passkeys WHERE admin_id = ?1 AND is_revoked = 0 ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map(params![admin_id], |row| {
            let is_revoked_int: i64 = row.get(9)?;
            Ok(PlatformAdminPasskey {
                id: row.get(0)?,
                admin_id: row.get(1)?,
                credential_id: row.get(2)?,
                public_key: row.get(3)?,
                algorithm: row.get(4)?,
                sign_count: row.get(5)?,
                device_name: row.get(6)?,
                created_at: row.get(7)?,
                last_used_at: row.get(8)?,
                is_revoked: is_revoked_int != 0,
                revoked_at: row.get(10)?,
            })
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn revoke_all_passkeys_for_admin(
        &self,
        conn: &Connection,
        admin_id: &str,
        revoked_at: &str,
    ) -> Result<usize, ControlCenterError> {
        let count = conn.execute(
            "UPDATE platform_admin_passkeys
             SET is_revoked = 1, revoked_at = ?1
             WHERE admin_id = ?2 AND is_revoked = 0",
            params![revoked_at, admin_id],
        )?;
        Ok(count)
    }

    /// Atomically updates a passkey's signature counter and `last_used_at` timestamp.
    ///
    /// Enforces monotonic counter persistence at the SQLite layer (AUD-H4):
    /// - When `sign_count == 0`, updates `last_used_at` ONLY if the stored `sign_count` is also `0`
    ///   (never resets a positive stored counter back to `0`).
    /// - When `sign_count > 0`, updates `sign_count` ONLY if `sign_count < new_sign_count`.
    /// Returns `Ok(true)` iff exactly one row was updated.
    pub fn update_passkey_sign_count(
        &self,
        conn: &Connection,
        id: &str,
        sign_count: u32,
        last_used_at: &str,
    ) -> Result<bool, ControlCenterError> {
        let affected = if sign_count == 0 {
            conn.execute(
                "UPDATE platform_admin_passkeys
                 SET last_used_at = ?1
                 WHERE id = ?2 AND sign_count = 0",
                params![last_used_at, id],
            )?
        } else {
            conn.execute(
                "UPDATE platform_admin_passkeys
                 SET sign_count = ?1, last_used_at = ?2
                 WHERE id = ?3 AND sign_count < ?1",
                params![sign_count, last_used_at, id],
            )?
        };
        Ok(affected == 1)
    }

    pub fn delete_passkey(&self, conn: &Connection, id: &str) -> Result<bool, ControlCenterError> {
        let count = conn.execute(
            "DELETE FROM platform_admin_passkeys WHERE id = ?1",
            params![id],
        )?;
        Ok(count > 0)
    }

    /// Atomically deletes a passkey ONLY if it belongs to `admin_id` AND removing it will leave
    /// at least one other active confirmed MFA factor (another passkey or a confirmed TOTP).
    /// Enforces the mandatory-MFA minimum-factor invariant at the SQLite layer (AUD-H2).
    pub fn delete_passkey_preserving_mfa(
        &self,
        conn: &Connection,
        id: &str,
        admin_id: &str,
    ) -> Result<bool, ControlCenterError> {
        let count = conn.execute(
            "DELETE FROM platform_admin_passkeys
             WHERE id = ?1
               AND admin_id = ?2
               AND (
                 (SELECT COUNT(*) FROM platform_admin_passkeys WHERE admin_id = ?2 AND is_revoked = 0) > 1
                 OR EXISTS (
                   SELECT 1 FROM platform_admin_totp
                   WHERE admin_id = ?2 AND is_confirmed = 1 AND is_revoked = 0
                 )
               )",
            params![id, admin_id],
        )?;
        Ok(count == 1)
    }

    // ============================================================================================
    // 2C. TOTP CONFIGURATION
    // ============================================================================================

    pub fn upsert_totp(
        &self,
        conn: &Connection,
        totp: &PlatformAdminTotp,
    ) -> Result<(), ControlCenterError> {
        conn.execute(
            "INSERT INTO platform_admin_totp (id, admin_id, secret_encrypted, algorithm, digits, period, is_confirmed, last_used_timestep, created_at, updated_at, is_revoked, revoked_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(admin_id) DO UPDATE SET
                secret_encrypted = excluded.secret_encrypted,
                algorithm = excluded.algorithm,
                digits = excluded.digits,
                period = excluded.period,
                is_confirmed = excluded.is_confirmed,
                last_used_timestep = excluded.last_used_timestep,
                updated_at = excluded.updated_at,
                is_revoked = excluded.is_revoked,
                revoked_at = excluded.revoked_at",
            params![
                totp.id,
                totp.admin_id,
                totp.secret_encrypted,
                totp.algorithm,
                totp.digits,
                totp.period,
                if totp.is_confirmed { 1 } else { 0 },
                totp.last_used_timestep as i64,
                totp.created_at,
                totp.updated_at,
                if totp.is_revoked { 1 } else { 0 },
                totp.revoked_at,
            ],
        )?;
        Ok(())
    }

    /// Atomically upserts a pending TOTP secret ONLY if doing so will NOT overwrite a sole
    /// confirmed TOTP factor (i.e., either no row exists, existing TOTP is unconfirmed, or at
    /// least one passkey is registered for `admin_id`). Returns `Ok(true)` iff 1 row was written.
    pub fn upsert_totp_preserving_mfa(
        &self,
        conn: &Connection,
        totp: &PlatformAdminTotp,
    ) -> Result<bool, ControlCenterError> {
        let affected = conn.execute(
            "INSERT INTO platform_admin_totp (id, admin_id, secret_encrypted, algorithm, digits, period, is_confirmed, last_used_timestep, created_at, updated_at, is_revoked, revoked_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(admin_id) DO UPDATE SET
                secret_encrypted = excluded.secret_encrypted,
                algorithm = excluded.algorithm,
                digits = excluded.digits,
                period = excluded.period,
                is_confirmed = excluded.is_confirmed,
                last_used_timestep = excluded.last_used_timestep,
                updated_at = excluded.updated_at,
                is_revoked = excluded.is_revoked,
                revoked_at = excluded.revoked_at
             WHERE platform_admin_totp.is_confirmed = 0
                OR (SELECT COUNT(*) FROM platform_admin_passkeys WHERE admin_id = excluded.admin_id AND is_revoked = 0) > 0",
            params![
                totp.id,
                totp.admin_id,
                totp.secret_encrypted,
                totp.algorithm,
                totp.digits,
                totp.period,
                if totp.is_confirmed { 1 } else { 0 },
                totp.last_used_timestep as i64,
                totp.created_at,
                totp.updated_at,
                if totp.is_revoked { 1 } else { 0 },
                totp.revoked_at,
            ],
        )?;
        Ok(affected == 1)
    }

    /// Atomically upserts an initial CLI pending TOTP secret ONLY if the administrator has zero
    /// active confirmed MFA factors (no passkeys and no confirmed TOTP). Returns `Ok(true)` iff
    /// 1 row was written.
    pub fn upsert_totp_if_no_active_mfa(
        &self,
        conn: &Connection,
        totp: &PlatformAdminTotp,
    ) -> Result<bool, ControlCenterError> {
        let affected = conn.execute(
            "INSERT INTO platform_admin_totp (id, admin_id, secret_encrypted, algorithm, digits, period, is_confirmed, last_used_timestep, created_at, updated_at, is_revoked, revoked_at)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12
             WHERE (SELECT COUNT(*) FROM platform_admin_passkeys WHERE admin_id = ?2 AND is_revoked = 0) = 0
               AND NOT EXISTS (
                 SELECT 1 FROM platform_admin_totp WHERE admin_id = ?2 AND is_confirmed = 1 AND is_revoked = 0
               )
             ON CONFLICT(admin_id) DO UPDATE SET
                secret_encrypted = excluded.secret_encrypted,
                algorithm = excluded.algorithm,
                digits = excluded.digits,
                period = excluded.period,
                is_confirmed = excluded.is_confirmed,
                last_used_timestep = excluded.last_used_timestep,
                updated_at = excluded.updated_at,
                is_revoked = excluded.is_revoked,
                revoked_at = excluded.revoked_at
             WHERE platform_admin_totp.is_confirmed = 0
               AND (SELECT COUNT(*) FROM platform_admin_passkeys WHERE admin_id = excluded.admin_id AND is_revoked = 0) = 0",
            params![
                totp.id,
                totp.admin_id,
                totp.secret_encrypted,
                totp.algorithm,
                totp.digits,
                totp.period,
                if totp.is_confirmed { 1 } else { 0 },
                totp.last_used_timestep as i64,
                totp.created_at,
                totp.updated_at,
                if totp.is_revoked { 1 } else { 0 },
                totp.revoked_at,
            ],
        )?;
        Ok(affected == 1)
    }

    pub fn get_totp_by_admin_id(
        &self,
        conn: &Connection,
        admin_id: &str,
    ) -> Result<Option<PlatformAdminTotp>, ControlCenterError> {
        let mut stmt = conn.prepare(
            "SELECT id, admin_id, secret_encrypted, algorithm, digits, period, is_confirmed, last_used_timestep, created_at, updated_at, is_revoked, revoked_at
             FROM platform_admin_totp WHERE admin_id = ?1",
        )?;
        let res = stmt
            .query_row(params![admin_id], |row| {
                let is_confirmed_int: i64 = row.get(6)?;
                let last_used: i64 = row.get(7)?;
                let is_revoked_int: i64 = row.get(10)?;
                Ok(PlatformAdminTotp {
                    id: row.get(0)?,
                    admin_id: row.get(1)?,
                    secret_encrypted: row.get(2)?,
                    algorithm: row.get(3)?,
                    digits: row.get(4)?,
                    period: row.get(5)?,
                    is_confirmed: is_confirmed_int != 0,
                    last_used_timestep: last_used as u64,
                    created_at: row.get(8)?,
                    updated_at: row.get(9)?,
                    is_revoked: is_revoked_int != 0,
                    revoked_at: row.get(11)?,
                })
            })
            .optional()?;
        Ok(res)
    }

    pub fn confirm_totp(
        &self,
        conn: &Connection,
        admin_id: &str,
        updated_at: &str,
    ) -> Result<(), ControlCenterError> {
        conn.execute(
            "UPDATE platform_admin_totp SET is_confirmed = 1, updated_at = ?1 WHERE admin_id = ?2",
            params![updated_at, admin_id],
        )?;
        Ok(())
    }

    /// Atomically confirms a TOTP enrollment and advances `last_used_timestep` in a single
    /// conditional SQL statement bound to the exact verified `secret_encrypted`, non-revoked
    /// state (`is_revoked = 0`), and strictly monotonic `last_used_timestep < timestep` (AUD-H2 / AUD-M1).
    pub fn confirm_totp_and_advance_timestep(
        &self,
        conn: &Connection,
        admin_id: &str,
        secret_encrypted: &str,
        timestep: u64,
        require_unconfirmed: bool,
        updated_at: &str,
    ) -> Result<bool, ControlCenterError> {
        let affected = if require_unconfirmed {
            conn.execute(
                "UPDATE platform_admin_totp
                 SET is_confirmed = 1, last_used_timestep = ?1, updated_at = ?2
                 WHERE admin_id = ?3
                   AND secret_encrypted = ?4
                   AND is_revoked = 0
                   AND is_confirmed = 0
                   AND last_used_timestep < ?1",
                params![timestep as i64, updated_at, admin_id, secret_encrypted],
            )?
        } else {
            conn.execute(
                "UPDATE platform_admin_totp
                 SET is_confirmed = 1, last_used_timestep = ?1, updated_at = ?2
                 WHERE admin_id = ?3
                   AND secret_encrypted = ?4
                   AND is_revoked = 0
                   AND last_used_timestep < ?1",
                params![timestep as i64, updated_at, admin_id, secret_encrypted],
            )?
        };
        Ok(affected == 1)
    }

    /// Atomically advances a confirmed TOTP factor's `last_used_timestep` strictly monotonically.
    /// Returns `Ok(true)` iff the row existed and `last_used_timestep < timestep` held at update
    /// time, preventing concurrent TOTP replay across independent connections (AUD-H2).
    pub fn update_totp_last_used_timestep(
        &self,
        conn: &Connection,
        admin_id: &str,
        timestep: u64,
        updated_at: &str,
    ) -> Result<bool, ControlCenterError> {
        let affected = conn.execute(
            "UPDATE platform_admin_totp
             SET last_used_timestep = ?1, updated_at = ?2
             WHERE admin_id = ?3 AND last_used_timestep < ?1 AND is_confirmed = 1 AND is_revoked = 0",
            params![timestep as i64, updated_at, admin_id],
        )?;
        Ok(affected == 1)
    }

    pub fn delete_totp(&self, conn: &Connection, admin_id: &str) -> Result<bool, ControlCenterError> {
        let count = conn.execute(
            "DELETE FROM platform_admin_totp WHERE admin_id = ?1",
            params![admin_id],
        )?;
        Ok(count > 0)
    }

    /// Atomically deletes a TOTP row ONLY if it is unconfirmed (`is_confirmed = 0`) OR at least
    /// one passkey remains registered for `admin_id` (AUD-H2).
    pub fn delete_totp_preserving_mfa(
        &self,
        conn: &Connection,
        admin_id: &str,
    ) -> Result<bool, ControlCenterError> {
        let count = conn.execute(
            "DELETE FROM platform_admin_totp
             WHERE admin_id = ?1
               AND (
                 is_confirmed = 0
                 OR (SELECT COUNT(*) FROM platform_admin_passkeys WHERE admin_id = ?1 AND is_revoked = 0) > 0
               )",
            params![admin_id],
        )?;
        Ok(count == 1)
    }

    pub fn revoke_totp_for_admin(
        &self,
        conn: &Connection,
        admin_id: &str,
        revoked_at: &str,
    ) -> Result<bool, ControlCenterError> {
        let count = conn.execute(
            "UPDATE platform_admin_totp
             SET is_confirmed = 0, is_revoked = 1, revoked_at = ?1
             WHERE admin_id = ?2 AND (is_confirmed = 1 OR is_revoked = 0)",
            params![revoked_at, admin_id],
        )?;
        Ok(count > 0)
    }

    // ============================================================================================
    // 2C.1. PENDING RECOVERY TOTP ENROLLMENT (AUD-M1-B)
    // ============================================================================================

    pub fn upsert_pending_totp(
        &self,
        conn: &Connection,
        pending: &PlatformAdminPendingTotp,
    ) -> Result<(), ControlCenterError> {
        conn.execute(
            "INSERT INTO platform_admin_pending_totp (id, admin_id, recovery_mfa_token_hash, secret_encrypted, algorithm, digits, period, created_at, expires_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(admin_id) DO UPDATE SET
                recovery_mfa_token_hash = excluded.recovery_mfa_token_hash,
                secret_encrypted = excluded.secret_encrypted,
                algorithm = excluded.algorithm,
                digits = excluded.digits,
                period = excluded.period,
                created_at = excluded.created_at,
                expires_at = excluded.expires_at",
            params![
                pending.id,
                pending.admin_id,
                pending.recovery_mfa_token_hash,
                pending.secret_encrypted,
                pending.algorithm,
                pending.digits,
                pending.period,
                pending.created_at,
                pending.expires_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_pending_totp_by_admin_id(
        &self,
        conn: &Connection,
        admin_id: &str,
    ) -> Result<Option<PlatformAdminPendingTotp>, ControlCenterError> {
        let mut stmt = conn.prepare(
            "SELECT id, admin_id, recovery_mfa_token_hash, secret_encrypted, algorithm, digits, period, created_at, expires_at
             FROM platform_admin_pending_totp WHERE admin_id = ?1",
        )?;
        let res = stmt
            .query_row(params![admin_id], |row| {
                Ok(PlatformAdminPendingTotp {
                    id: row.get(0)?,
                    admin_id: row.get(1)?,
                    recovery_mfa_token_hash: row.get(2)?,
                    secret_encrypted: row.get(3)?,
                    algorithm: row.get(4)?,
                    digits: row.get(5)?,
                    period: row.get(6)?,
                    created_at: row.get(7)?,
                    expires_at: row.get(8)?,
                })
            })
            .optional()?;
        Ok(res)
    }

    pub fn delete_pending_totp_by_admin_id(
        &self,
        conn: &Connection,
        admin_id: &str,
    ) -> Result<usize, ControlCenterError> {
        let count = conn.execute(
            "DELETE FROM platform_admin_pending_totp WHERE admin_id = ?1",
            params![admin_id],
        )?;
        Ok(count)
    }

    pub fn activate_pending_totp(
        &self,
        conn: &Connection,
        totp_id: &str,
        admin_id: &str,
        secret_encrypted: &str,
        algorithm: &str,
        digits: u32,
        period: u32,
        timestep: u64,
        now: &str,
    ) -> Result<bool, ControlCenterError> {
        let count = conn.execute(
            "INSERT INTO platform_admin_totp (id, admin_id, secret_encrypted, algorithm, digits, period, is_confirmed, last_used_timestep, created_at, updated_at, is_revoked, revoked_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?8, ?8, 0, NULL)
             ON CONFLICT(admin_id) DO UPDATE SET
                secret_encrypted = excluded.secret_encrypted,
                algorithm = excluded.algorithm,
                digits = excluded.digits,
                period = excluded.period,
                is_confirmed = 1,
                is_revoked = 0,
                revoked_at = NULL,
                last_used_timestep = excluded.last_used_timestep,
                updated_at = excluded.updated_at",
            params![
                totp_id,
                admin_id,
                secret_encrypted,
                algorithm,
                digits,
                period,
                timestep as i64,
                now,
            ],
        )?;
        Ok(count == 1)
    }

    // ============================================================================================
    // 2D. AUTH CHALLENGES
    // ============================================================================================

    pub fn create_auth_challenge(
        &self,
        conn: &Connection,
        challenge: &PlatformAdminAuthChallenge,
    ) -> Result<(), ControlCenterError> {
        conn.execute(
            "INSERT INTO platform_admin_auth_challenges (id, admin_id, challenge_token, challenge_type, rp_id, origin, expires_at, is_used, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                challenge.id,
                challenge.admin_id,
                challenge.challenge_token,
                challenge.challenge_type,
                challenge.rp_id,
                challenge.origin,
                challenge.expires_at,
                if challenge.is_used { 1 } else { 0 },
                challenge.created_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_auth_challenge_by_token(
        &self,
        conn: &Connection,
        token: &str,
    ) -> Result<Option<PlatformAdminAuthChallenge>, ControlCenterError> {
        let mut stmt = conn.prepare(
            "SELECT id, admin_id, challenge_token, challenge_type, rp_id, origin, expires_at, is_used, created_at
             FROM platform_admin_auth_challenges WHERE challenge_token = ?1",
        )?;
        let res = stmt
            .query_row(params![token], |row| {
                let is_used_int: i64 = row.get(7)?;
                Ok(PlatformAdminAuthChallenge {
                    id: row.get(0)?,
                    admin_id: row.get(1)?,
                    challenge_token: row.get(2)?,
                    challenge_type: row.get(3)?,
                    rp_id: row.get(4)?,
                    origin: row.get(5)?,
                    expires_at: row.get(6)?,
                    is_used: is_used_int != 0,
                    created_at: row.get(8)?,
                })
            })
            .optional()?;
        Ok(res)
    }

    pub fn consume_auth_challenge(
        &self,
        conn: &Connection,
        token: &str,
    ) -> Result<bool, ControlCenterError> {
        let count = conn.execute(
            "UPDATE platform_admin_auth_challenges SET is_used = 1 WHERE challenge_token = ?1 AND is_used = 0",
            params![token],
        )?;
        Ok(count > 0)
    }

    /// Atomically consumes a challenge strictly scoped by `challenge_type` and `admin_id`
    /// where `is_used = 0` (AUD-H2). Returns `Ok(true)` iff exactly one row was consumed.
    pub fn consume_auth_challenge_scoped(
        &self,
        conn: &Connection,
        token: &str,
        challenge_type: &str,
        admin_id: &str,
    ) -> Result<bool, ControlCenterError> {
        let count = conn.execute(
            "UPDATE platform_admin_auth_challenges
             SET is_used = 1
             WHERE challenge_token = ?1
               AND challenge_type = ?2
               AND admin_id = ?3
               AND is_used = 0",
            params![token, challenge_type, admin_id],
        )?;
        Ok(count == 1)
    }

    /// Atomically invalidates ALL outstanding authentication challenges for an administrator (AUD-M1-A).
    /// Prevents pre-authentication login tokens (PRE_AUTH_LOGIN), WebAuthn challenges, and older recovery
    /// tokens issued prior to recovery from being consumed to establish an authenticated session.
    pub fn invalidate_auth_challenges_for_admin(
        &self,
        conn: &Connection,
        admin_id: &str,
    ) -> Result<usize, ControlCenterError> {
        let count = conn.execute(
            "UPDATE platform_admin_auth_challenges
             SET is_used = 1
             WHERE admin_id = ?1 AND is_used = 0",
            params![admin_id],
        )?;
        Ok(count)
    }

    pub fn prune_expired_challenges(&self, conn: &Connection) -> Result<usize, ControlCenterError> {
        let now = crypto::now_iso();
        let count = conn.execute(
            "DELETE FROM platform_admin_auth_challenges WHERE expires_at < ?1 OR is_used = 1",
            params![now],
        )?;
        Ok(count)
    }

    // ============================================================================================
    // 2E. RESTRICTED RECOVERY MFA RE-ENROLLMENT CHALLENGES (C2.1.2)
    // ============================================================================================

    pub fn create_recovery_mfa_challenge(
        &self,
        conn: &Connection,
        challenge: &PlatformAdminRecoveryMfaChallenge,
    ) -> Result<(), ControlCenterError> {
        conn.execute(
            "INSERT INTO platform_admin_recovery_mfa_challenges
                (id, admin_id, challenge_token_hash, expires_at, is_used, used_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                challenge.id,
                challenge.admin_id,
                challenge.challenge_token_hash,
                challenge.expires_at,
                if challenge.is_used { 1 } else { 0 },
                challenge.used_at,
                challenge.created_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_recovery_mfa_challenge_by_token_hash(
        &self,
        conn: &Connection,
        token_hash: &str,
    ) -> Result<Option<PlatformAdminRecoveryMfaChallenge>, ControlCenterError> {
        let mut stmt = conn.prepare(
            "SELECT id, admin_id, challenge_token_hash, expires_at, is_used, used_at, created_at
             FROM platform_admin_recovery_mfa_challenges
             WHERE challenge_token_hash = ?1",
        )?;
        let res = stmt
            .query_row(params![token_hash], |row| {
                let is_used_int: i64 = row.get(4)?;
                Ok(PlatformAdminRecoveryMfaChallenge {
                    id: row.get(0)?,
                    admin_id: row.get(1)?,
                    challenge_token_hash: row.get(2)?,
                    expires_at: row.get(3)?,
                    is_used: is_used_int != 0,
                    used_at: row.get(5)?,
                    created_at: row.get(6)?,
                })
            })
            .optional()?;
        Ok(res)
    }

    pub fn consume_recovery_mfa_challenge(
        &self,
        conn: &Connection,
        token_hash: &str,
        used_at: &str,
    ) -> Result<bool, ControlCenterError> {
        let count = conn.execute(
            "UPDATE platform_admin_recovery_mfa_challenges
             SET is_used = 1, used_at = ?1
             WHERE challenge_token_hash = ?2 AND is_used = 0",
            params![used_at, token_hash],
        )?;
        Ok(count > 0)
    }

    pub fn invalidate_recovery_mfa_challenges_for_admin(
        &self,
        conn: &Connection,
        admin_id: &str,
        used_at: &str,
    ) -> Result<usize, ControlCenterError> {
        let count = conn.execute(
            "UPDATE platform_admin_recovery_mfa_challenges
             SET is_used = 1, used_at = ?1
             WHERE admin_id = ?2 AND is_used = 0",
            params![used_at, admin_id],
        )?;
        Ok(count)
    }

    // ============================================================================================
    // 3. DASHBOARD METRICS (ZERO FABRICATION)
    // ============================================================================================

    pub fn get_dashboard_metrics(
        &self,
        conn: &Connection,
    ) -> Result<ControlCenterDashboardDto, ControlCenterError> {
        let total_merchant_accounts: i64 = conn
            .query_row("SELECT COUNT(*) FROM cloud_merchant_accounts", [], |r| {
                r.get(0)
            })
            .unwrap_or(0);

        let active_merchant_accounts: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM cloud_merchant_accounts WHERE status = 'ACTIVE'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);

        let suspended_merchant_accounts: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM cloud_merchant_accounts WHERE status = 'SUSPENDED'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);

        let total_businesses: i64 = conn
            .query_row("SELECT COUNT(*) FROM cloud_businesses", [], |r| r.get(0))
            .unwrap_or(0);

        let total_users: i64 = conn
            .query_row("SELECT COUNT(*) FROM cloud_business_users", [], |r| {
                r.get(0)
            })
            .unwrap_or(0);

        let active_devices: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM cloud_devices WHERE status = 'ACTIVE'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);

        let revoked_devices: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM cloud_devices WHERE status = 'REVOKED'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);

        let active_subscriptions: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM cloud_subscriptions WHERE status = 'ACTIVE'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);

        let expired_subscriptions: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM cloud_subscriptions WHERE status = 'EXPIRED'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);

        Ok(ControlCenterDashboardDto {
            total_merchant_accounts: total_merchant_accounts as usize,
            active_merchant_accounts: active_merchant_accounts as usize,
            suspended_merchant_accounts: suspended_merchant_accounts as usize,
            total_businesses: total_businesses as usize,
            total_users: total_users as usize,
            active_devices: active_devices as usize,
            revoked_devices: revoked_devices as usize,
            active_subscriptions: active_subscriptions as usize,
            expired_subscriptions: expired_subscriptions as usize,
        })
    }

    // ============================================================================================
    // 4. MERCHANT DIRECTORY WITH PAGINATION & FILTERING
    // ============================================================================================

    pub fn query_merchant_directory(
        &self,
        conn: &Connection,
        query: &MerchantDirectoryQueryInput,
    ) -> Result<MerchantDirectoryResponse, ControlCenterError> {
        let page = query.page.unwrap_or(1).max(1);
        let page_size = query.page_size.unwrap_or(10).clamp(1, 100);
        let offset = (page - 1) * page_size;

        let has_merchant_accounts = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='merchant_accounts'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            > 0;

        let has_businesses = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='businesses'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            > 0;

        let has_subscriptions = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='subscriptions'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            > 0;

        let mut conditions: Vec<String> = Vec::new();
        let mut params: Vec<rusqlite::types::Value> = Vec::new();

        if let Some(search) = &query.search {
            let term = format!("%{}%", search.trim());
            let mut or_parts = vec![
                "m.id LIKE ?".to_string(),
                "m.name LIKE ?".to_string(),
                "b.name LIKE ?".to_string(),
            ];
            params.push(term.clone().into());
            params.push(term.clone().into());
            params.push(term.clone().into());

            if has_merchant_accounts {
                or_parts.push("EXISTS (SELECT 1 FROM merchant_accounts ma WHERE ma.id = m.id AND ma.mobile_number LIKE ?)".to_string());
                params.push(term.clone().into());
            }

            if has_businesses {
                or_parts.push("EXISTS (SELECT 1 FROM businesses b_loc WHERE (b_loc.id = b.id OR b_loc.name = b.name) AND (b_loc.address LIKE ? OR b_loc.phone LIKE ?))".to_string());
                params.push(term.clone().into());
                params.push(term.into());
            }

            conditions.push(format!("({})", or_parts.join(" OR ")));
        }

        if let Some(status) = &query.status {
            conditions.push("m.status = ?".to_string());
            params.push(status.as_str().to_string().into());
        }

        if let Some(sub_status) = &query.subscription_status {
            conditions.push("COALESCE(s.status, 'NONE') = ?".to_string());
            params.push(sub_status.trim().to_uppercase().into());
        }

        let where_clause = if conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", conditions.join(" AND "))
        };

        // Count total matching accounts
        let count_sql = format!(
            "SELECT COUNT(DISTINCT m.id)
             FROM cloud_merchant_accounts m
             LEFT JOIN cloud_businesses b ON b.merchant_account_id = m.id
             LEFT JOIN cloud_subscriptions s ON s.merchant_account_id = m.id
             {}",
            where_clause
        );

        let total_count: i64 = {
            let mut stmt = conn.prepare(&count_sql)?;
            let rusqlite_params: Vec<&dyn rusqlite::ToSql> =
                params.iter().map(|v| v as &dyn rusqlite::ToSql).collect();
            stmt.query_row(rusqlite_params.as_slice(), |r| r.get(0))
                .unwrap_or(0)
        };

        let sort_col = match query.sort_by.as_deref() {
            Some("businessName") => "COALESCE(b.name, m.name)",
            Some("accountStatus") => "m.status",
            _ => "m.created_at",
        };
        let sort_dir = match query.sort_order.as_deref() {
            Some("asc") => "ASC",
            _ => "DESC",
        };

        let mobile_subquery = if has_merchant_accounts {
            "(SELECT ma.mobile_number FROM merchant_accounts ma WHERE ma.id = m.id LIMIT 1)"
        } else {
            "NULL"
        };
        let address_subquery = if has_businesses {
            "(SELECT b_loc.address FROM businesses b_loc WHERE b_loc.id = b.id OR b_loc.name = b.name LIMIT 1)"
        } else {
            "NULL"
        };
        let sub_plan_subquery = if has_subscriptions {
            "COALESCE(s.plan_code, (SELECT sp.code FROM subscriptions sub JOIN subscription_plans sp ON sp.id = sub.plan_id WHERE sub.merchant_account_id = m.id ORDER BY sub.created_at DESC LIMIT 1), 'NO_PLAN')"
        } else {
            "COALESCE(s.plan_code, 'NO_PLAN')"
        };
        let sub_status_subquery = if has_subscriptions {
            "COALESCE(s.status, (SELECT sub.status FROM subscriptions sub WHERE sub.merchant_account_id = m.id ORDER BY sub.created_at DESC LIMIT 1), 'NONE')"
        } else {
            "COALESCE(s.status, 'NONE')"
        };
        let sub_started_subquery = if has_subscriptions {
            "COALESCE(s.started_at, (SELECT sub.started_at FROM subscriptions sub WHERE sub.merchant_account_id = m.id ORDER BY sub.created_at DESC LIMIT 1))"
        } else {
            "s.started_at"
        };
        let sub_expires_subquery = if has_subscriptions {
            "COALESCE(s.expires_at, (SELECT sub.expires_at FROM subscriptions sub WHERE sub.merchant_account_id = m.id ORDER BY sub.created_at DESC LIMIT 1))"
        } else {
            "s.expires_at"
        };

        let select_sql = format!(
            "SELECT m.id,
                    COALESCE(b.name, m.name, 'Unnamed Business'),
                    m.status,
                    {},
                    {},
                    (SELECT COUNT(*) FROM cloud_business_users bu WHERE bu.merchant_account_id = m.id),
                    (SELECT COUNT(*) FROM cloud_devices d WHERE d.merchant_account_id = m.id),
                    (SELECT MAX(COALESCE(d.last_seen_at, d.last_authenticated_at)) FROM cloud_devices d WHERE d.merchant_account_id = m.id),
                    m.created_at,
                    (SELECT bu.user_id FROM cloud_business_users bu WHERE bu.merchant_account_id = m.id AND bu.role = 'OWNER' LIMIT 1),
                    {},
                    {},
                    {},
                    {}
             FROM cloud_merchant_accounts m
             LEFT JOIN cloud_businesses b ON b.merchant_account_id = m.id
             LEFT JOIN cloud_subscriptions s ON s.merchant_account_id = m.id
             {}
             GROUP BY m.id
             ORDER BY {} {}
             LIMIT ? OFFSET ?",
            sub_plan_subquery,
            sub_status_subquery,
            mobile_subquery,
            address_subquery,
            sub_started_subquery,
            sub_expires_subquery,
            where_clause, sort_col, sort_dir
        );

        let mut select_params = params.clone();
        select_params.push((page_size as i64).into());
        select_params.push((offset as i64).into());

        let mut stmt = conn.prepare(&select_sql)?;
        let rusqlite_select_params: Vec<&dyn rusqlite::ToSql> = select_params
            .iter()
            .map(|v| v as &dyn rusqlite::ToSql)
            .collect();

        let rows = stmt.query_map(rusqlite_select_params.as_slice(), |row| {
            let status_str: String = row.get(2)?;
            let status = CloudMerchantAccountStatus::from_str(&status_str)
                .unwrap_or(CloudMerchantAccountStatus::Active);
            let users_cnt: i64 = row.get(5)?;
            let dev_cnt: i64 = row.get(6)?;

            let raw_mobile: Option<String> = row.get(10)?;
            let masked_mobile = raw_mobile.map(|m| ControlCenterService::mask_phone_number(&m));

            let plan_code: String = row.get(3)?;
            let sub_status: String = row.get(4)?;
            let is_trial = plan_code.to_uppercase() == "TRIAL" || sub_status.to_uppercase() == "TRIAL";
            let is_legacy = plan_code.to_uppercase() == "LEGACY_ACCESS";

            Ok(MerchantDirectoryItemDto {
                merchant_account_id: row.get(0)?,
                business_name: row.get(1)?,
                account_status: status,
                subscription_plan: plan_code,
                subscription_status: sub_status,
                users_count: users_cnt as usize,
                devices_count: dev_cnt as usize,
                last_activity: row.get(7)?,
                created_at: row.get(8)?,
                owner_name: row.get(9)?,
                mobile_number: masked_mobile,
                shop_address: row.get(11)?,
                subscription_started_at: row.get(12)?,
                subscription_expires_at: row.get(13)?,
                is_trial,
                is_legacy,
            })
        })?;

        let mut items = Vec::new();
        for item in rows {
            items.push(item?);
        }

        let total_pages = if total_count == 0 {
            0
        } else {
            ((total_count as usize) + page_size - 1) / page_size
        };

        Ok(MerchantDirectoryResponse {
            items,
            total_count: total_count as usize,
            page,
            page_size,
            total_pages,
        })
    }

    // ============================================================================================
    // 5. MERCHANT DETAIL
    // ============================================================================================

    pub fn get_merchant_detail(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
    ) -> Result<Option<MerchantDetailDto>, ControlCenterError> {
        let account = match self
            .cloud_repo
            .get_merchant_account_by_id(conn, merchant_account_id)?
        {
            Some(a) => a,
            None => return Ok(None),
        };

        let businesses = self
            .cloud_repo
            .get_businesses_by_merchant(conn, merchant_account_id)?;
        let users = self
            .cloud_repo
            .get_business_users_by_merchant(conn, merchant_account_id)?;
        let devices = self
            .cloud_repo
            .get_devices_by_merchant(conn, merchant_account_id)?;

        let mut subscription = self
            .cloud_repo
            .get_subscription_by_merchant(conn, merchant_account_id)?;

        if subscription.is_none() {
            let has_subscriptions = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='subscriptions'",
                    [],
                    |r| r.get::<_, i64>(0),
                )
                .unwrap_or(0)
                > 0;

            if has_subscriptions {
                let local_sub: Option<CloudSubscription> = conn
                    .query_row(
                        "SELECT s.id, s.merchant_account_id, sp.code, s.status, s.started_at, s.expires_at, s.created_at, s.updated_at
                         FROM subscriptions s
                         JOIN subscription_plans sp ON sp.id = s.plan_id
                         WHERE s.merchant_account_id = ?1
                         ORDER BY s.created_at DESC LIMIT 1",
                        params![merchant_account_id],
                        |row| {
                            let status_str: String = row.get(3)?;
                            let status = CloudSubscriptionStatus::from_str(&status_str)
                                .unwrap_or(CloudSubscriptionStatus::Active);
                            Ok(CloudSubscription {
                                id: row.get(0)?,
                                merchant_account_id: row.get(1)?,
                                plan_code: row.get(2)?,
                                status,
                                started_at: row.get(4)?,
                                expires_at: row.get(5)?,
                                created_at: row.get(6)?,
                                updated_at: row.get(7)?,
                            })
                        },
                    )
                    .ok();
                subscription = local_sub;
            }
        }

        let has_businesses = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='businesses'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            > 0;

        let shop_info = if let Some(b) = businesses.first() {
            let (address, phone) = if has_businesses {
                conn.query_row(
                    "SELECT address, phone FROM businesses WHERE id = ?1 OR name = ?2 LIMIT 1",
                    params![b.id, b.name],
                    |row| Ok((row.get::<_, Option<String>>(0)?, row.get::<_, Option<String>>(1)?)),
                )
                .unwrap_or((None, None))
            } else {
                (None, None)
            };

            Some(PlatformShopInfoDto {
                id: b.id.clone(),
                merchant_account_id: merchant_account_id.to_string(),
                name: b.name.clone(),
                address,
                phone,
                status: b.status.as_str().to_string(),
                created_at: b.created_at.clone(),
                updated_at: b.updated_at.clone(),
            })
        } else {
            None
        };

        let recent_activity =
            self.cloud_repo
                .get_audit_logs_by_merchant(conn, merchant_account_id, 25)?;

        Ok(Some(MerchantDetailDto {
            account,
            businesses,
            users,
            devices,
            subscription,
            recent_activity,
            shop_info,
        }))
    }

    // ============================================================================================
    // 6. AUDIT QUERIES
    // ============================================================================================

    pub fn query_audit_logs(
        &self,
        conn: &Connection,
        query: &ControlCenterAuditQueryInput,
    ) -> Result<ControlCenterAuditResponse, ControlCenterError> {
        let limit = query.limit.unwrap_or(50).clamp(1, 200);
        let offset = query.offset.unwrap_or(0);

        let mut conditions: Vec<String> = Vec::new();
        let mut params: Vec<rusqlite::types::Value> = Vec::new();

        if let Some(acct_id) = &query.merchant_account_id {
            if !acct_id.trim().is_empty() {
                conditions.push("merchant_account_id = ?".to_string());
                params.push(acct_id.trim().to_string().into());
            }
        }

        if let Some(action) = &query.action {
            if !action.trim().is_empty() {
                conditions.push("action = ?".to_string());
                params.push(action.trim().to_uppercase().into());
            }
        }

        let where_clause = if conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", conditions.join(" AND "))
        };

        let count_sql = format!("SELECT COUNT(*) FROM cloud_audit_logs {}", where_clause);
        let total_count: i64 = {
            let mut stmt = conn.prepare(&count_sql)?;
            let rusqlite_params: Vec<&dyn rusqlite::ToSql> =
                params.iter().map(|v| v as &dyn rusqlite::ToSql).collect();
            stmt.query_row(rusqlite_params.as_slice(), |r| r.get(0))
                .unwrap_or(0)
        };

        let select_sql = format!(
            "SELECT id, merchant_account_id, actor_user_id, device_id, action, entity_type, entity_id, details, ip_address, created_at
             FROM cloud_audit_logs
             {}
             ORDER BY created_at DESC
             LIMIT ? OFFSET ?",
            where_clause
        );

        let mut select_params = params.clone();
        select_params.push((limit as i64).into());
        select_params.push((offset as i64).into());

        let mut stmt = conn.prepare(&select_sql)?;
        let rusqlite_select_params: Vec<&dyn rusqlite::ToSql> = select_params
            .iter()
            .map(|v| v as &dyn rusqlite::ToSql)
            .collect();

        let rows = stmt.query_map(rusqlite_select_params.as_slice(), |row| {
            Ok(CloudAuditLog {
                id: row.get(0)?,
                merchant_account_id: row.get(1)?,
                actor_user_id: row.get(2)?,
                device_id: row.get(3)?,
                action: row.get(4)?,
                entity_type: row.get(5)?,
                entity_id: row.get(6)?,
                details: row.get(7)?,
                ip_address: row.get(8)?,
                created_at: row.get(9)?,
            })
        })?;

        let mut logs = Vec::new();
        for log in rows {
            logs.push(log?);
        }

        Ok(ControlCenterAuditResponse {
            logs,
            total_count: total_count as usize,
        })
    }

    // ============================================================================================
    // 7. ATOMIC MERCHANT PROVISIONING
    // ============================================================================================

    pub fn provision_merchant_atomic(
        &self,
        conn: &Connection,
        merchant: &CloudMerchantAccount,
        business: &CloudBusiness,
        owner: &CloudBusinessUser,
        audit_log: &CloudAuditLog,
    ) -> Result<(), ControlCenterError> {
        self.provision_merchant_with_bootstrap_atomic(
            conn, merchant, business, owner, audit_log, None,
        )
    }

    pub fn provision_merchant_with_bootstrap_atomic(
        &self,
        conn: &Connection,
        merchant: &CloudMerchantAccount,
        business: &CloudBusiness,
        owner: &CloudBusinessUser,
        audit_log: &CloudAuditLog,
        bootstrap_challenge: Option<&CloudBootstrapChallenge>,
    ) -> Result<(), ControlCenterError> {
        conn.execute("BEGIN IMMEDIATE", [])?;

        let res = (|| -> Result<(), ControlCenterError> {
            // 1. Authoritative check under exclusive write lock
            if self
                .cloud_repo
                .get_merchant_account_by_id(conn, &merchant.id)?
                .is_some()
            {
                return Err(ControlCenterError::Conflict(format!(
                    "Merchant account '{}' already exists",
                    merchant.id
                )));
            }

            if self
                .cloud_repo
                .get_business_by_id(conn, &business.id)?
                .is_some()
            {
                return Err(ControlCenterError::Conflict(format!(
                    "Business '{}' already exists",
                    business.id
                )));
            }

            // 2. Insert merchant account
            self.cloud_repo.create_merchant_account(conn, merchant)?;

            // 3. Insert primary business
            self.cloud_repo.create_business(conn, business)?;

            // 4. Insert initial owner user
            self.cloud_repo.create_business_user(conn, owner)?;

            // 5. Insert initial bootstrap challenge (if provided and table exists)
            if let Some(challenge) = bootstrap_challenge {
                if crate::db::migration::table_exists(conn, "cloud_bootstrap_challenges")
                    .unwrap_or(false)
                {
                    self.cloud_repo
                        .create_bootstrap_challenge(conn, challenge)?;
                }
            }

            // 6. Insert platform audit log
            self.cloud_repo.insert_audit_log(conn, audit_log)?;

            Ok(())
        })();

        match res {
            Ok(()) => {
                if let Err(commit_err) = conn.execute("COMMIT", []) {
                    let _ = conn.execute("ROLLBACK", []);
                    Err(ControlCenterError::DatabaseError(format!(
                        "Failed to commit provisioning transaction: {}",
                        commit_err
                    )))
                } else {
                    Ok(())
                }
            }
            Err(e) => {
                let _ = conn.execute("ROLLBACK", []);
                Err(match e {
                    ControlCenterError::DatabaseError(ref msg)
                        if msg.contains("UNIQUE constraint failed") =>
                    {
                        ControlCenterError::Conflict(
                            "Entity identifier conflict: record already exists".to_string(),
                        )
                    }
                    other => other,
                })
            }
        }
    }
}
