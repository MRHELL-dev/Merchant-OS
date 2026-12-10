use rusqlite::{params, Connection, OptionalExtension, Result};

use crate::auth::identity::Role;
use crate::identity::models::{
    AccountStatus, Business, BusinessStatus, BusinessUser, BusinessUserRole, BusinessUserStatus,
    Device, DeviceStatus, DeviceType, MerchantAccount,
};

use super::models::{
    AuthSession, OtpChallenge, OtpChallengeStatus, SessionStatus,
};

pub struct AuthSessionRepository;

impl AuthSessionRepository {
    pub fn new() -> Self {
        Self
    }

    // ============================================================================================
    // 1. OTP CHALLENGES
    // ============================================================================================

    pub fn create_otp_challenge(
        &self,
        conn: &Connection,
        challenge: &OtpChallenge,
    ) -> Result<()> {
        conn.execute(
            "INSERT INTO otp_challenges (
                id, mobile_number, otp_hash, salt, status, attempts, max_attempts, expires_at, created_at, verified_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                challenge.id,
                challenge.mobile_number,
                challenge.otp_hash,
                challenge.salt,
                challenge.status.as_str(),
                challenge.attempts,
                challenge.max_attempts,
                challenge.expires_at,
                challenge.created_at,
                challenge.verified_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_latest_otp_challenge_by_mobile(
        &self,
        conn: &Connection,
        mobile_number: &str,
    ) -> Result<Option<OtpChallenge>> {
        let mut stmt = conn.prepare(
            "SELECT id, mobile_number, otp_hash, salt, status, attempts, max_attempts, expires_at, created_at, verified_at
             FROM otp_challenges
             WHERE mobile_number = ?1
             ORDER BY created_at DESC
             LIMIT 1",
        )?;

        stmt.query_row(params![mobile_number], |row| {
            let status_str: String = row.get(4)?;
            let status = OtpChallengeStatus::from_str(&status_str)
                .unwrap_or(OtpChallengeStatus::Pending);

            Ok(OtpChallenge {
                id: row.get(0)?,
                mobile_number: row.get(1)?,
                otp_hash: row.get(2)?,
                salt: row.get(3)?,
                status,
                attempts: row.get(5)?,
                max_attempts: row.get(6)?,
                expires_at: row.get(7)?,
                created_at: row.get(8)?,
                verified_at: row.get(9)?,
            })
        })
        .optional()
    }

    pub fn get_latest_pending_otp_challenge_by_mobile(
        &self,
        conn: &Connection,
        mobile_number: &str,
    ) -> Result<Option<OtpChallenge>> {
        let mut stmt = conn.prepare(
            "SELECT id, mobile_number, otp_hash, salt, status, attempts, max_attempts, expires_at, created_at, verified_at
             FROM otp_challenges
             WHERE mobile_number = ?1 AND status = 'PENDING'
             ORDER BY created_at DESC
             LIMIT 1",
        )?;

        stmt.query_row(params![mobile_number], |row| {
            let status_str: String = row.get(4)?;
            let status = OtpChallengeStatus::from_str(&status_str)
                .unwrap_or(OtpChallengeStatus::Pending);

            Ok(OtpChallenge {
                id: row.get(0)?,
                mobile_number: row.get(1)?,
                otp_hash: row.get(2)?,
                salt: row.get(3)?,
                status,
                attempts: row.get(5)?,
                max_attempts: row.get(6)?,
                expires_at: row.get(7)?,
                created_at: row.get(8)?,
                verified_at: row.get(9)?,
            })
        })
        .optional()
    }

    pub fn invalidate_pending_challenges_for_mobile(
        &self,
        conn: &Connection,
        mobile_number: &str,
    ) -> Result<()> {
        conn.execute(
            "UPDATE otp_challenges
             SET status = 'INVALIDATED'
             WHERE mobile_number = ?1 AND status = 'PENDING'",
            params![mobile_number],
        )?;
        Ok(())
    }

    pub fn update_otp_challenge_status(
        &self,
        conn: &Connection,
        challenge_id: &str,
        status: OtpChallengeStatus,
        verified_at: Option<&str>,
    ) -> Result<()> {
        conn.execute(
            "UPDATE otp_challenges
             SET status = ?1, verified_at = ?2
             WHERE id = ?3",
            params![status.as_str(), verified_at, challenge_id],
        )?;
        Ok(())
    }

    pub fn update_otp_challenge_attempts(
        &self,
        conn: &Connection,
        challenge_id: &str,
        attempts: u32,
        new_status: Option<OtpChallengeStatus>,
    ) -> Result<()> {
        if let Some(status) = new_status {
            conn.execute(
                "UPDATE otp_challenges
                 SET attempts = ?1, status = ?2
                 WHERE id = ?3",
                params![attempts, status.as_str(), challenge_id],
            )?;
        } else {
            conn.execute(
                "UPDATE otp_challenges
                 SET attempts = ?1
                 WHERE id = ?2",
                params![attempts, challenge_id],
            )?;
        }
        Ok(())
    }

    // ============================================================================================
    // 2. AUTH SESSIONS
    // ============================================================================================

    pub fn create_auth_session(
        &self,
        conn: &Connection,
        session: &AuthSession,
    ) -> Result<()> {
        conn.execute(
            "INSERT INTO auth_sessions (
                id, session_token_hash, merchant_account_id, device_id,
                business_user_id, user_id, status, created_at, expires_at, last_activity_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                session.id,
                session.session_token_hash,
                session.merchant_account_id,
                session.device_id,
                session.business_user_id,
                session.user_id,
                session.status.as_str(),
                session.created_at,
                session.expires_at,
                session.last_activity_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_auth_session_by_token_hash(
        &self,
        conn: &Connection,
        token_hash: &str,
    ) -> Result<Option<AuthSession>> {
        let mut stmt = conn.prepare(
            "SELECT id, session_token_hash, merchant_account_id, device_id,
                    business_user_id, user_id, status, created_at, expires_at, last_activity_at
             FROM auth_sessions
             WHERE session_token_hash = ?1",
        )?;

        stmt.query_row(params![token_hash], |row| {
            let status_str: String = row.get(6)?;
            let status = SessionStatus::from_str(&status_str).unwrap_or(SessionStatus::Active);

            Ok(AuthSession {
                id: row.get(0)?,
                session_token_hash: row.get(1)?,
                merchant_account_id: row.get(2)?,
                device_id: row.get(3)?,
                business_user_id: row.get(4)?,
                user_id: row.get(5)?,
                status,
                created_at: row.get(7)?,
                expires_at: row.get(8)?,
                last_activity_at: row.get(9)?,
            })
        })
        .optional()
    }

    pub fn get_auth_session_by_id(
        &self,
        conn: &Connection,
        session_id: &str,
    ) -> Result<Option<AuthSession>> {
        let mut stmt = conn.prepare(
            "SELECT id, session_token_hash, merchant_account_id, device_id,
                    business_user_id, user_id, status, created_at, expires_at, last_activity_at
             FROM auth_sessions
             WHERE id = ?1",
        )?;

        stmt.query_row(params![session_id], |row| {
            let status_str: String = row.get(6)?;
            let status = SessionStatus::from_str(&status_str).unwrap_or(SessionStatus::Active);

            Ok(AuthSession {
                id: row.get(0)?,
                session_token_hash: row.get(1)?,
                merchant_account_id: row.get(2)?,
                device_id: row.get(3)?,
                business_user_id: row.get(4)?,
                user_id: row.get(5)?,
                status,
                created_at: row.get(7)?,
                expires_at: row.get(8)?,
                last_activity_at: row.get(9)?,
            })
        })
        .optional()
    }

    pub fn update_auth_session_status(
        &self,
        conn: &Connection,
        session_id: &str,
        status: SessionStatus,
    ) -> Result<()> {
        conn.execute(
            "UPDATE auth_sessions
             SET status = ?1
             WHERE id = ?2",
            params![status.as_str(), session_id],
        )?;
        Ok(())
    }

    pub fn update_auth_session_activity(
        &self,
        conn: &Connection,
        session_id: &str,
        now: &str,
    ) -> Result<()> {
        conn.execute(
            "UPDATE auth_sessions
             SET last_activity_at = ?1
             WHERE id = ?2",
            params![now, session_id],
        )?;
        Ok(())
    }

    // ============================================================================================
    // 3. IDENTITY FOUNDATION RESOLUTION
    // ============================================================================================

    pub fn find_merchant_account_by_mobile(
        &self,
        conn: &Connection,
        mobile_number: &str,
    ) -> Result<Option<MerchantAccount>> {
        let mut stmt = conn.prepare(
            "SELECT id, mobile_number, mobile_verified, status, created_at, updated_at
             FROM merchant_accounts
             WHERE mobile_number = ?1",
        )?;

        stmt.query_row(params![mobile_number], |row| {
            let verified_int: i64 = row.get(2)?;
            let status_str: String = row.get(3)?;
            let status = AccountStatus::from_str(&status_str).unwrap_or(AccountStatus::Active);

            Ok(MerchantAccount {
                id: row.get(0)?,
                mobile_number: row.get(1)?,
                mobile_verified: verified_int == 1,
                status,
                created_at: row.get(4)?,
                updated_at: row.get(5)?,
            })
        })
        .optional()
    }

    pub fn find_merchant_account_by_id(
        &self,
        conn: &Connection,
        account_id: &str,
    ) -> Result<Option<MerchantAccount>> {
        let mut stmt = conn.prepare(
            "SELECT id, mobile_number, mobile_verified, status, created_at, updated_at
             FROM merchant_accounts
             WHERE id = ?1",
        )?;

        stmt.query_row(params![account_id], |row| {
            let verified_int: i64 = row.get(2)?;
            let status_str: String = row.get(3)?;
            let status = AccountStatus::from_str(&status_str).unwrap_or(AccountStatus::Active);

            Ok(MerchantAccount {
                id: row.get(0)?,
                mobile_number: row.get(1)?,
                mobile_verified: verified_int == 1,
                status,
                created_at: row.get(4)?,
                updated_at: row.get(5)?,
            })
        })
        .optional()
    }

    pub fn mark_merchant_account_verified(
        &self,
        conn: &Connection,
        account_id: &str,
        now: &str,
    ) -> Result<()> {
        conn.execute(
            "UPDATE merchant_accounts
             SET mobile_verified = 1, updated_at = ?1
             WHERE id = ?2",
            params![now, account_id],
        )?;
        Ok(())
    }

    pub fn find_device_by_id(
        &self,
        conn: &Connection,
        device_id: &str,
    ) -> Result<Option<Device>> {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_account_id, device_type, device_name, status, registered_at, last_seen_at
             FROM devices
             WHERE id = ?1",
        )?;

        stmt.query_row(params![device_id], |row| {
            let type_str: String = row.get(2)?;
            let status_str: String = row.get(4)?;
            let device_type = DeviceType::from_str(&type_str).unwrap_or(DeviceType::Desktop);
            let status = DeviceStatus::from_str(&status_str).unwrap_or(DeviceStatus::Active);

            Ok(Device {
                id: row.get(0)?,
                merchant_account_id: row.get(1)?,
                device_type,
                device_name: row.get(3)?,
                status,
                registered_at: row.get(5)?,
                last_seen_at: row.get(6)?,
            })
        })
        .optional()
    }

    pub fn find_first_active_device_by_merchant(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
    ) -> Result<Option<Device>> {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_account_id, device_type, device_name, status, registered_at, last_seen_at
             FROM devices
             WHERE merchant_account_id = ?1 AND status = 'ACTIVE'
             LIMIT 1",
        )?;

        stmt.query_row(params![merchant_account_id], |row| {
            let type_str: String = row.get(2)?;
            let status_str: String = row.get(4)?;
            let device_type = DeviceType::from_str(&type_str).unwrap_or(DeviceType::Desktop);
            let status = DeviceStatus::from_str(&status_str).unwrap_or(DeviceStatus::Active);

            Ok(Device {
                id: row.get(0)?,
                merchant_account_id: row.get(1)?,
                device_type,
                device_name: row.get(3)?,
                status,
                registered_at: row.get(5)?,
                last_seen_at: row.get(6)?,
            })
        })
        .optional()
    }

    pub fn update_device_last_seen(
        &self,
        conn: &Connection,
        device_id: &str,
        now: &str,
    ) -> Result<()> {
        conn.execute(
            "UPDATE devices
             SET last_seen_at = ?1
             WHERE id = ?2",
            params![now, device_id],
        )?;
        Ok(())
    }

    // ============================================================================================
    // 4. BUSINESS & V1 USER BRIDGE RESOLUTION
    // ============================================================================================

    /// Resolves the bridge from MerchantAccount to Business, BusinessUser, and existing V1 User.
    /// Prefers OWNER role first, then EMPLOYEE role.
    pub fn resolve_business_and_user_bridge(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
    ) -> Result<Option<(Business, BusinessUser, String, String, Role, i64)>> {
        let mut stmt = conn.prepare(
            "SELECT b.id, b.merchant_account_id, b.name, b.phone, b.address, b.status, b.created_at, b.updated_at,
                    bu.id, bu.business_id, bu.user_id, bu.role, bu.status, bu.created_at, bu.updated_at,
                    u.id, u.username, u.role, u.is_active
             FROM businesses b
             JOIN business_users bu ON bu.business_id = b.id
             JOIN users u ON u.id = bu.user_id
             WHERE b.merchant_account_id = ?1 AND b.status = 'ACTIVE'
             ORDER BY CASE bu.role WHEN 'OWNER' THEN 0 ELSE 1 END, bu.created_at ASC
             LIMIT 1",
        )?;

        stmt.query_row(params![merchant_account_id], |row| {
            let biz_status_str: String = row.get(5)?;
            let bu_role_str: String = row.get(11)?;
            let bu_status_str: String = row.get(12)?;
            let user_role_str: String = row.get(17)?;
            let is_active: i64 = row.get(18)?;

            let biz = Business {
                id: row.get(0)?,
                merchant_account_id: row.get(1)?,
                name: row.get(2)?,
                phone: row.get(3)?,
                address: row.get(4)?,
                status: BusinessStatus::from_str(&biz_status_str).unwrap_or(BusinessStatus::Active),
                created_at: row.get(6)?,
                updated_at: row.get(7)?,
            };

            let business_user = BusinessUser {
                id: row.get(8)?,
                business_id: row.get(9)?,
                user_id: row.get(10)?,
                role: BusinessUserRole::from_str(&bu_role_str).unwrap_or(BusinessUserRole::Employee),
                status: BusinessUserStatus::from_str(&bu_status_str).unwrap_or(BusinessUserStatus::Active),
                created_at: row.get(13)?,
                updated_at: row.get(14)?,
            };

            let user_id: String = row.get(15)?;
            let username: String = row.get(16)?;
            let role = Role::from_str(&user_role_str).unwrap_or(Role::Employee);

            Ok((biz, business_user, user_id, username, role, is_active))
        })
        .optional()
    }

    /// Resolves the bridge from MerchantAccount to Business, BusinessUser, and existing V1 User for a specific user ID.
    pub fn resolve_business_and_user_bridge_for_user(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        user_id: &str,
    ) -> Result<Option<(Business, BusinessUser, String, String, Role, i64)>> {
        let mut stmt = conn.prepare(
            "SELECT b.id, b.merchant_account_id, b.name, b.phone, b.address, b.status, b.created_at, b.updated_at,
                    bu.id, bu.business_id, bu.user_id, bu.role, bu.status, bu.created_at, bu.updated_at,
                    u.id, u.username, u.role, u.is_active
             FROM businesses b
             JOIN business_users bu ON bu.business_id = b.id
             JOIN users u ON u.id = bu.user_id
             WHERE b.merchant_account_id = ?1 AND bu.user_id = ?2 AND b.status = 'ACTIVE'
             LIMIT 1",
        )?;

        stmt.query_row(params![merchant_account_id, user_id], |row| {
            let biz_status_str: String = row.get(5)?;
            let bu_role_str: String = row.get(11)?;
            let bu_status_str: String = row.get(12)?;
            let user_role_str: String = row.get(17)?;
            let is_active: i64 = row.get(18)?;

            let biz = Business {
                id: row.get(0)?,
                merchant_account_id: row.get(1)?,
                name: row.get(2)?,
                phone: row.get(3)?,
                address: row.get(4)?,
                status: BusinessStatus::from_str(&biz_status_str).unwrap_or(BusinessStatus::Active),
                created_at: row.get(6)?,
                updated_at: row.get(7)?,
            };

            let business_user = BusinessUser {
                id: row.get(8)?,
                business_id: row.get(9)?,
                user_id: row.get(10)?,
                role: BusinessUserRole::from_str(&bu_role_str).unwrap_or(BusinessUserRole::Employee),
                status: BusinessUserStatus::from_str(&bu_status_str).unwrap_or(BusinessUserStatus::Active),
                created_at: row.get(13)?,
                updated_at: row.get(14)?,
            };

            let user_id: String = row.get(15)?;
            let username: String = row.get(16)?;
            let role = Role::from_str(&user_role_str).unwrap_or(Role::Employee);

            Ok((biz, business_user, user_id, username, role, is_active))
        })
        .optional()
    }

    /// Fetches all enabled permission keys for a specific V1 user from permissions table.
    pub fn get_user_permissions(
        &self,
        conn: &Connection,
        user_id: &str,
    ) -> Result<Vec<String>> {
        let mut stmt = conn.prepare(
            "SELECT feature_key
             FROM permissions
             WHERE user_id = ?1 AND is_enabled = 1
             ORDER BY feature_key ASC",
        )?;

        let rows = stmt.query_map(params![user_id], |row| row.get(0))?;
        let mut perms = Vec::new();
        for p in rows {
            perms.push(p?);
        }
        Ok(perms)
    }

    pub fn find_business_user_by_id(
        &self,
        conn: &Connection,
        business_user_id: &str,
    ) -> Result<Option<BusinessUser>> {
        let mut stmt = conn.prepare(
            "SELECT id, business_id, user_id, role, status, created_at, updated_at
             FROM business_users
             WHERE id = ?1",
        )?;

        stmt.query_row(params![business_user_id], |row| {
            let role_str: String = row.get(3)?;
            let status_str: String = row.get(4)?;

            Ok(BusinessUser {
                id: row.get(0)?,
                business_id: row.get(1)?,
                user_id: row.get(2)?,
                role: BusinessUserRole::from_str(&role_str).unwrap_or(BusinessUserRole::Employee),
                status: BusinessUserStatus::from_str(&status_str).unwrap_or(BusinessUserStatus::Active),
                created_at: row.get(5)?,
                updated_at: row.get(6)?,
            })
        })
        .optional()
    }

    pub fn find_user_by_id(
        &self,
        conn: &Connection,
        user_id: &str,
    ) -> Result<Option<(String, String, Role, i64)>> {
        let mut stmt = conn.prepare(
            "SELECT id, username, role, is_active
             FROM users
             WHERE id = ?1",
        )?;

        stmt.query_row(params![user_id], |row| {
            let role_str: String = row.get(2)?;
            let role = Role::from_str(&role_str).unwrap_or(Role::Employee);
            Ok((row.get(0)?, row.get(1)?, role, row.get(3)?))
        })
        .optional()
    }

    pub fn user_exists(&self, conn: &Connection, user_id: &str) -> Result<bool> {
        let mut stmt = conn.prepare("SELECT COUNT(*) FROM users WHERE id = ?1")?;
        let count: i64 = stmt.query_row(params![user_id], |row| row.get(0))?;
        Ok(count > 0)
    }
}
