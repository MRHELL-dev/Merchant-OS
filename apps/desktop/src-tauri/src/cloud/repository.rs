use crate::cloud::error::CloudError;
use crate::cloud::models::*;
use rusqlite::{params, Connection};

#[derive(Default, Clone)]
pub struct CloudRepository;

impl CloudRepository {
    pub fn new() -> Self {
        Self
    }

    // ============================================================================================
    // MERCHANT ACCOUNTS
    // ============================================================================================

    pub fn create_merchant_account(
        &self,
        conn: &Connection,
        account: &CloudMerchantAccount,
    ) -> Result<(), CloudError> {
        conn.execute(
            "INSERT INTO cloud_merchant_accounts (id, name, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                account.id,
                account.name,
                account.status.as_str(),
                account.created_at,
                account.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_merchant_account_by_id(
        &self,
        conn: &Connection,
        id: &str,
    ) -> Result<Option<CloudMerchantAccount>, CloudError> {
        let mut stmt = conn.prepare(
            "SELECT id, name, status, created_at, updated_at
             FROM cloud_merchant_accounts
             WHERE id = ?1",
        )?;

        let mut rows = stmt.query(params![id])?;
        if let Some(row) = rows.next()? {
            let status_str: String = row.get(2)?;
            let status = CloudMerchantAccountStatus::from_str(&status_str)
                .unwrap_or(CloudMerchantAccountStatus::Active);

            Ok(Some(CloudMerchantAccount {
                id: row.get(0)?,
                name: row.get(1)?,
                status,
                created_at: row.get(3)?,
                updated_at: row.get(4)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn update_merchant_account_status(
        &self,
        conn: &Connection,
        id: &str,
        status: CloudMerchantAccountStatus,
        updated_at: &str,
    ) -> Result<(), CloudError> {
        conn.execute(
            "UPDATE cloud_merchant_accounts SET status = ?1, updated_at = ?2 WHERE id = ?3",
            params![status.as_str(), updated_at, id],
        )?;
        Ok(())
    }

    // ============================================================================================
    // BUSINESSES
    // ============================================================================================

    pub fn create_business(
        &self,
        conn: &Connection,
        business: &CloudBusiness,
    ) -> Result<(), CloudError> {
        conn.execute(
            "INSERT INTO cloud_businesses (id, merchant_account_id, name, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                business.id,
                business.merchant_account_id,
                business.name,
                business.status.as_str(),
                business.created_at,
                business.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_business_by_id(
        &self,
        conn: &Connection,
        id: &str,
    ) -> Result<Option<CloudBusiness>, CloudError> {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_account_id, name, status, created_at, updated_at
             FROM cloud_businesses
             WHERE id = ?1",
        )?;

        let mut rows = stmt.query(params![id])?;
        if let Some(row) = rows.next()? {
            let status_str: String = row.get(3)?;
            let status =
                CloudBusinessStatus::from_str(&status_str).unwrap_or(CloudBusinessStatus::Active);

            Ok(Some(CloudBusiness {
                id: row.get(0)?,
                merchant_account_id: row.get(1)?,
                name: row.get(2)?,
                status,
                created_at: row.get(4)?,
                updated_at: row.get(5)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn get_businesses_by_merchant(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
    ) -> Result<Vec<CloudBusiness>, CloudError> {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_account_id, name, status, created_at, updated_at
             FROM cloud_businesses
             WHERE merchant_account_id = ?1
             ORDER BY created_at ASC",
        )?;

        let rows = stmt.query_map(params![merchant_account_id], |row| {
            let status_str: String = row.get(3)?;
            let status =
                CloudBusinessStatus::from_str(&status_str).unwrap_or(CloudBusinessStatus::Active);
            Ok(CloudBusiness {
                id: row.get(0)?,
                merchant_account_id: row.get(1)?,
                name: row.get(2)?,
                status,
                created_at: row.get(4)?,
                updated_at: row.get(5)?,
            })
        })?;

        let mut list = Vec::new();
        for item in rows {
            list.push(item?);
        }
        Ok(list)
    }

    pub fn update_business_status(
        &self,
        conn: &Connection,
        id: &str,
        status: CloudBusinessStatus,
        updated_at: &str,
    ) -> Result<(), CloudError> {
        conn.execute(
            "UPDATE cloud_businesses SET status = ?1, updated_at = ?2 WHERE id = ?3",
            params![status.as_str(), updated_at, id],
        )?;
        Ok(())
    }

    // ============================================================================================
    // BUSINESS USERS
    // ============================================================================================

    pub fn create_business_user(
        &self,
        conn: &Connection,
        user: &CloudBusinessUser,
    ) -> Result<(), CloudError> {
        let has_pwd_col = crate::db::migration::column_exists(conn, "cloud_business_users", "password_hash")
            .unwrap_or(false);
        if has_pwd_col {
            conn.execute(
                "INSERT INTO cloud_business_users (id, merchant_account_id, business_id, user_id, role, status, created_at, updated_at, password_hash, failed_auth_attempts, locked_until)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    user.id,
                    user.merchant_account_id,
                    user.business_id,
                    user.user_id,
                    user.role.as_str(),
                    user.status.as_str(),
                    user.created_at,
                    user.updated_at,
                    user.password_hash,
                    user.failed_auth_attempts,
                    user.locked_until,
                ],
            )?;
        } else {
            conn.execute(
                "INSERT INTO cloud_business_users (id, merchant_account_id, business_id, user_id, role, status, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    user.id,
                    user.merchant_account_id,
                    user.business_id,
                    user.user_id,
                    user.role.as_str(),
                    user.status.as_str(),
                    user.created_at,
                    user.updated_at,
                ],
            )?;
        }
        Ok(())
    }

    pub fn get_business_user_by_id(
        &self,
        conn: &Connection,
        id: &str,
    ) -> Result<Option<CloudBusinessUser>, CloudError> {
        let has_pwd_col = crate::db::migration::column_exists(conn, "cloud_business_users", "password_hash")
            .unwrap_or(false);
        let query = if has_pwd_col {
            "SELECT id, merchant_account_id, business_id, user_id, role, status, created_at, updated_at, password_hash, failed_auth_attempts, locked_until
             FROM cloud_business_users
             WHERE id = ?1"
        } else {
            "SELECT id, merchant_account_id, business_id, user_id, role, status, created_at, updated_at, NULL, 0, NULL
             FROM cloud_business_users
             WHERE id = ?1"
        };

        let mut stmt = conn.prepare(query)?;
        let mut rows = stmt.query(params![id])?;
        if let Some(row) = rows.next()? {
            let role_str: String = row.get(4)?;
            let status_str: String = row.get(5)?;
            let role = CloudUserRole::from_str(&role_str).unwrap_or(CloudUserRole::Employee);
            let status = CloudBusinessUserStatus::from_str(&status_str)
                .unwrap_or(CloudBusinessUserStatus::Active);

            Ok(Some(CloudBusinessUser {
                id: row.get(0)?,
                merchant_account_id: row.get(1)?,
                business_id: row.get(2)?,
                user_id: row.get(3)?,
                role,
                status,
                created_at: row.get(6)?,
                updated_at: row.get(7)?,
                password_hash: row.get(8)?,
                failed_auth_attempts: row.get::<_, Option<u32>>(9)?.unwrap_or(0),
                locked_until: row.get(10)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn get_business_user_by_merchant_and_user_id(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        user_id: &str,
    ) -> Result<Option<CloudBusinessUser>, CloudError> {
        let has_pwd_col = crate::db::migration::column_exists(conn, "cloud_business_users", "password_hash")
            .unwrap_or(false);
        let query = if has_pwd_col {
            "SELECT id, merchant_account_id, business_id, user_id, role, status, created_at, updated_at, password_hash, failed_auth_attempts, locked_until
             FROM cloud_business_users
             WHERE merchant_account_id = ?1 AND (user_id = ?2 OR id = ?2)"
        } else {
            "SELECT id, merchant_account_id, business_id, user_id, role, status, created_at, updated_at, NULL, 0, NULL
             FROM cloud_business_users
             WHERE merchant_account_id = ?1 AND (user_id = ?2 OR id = ?2)"
        };

        let mut stmt = conn.prepare(query)?;
        let mut rows = stmt.query(params![merchant_account_id, user_id])?;
        if let Some(row) = rows.next()? {
            let role_str: String = row.get(4)?;
            let status_str: String = row.get(5)?;
            let role = CloudUserRole::from_str(&role_str).unwrap_or(CloudUserRole::Employee);
            let status = CloudBusinessUserStatus::from_str(&status_str)
                .unwrap_or(CloudBusinessUserStatus::Active);

            Ok(Some(CloudBusinessUser {
                id: row.get(0)?,
                merchant_account_id: row.get(1)?,
                business_id: row.get(2)?,
                user_id: row.get(3)?,
                role,
                status,
                created_at: row.get(6)?,
                updated_at: row.get(7)?,
                password_hash: row.get(8)?,
                failed_auth_attempts: row.get::<_, Option<u32>>(9)?.unwrap_or(0),
                locked_until: row.get(10)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn get_business_users_by_merchant(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
    ) -> Result<Vec<CloudBusinessUser>, CloudError> {
        let has_pwd_col = crate::db::migration::column_exists(conn, "cloud_business_users", "password_hash")
            .unwrap_or(false);
        let query = if has_pwd_col {
            "SELECT id, merchant_account_id, business_id, user_id, role, status, created_at, updated_at, password_hash, failed_auth_attempts, locked_until
             FROM cloud_business_users
             WHERE merchant_account_id = ?1
             ORDER BY created_at ASC"
        } else {
            "SELECT id, merchant_account_id, business_id, user_id, role, status, created_at, updated_at, NULL, 0, NULL
             FROM cloud_business_users
             WHERE merchant_account_id = ?1
             ORDER BY created_at ASC"
        };

        let mut stmt = conn.prepare(query)?;
        let rows = stmt.query_map(params![merchant_account_id], |row| {
            let role_str: String = row.get(4)?;
            let status_str: String = row.get(5)?;
            let role = CloudUserRole::from_str(&role_str).unwrap_or(CloudUserRole::Employee);
            let status = CloudBusinessUserStatus::from_str(&status_str)
                .unwrap_or(CloudBusinessUserStatus::Active);
            Ok(CloudBusinessUser {
                id: row.get(0)?,
                merchant_account_id: row.get(1)?,
                business_id: row.get(2)?,
                user_id: row.get(3)?,
                role,
                status,
                created_at: row.get(6)?,
                updated_at: row.get(7)?,
                password_hash: row.get(8)?,
                failed_auth_attempts: row.get::<_, Option<u32>>(9)?.unwrap_or(0),
                locked_until: row.get(10)?,
            })
        })?;

        let mut list = Vec::new();
        for item in rows {
            list.push(item?);
        }
        Ok(list)
    }

    pub fn update_user_password_hash(
        &self,
        conn: &Connection,
        id: &str,
        password_hash: &str,
        updated_at: &str,
    ) -> Result<(), CloudError> {
        conn.execute(
            "UPDATE cloud_business_users SET password_hash = ?1, failed_auth_attempts = 0, locked_until = NULL, updated_at = ?2 WHERE id = ?3",
            params![password_hash, updated_at, id],
        )?;
        Ok(())
    }

    /// Conditionally enrolls a user's password hash ONLY if it is currently NULL or empty.
    /// Returns the number of affected rows (1 if successfully enrolled, 0 if user already has a credential or does not exist).
    pub fn enroll_user_password_hash_if_empty(
        &self,
        conn: &Connection,
        id: &str,
        password_hash: &str,
        updated_at: &str,
    ) -> Result<usize, CloudError> {
        let affected = conn.execute(
            "UPDATE cloud_business_users 
             SET password_hash = ?1, failed_auth_attempts = 0, locked_until = NULL, updated_at = ?2 
             WHERE id = ?3 AND (password_hash IS NULL OR TRIM(password_hash) = '')",
            params![password_hash, updated_at, id],
        )?;
        Ok(affected)
    }

    pub fn update_user_auth_attempts(
        &self,
        conn: &Connection,
        id: &str,
        failed_attempts: u32,
        locked_until: Option<&str>,
        updated_at: &str,
    ) -> Result<(), CloudError> {
        conn.execute(
            "UPDATE cloud_business_users SET failed_auth_attempts = ?1, locked_until = ?2, updated_at = ?3 WHERE id = ?4",
            params![failed_attempts, locked_until, updated_at, id],
        )?;
        Ok(())
    }

    pub fn update_business_user_status(
        &self,
        conn: &Connection,
        id: &str,
        status: CloudBusinessUserStatus,
        updated_at: &str,
    ) -> Result<(), CloudError> {
        conn.execute(
            "UPDATE cloud_business_users SET status = ?1, updated_at = ?2 WHERE id = ?3",
            params![status.as_str(), updated_at, id],
        )?;
        Ok(())
    }

    // ============================================================================================
    // DEVICES
    // ============================================================================================

    pub fn create_device(&self, conn: &Connection, device: &CloudDevice) -> Result<(), CloudError> {
        let has_public_key =
            crate::db::migration::column_exists(conn, "cloud_devices", "public_key")
                .unwrap_or(false);
        let has_device_role =
            crate::db::migration::column_exists(conn, "cloud_devices", "device_role")
                .unwrap_or(false);

        if has_public_key && has_device_role {
            conn.execute(
                "INSERT INTO cloud_devices (id, merchant_account_id, device_type, device_name, status, last_authenticated_at, last_seen_at, created_at, updated_at, public_key, device_role)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    device.id,
                    device.merchant_account_id,
                    device.device_type.as_str(),
                    device.device_name,
                    device.status.as_str(),
                    device.last_authenticated_at,
                    device.last_seen_at,
                    device.created_at,
                    device.updated_at,
                    device.public_key,
                    device.device_role.map(|r| r.as_str().to_string()),
                ],
            )?;
        } else if has_public_key {
            conn.execute(
                "INSERT INTO cloud_devices (id, merchant_account_id, device_type, device_name, status, last_authenticated_at, last_seen_at, created_at, updated_at, public_key)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    device.id,
                    device.merchant_account_id,
                    device.device_type.as_str(),
                    device.device_name,
                    device.status.as_str(),
                    device.last_authenticated_at,
                    device.last_seen_at,
                    device.created_at,
                    device.updated_at,
                    device.public_key,
                ],
            )?;
        } else if has_device_role {
            conn.execute(
                "INSERT INTO cloud_devices (id, merchant_account_id, device_type, device_name, status, last_authenticated_at, last_seen_at, created_at, updated_at, device_role)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    device.id,
                    device.merchant_account_id,
                    device.device_type.as_str(),
                    device.device_name,
                    device.status.as_str(),
                    device.last_authenticated_at,
                    device.last_seen_at,
                    device.created_at,
                    device.updated_at,
                    device.device_role.map(|r| r.as_str().to_string()),
                ],
            )?;
        } else {
            conn.execute(
                "INSERT INTO cloud_devices (id, merchant_account_id, device_type, device_name, status, last_authenticated_at, last_seen_at, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    device.id,
                    device.merchant_account_id,
                    device.device_type.as_str(),
                    device.device_name,
                    device.status.as_str(),
                    device.last_authenticated_at,
                    device.last_seen_at,
                    device.created_at,
                    device.updated_at,
                ],
            )?;
        }
        Ok(())
    }

    pub fn get_device_by_id(
        &self,
        conn: &Connection,
        id: &str,
    ) -> Result<Option<CloudDevice>, CloudError> {
        let has_public_key =
            crate::db::migration::column_exists(conn, "cloud_devices", "public_key")
                .unwrap_or(false);
        let has_device_role =
            crate::db::migration::column_exists(conn, "cloud_devices", "device_role")
                .unwrap_or(false);
        let sql = match (has_public_key, has_device_role) {
            (true, true) => {
                "SELECT id, merchant_account_id, device_type, device_name, status, last_authenticated_at, last_seen_at, created_at, updated_at, public_key, device_role
                 FROM cloud_devices
                 WHERE id = ?1"
            }
            (true, false) => {
                "SELECT id, merchant_account_id, device_type, device_name, status, last_authenticated_at, last_seen_at, created_at, updated_at, public_key, NULL as device_role
                 FROM cloud_devices
                 WHERE id = ?1"
            }
            (false, true) => {
                "SELECT id, merchant_account_id, device_type, device_name, status, last_authenticated_at, last_seen_at, created_at, updated_at, NULL as public_key, device_role
                 FROM cloud_devices
                 WHERE id = ?1"
            }
            (false, false) => {
                "SELECT id, merchant_account_id, device_type, device_name, status, last_authenticated_at, last_seen_at, created_at, updated_at, NULL as public_key, NULL as device_role
                 FROM cloud_devices
                 WHERE id = ?1"
            }
        };

        let mut stmt = conn.prepare(sql)?;
        let mut rows = stmt.query(params![id])?;
        if let Some(row) = rows.next()? {
            let type_str: String = row.get(2)?;
            let status_str: String = row.get(4)?;
            let device_type =
                CloudDeviceType::from_str(&type_str).unwrap_or(CloudDeviceType::Desktop);
            let status =
                CloudDeviceStatus::from_str(&status_str).unwrap_or(CloudDeviceStatus::Active);
            let role_str: Option<String> = row.get(10)?;
            let device_role = role_str.as_deref().and_then(CloudUserRole::from_str);

            Ok(Some(CloudDevice {
                id: row.get(0)?,
                merchant_account_id: row.get(1)?,
                device_type,
                device_name: row.get(3)?,
                status,
                last_authenticated_at: row.get(5)?,
                last_seen_at: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
                public_key: row.get(9)?,
                device_role,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn get_devices_by_merchant(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
    ) -> Result<Vec<CloudDevice>, CloudError> {
        let has_public_key =
            crate::db::migration::column_exists(conn, "cloud_devices", "public_key")
                .unwrap_or(false);
        let has_device_role =
            crate::db::migration::column_exists(conn, "cloud_devices", "device_role")
                .unwrap_or(false);
        let sql = match (has_public_key, has_device_role) {
            (true, true) => {
                "SELECT id, merchant_account_id, device_type, device_name, status, last_authenticated_at, last_seen_at, created_at, updated_at, public_key, device_role
                 FROM cloud_devices
                 WHERE merchant_account_id = ?1
                 ORDER BY created_at ASC"
            }
            (true, false) => {
                "SELECT id, merchant_account_id, device_type, device_name, status, last_authenticated_at, last_seen_at, created_at, updated_at, public_key, NULL as device_role
                 FROM cloud_devices
                 WHERE merchant_account_id = ?1
                 ORDER BY created_at ASC"
            }
            (false, true) => {
                "SELECT id, merchant_account_id, device_type, device_name, status, last_authenticated_at, last_seen_at, created_at, updated_at, NULL as public_key, device_role
                 FROM cloud_devices
                 WHERE merchant_account_id = ?1
                 ORDER BY created_at ASC"
            }
            (false, false) => {
                "SELECT id, merchant_account_id, device_type, device_name, status, last_authenticated_at, last_seen_at, created_at, updated_at, NULL as public_key, NULL as device_role
                 FROM cloud_devices
                 WHERE merchant_account_id = ?1
                 ORDER BY created_at ASC"
            }
        };

        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map(params![merchant_account_id], |row| {
            let type_str: String = row.get(2)?;
            let status_str: String = row.get(4)?;
            let device_type =
                CloudDeviceType::from_str(&type_str).unwrap_or(CloudDeviceType::Desktop);
            let status =
                CloudDeviceStatus::from_str(&status_str).unwrap_or(CloudDeviceStatus::Active);
            let role_str: Option<String> = row.get(10)?;
            let device_role = role_str.as_deref().and_then(CloudUserRole::from_str);
            Ok(CloudDevice {
                id: row.get(0)?,
                merchant_account_id: row.get(1)?,
                device_type,
                device_name: row.get(3)?,
                status,
                last_authenticated_at: row.get(5)?,
                last_seen_at: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
                public_key: row.get(9)?,
                device_role,
            })
        })?;

        let mut list = Vec::new();
        for item in rows {
            list.push(item?);
        }
        Ok(list)
    }

    pub fn update_device_public_key(
        &self,
        conn: &Connection,
        id: &str,
        public_key: &str,
        updated_at: &str,
    ) -> Result<(), CloudError> {
        conn.execute(
            "UPDATE cloud_devices SET public_key = ?1, updated_at = ?2 WHERE id = ?3",
            params![public_key, updated_at, id],
        )?;
        Ok(())
    }

    pub fn revoke_device_transactional(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        device_id: &str,
        actor_user_id: &str,
        details: Option<&str>,
        now: &str,
    ) -> Result<(), CloudError> {
        conn.execute("BEGIN IMMEDIATE", [])?;

        let res = (|| -> Result<(), CloudError> {
            // 1. Update cloud_devices status to REVOKED, enforcing merchant_account_id boundary
            let dev_rows = conn.execute(
                "UPDATE cloud_devices SET status = 'REVOKED', updated_at = ?1 WHERE id = ?2 AND merchant_account_id = ?3",
                params![now, device_id, merchant_account_id],
            )?;
            if dev_rows == 0 {
                return Err(CloudError::NotFound(
                    "Device not found or does not belong to specified merchant account".to_string(),
                ));
            }

            // 2. Invalidate all active sessions for this device in cloud_sessions
            conn.execute(
                "UPDATE cloud_sessions SET status = 'REVOKED', revoked_at = ?1, updated_at = ?1 WHERE device_id = ?2 AND status = 'ACTIVE'",
                params![now, device_id],
            )?;

            // 3. Invalidate any pending auth challenges for this device (if challenge table exists)
            if crate::db::migration::table_exists(conn, "cloud_auth_challenges").unwrap_or(false) {
                conn.execute(
                    "UPDATE cloud_auth_challenges SET status = 'EXPIRED' WHERE device_id = ?1 AND status = 'PENDING'",
                    params![device_id],
                )?;
            }

            // 4. Record authoritative audit log
            let audit_id = format!("caud_{}_{}", now, hex::encode(device_id.as_bytes()));
            let log_details = format!(
                "Device revoked by {}. Reason: {}",
                actor_user_id,
                details.unwrap_or("Administrative revocation")
            );
            conn.execute(
                "INSERT INTO cloud_audit_logs (id, merchant_account_id, actor_user_id, device_id, action, entity_type, entity_id, details, ip_address, created_at)
                 VALUES (?1, ?2, ?3, ?4, 'DEVICE_REVOKED', 'DEVICE', ?4, ?5, NULL, ?6)",
                params![audit_id, merchant_account_id, actor_user_id, device_id, log_details, now],
            )?;

            Ok(())
        })();

        match res {
            Ok(()) => {
                if let Err(commit_err) = conn.execute("COMMIT", []) {
                    let _ = conn.execute("ROLLBACK", []);
                    Err(CloudError::DatabaseError(format!(
                        "Failed to commit device revocation: {}",
                        commit_err
                    )))
                } else {
                    Ok(())
                }
            }
            Err(e) => {
                let _ = conn.execute("ROLLBACK", []);
                Err(e)
            }
        }
    }

    pub fn update_device_status(
        &self,
        conn: &Connection,
        id: &str,
        status: CloudDeviceStatus,
        updated_at: &str,
    ) -> Result<(), CloudError> {
        conn.execute(
            "UPDATE cloud_devices SET status = ?1, updated_at = ?2 WHERE id = ?3",
            params![status.as_str(), updated_at, id],
        )?;
        Ok(())
    }

    pub fn update_device_last_seen(
        &self,
        conn: &Connection,
        id: &str,
        authenticated_at: Option<&str>,
        last_seen_at: &str,
        updated_at: &str,
    ) -> Result<(), CloudError> {
        if let Some(auth_at) = authenticated_at {
            conn.execute(
                "UPDATE cloud_devices SET last_authenticated_at = ?1, last_seen_at = ?2, updated_at = ?3 WHERE id = ?4",
                params![auth_at, last_seen_at, updated_at, id],
            )?;
        } else {
            conn.execute(
                "UPDATE cloud_devices SET last_seen_at = ?1, updated_at = ?2 WHERE id = ?3",
                params![last_seen_at, updated_at, id],
            )?;
        }
        Ok(())
    }

    // ============================================================================================
    // CLOUD SESSIONS
    // ============================================================================================

    pub fn create_session(
        &self,
        conn: &Connection,
        session: &CloudSession,
    ) -> Result<(), CloudError> {
        conn.execute(
            "INSERT INTO cloud_sessions (id, session_token_hash, merchant_account_id, business_id, business_user_id, device_id, role, status, expires_at, revoked_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                session.id,
                session.session_token_hash,
                session.merchant_account_id,
                session.business_id,
                session.business_user_id,
                session.device_id,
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

    pub fn get_session_by_token_hash(
        &self,
        conn: &Connection,
        token_hash: &str,
    ) -> Result<Option<CloudSession>, CloudError> {
        let mut stmt = conn.prepare(
            "SELECT id, session_token_hash, merchant_account_id, business_id, business_user_id, device_id, role, status, expires_at, revoked_at, created_at, updated_at
             FROM cloud_sessions
             WHERE session_token_hash = ?1",
        )?;

        let mut rows = stmt.query(params![token_hash])?;
        if let Some(row) = rows.next()? {
            let role_str: String = row.get(6)?;
            let status_str: String = row.get(7)?;
            let role = CloudUserRole::from_str(&role_str).unwrap_or(CloudUserRole::Employee);
            let status =
                CloudSessionStatus::from_str(&status_str).unwrap_or(CloudSessionStatus::Active);

            Ok(Some(CloudSession {
                id: row.get(0)?,
                session_token_hash: row.get(1)?,
                merchant_account_id: row.get(2)?,
                business_id: row.get(3)?,
                business_user_id: row.get(4)?,
                device_id: row.get(5)?,
                role,
                status,
                expires_at: row.get(8)?,
                revoked_at: row.get(9)?,
                created_at: row.get(10)?,
                updated_at: row.get(11)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn get_session_by_id(
        &self,
        conn: &Connection,
        id: &str,
    ) -> Result<Option<CloudSession>, CloudError> {
        let mut stmt = conn.prepare(
            "SELECT id, session_token_hash, merchant_account_id, business_id, business_user_id, device_id, role, status, expires_at, revoked_at, created_at, updated_at
             FROM cloud_sessions
             WHERE id = ?1",
        )?;

        let mut rows = stmt.query(params![id])?;
        if let Some(row) = rows.next()? {
            let role_str: String = row.get(6)?;
            let status_str: String = row.get(7)?;
            let role = CloudUserRole::from_str(&role_str).unwrap_or(CloudUserRole::Employee);
            let status =
                CloudSessionStatus::from_str(&status_str).unwrap_or(CloudSessionStatus::Active);

            Ok(Some(CloudSession {
                id: row.get(0)?,
                session_token_hash: row.get(1)?,
                merchant_account_id: row.get(2)?,
                business_id: row.get(3)?,
                business_user_id: row.get(4)?,
                device_id: row.get(5)?,
                role,
                status,
                expires_at: row.get(8)?,
                revoked_at: row.get(9)?,
                created_at: row.get(10)?,
                updated_at: row.get(11)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn revoke_session(
        &self,
        conn: &Connection,
        id: &str,
        revoked_at: &str,
        updated_at: &str,
    ) -> Result<(), CloudError> {
        conn.execute(
            "UPDATE cloud_sessions SET status = 'REVOKED', revoked_at = ?1, updated_at = ?2 WHERE id = ?3",
            params![revoked_at, updated_at, id],
        )?;
        Ok(())
    }

    pub fn update_session_status(
        &self,
        conn: &Connection,
        id: &str,
        status: CloudSessionStatus,
        updated_at: &str,
    ) -> Result<(), CloudError> {
        conn.execute(
            "UPDATE cloud_sessions SET status = ?1, updated_at = ?2 WHERE id = ?3",
            params![status.as_str(), updated_at, id],
        )?;
        Ok(())
    }

    // ============================================================================================
    // CLOUD SUBSCRIPTIONS
    // ============================================================================================

    pub fn create_or_update_subscription(
        &self,
        conn: &Connection,
        sub: &CloudSubscription,
    ) -> Result<(), CloudError> {
        conn.execute(
            "INSERT INTO cloud_subscriptions (id, merchant_account_id, plan_code, status, started_at, expires_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET
                plan_code = excluded.plan_code,
                status = excluded.status,
                started_at = excluded.started_at,
                expires_at = excluded.expires_at,
                updated_at = excluded.updated_at",
            params![
                sub.id,
                sub.merchant_account_id,
                sub.plan_code,
                sub.status.as_str(),
                sub.started_at,
                sub.expires_at,
                sub.created_at,
                sub.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_subscription_by_merchant(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
    ) -> Result<Option<CloudSubscription>, CloudError> {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_account_id, plan_code, status, started_at, expires_at, created_at, updated_at
             FROM cloud_subscriptions
             WHERE merchant_account_id = ?1
             ORDER BY created_at DESC LIMIT 1",
        )?;

        let mut rows = stmt.query(params![merchant_account_id])?;
        if let Some(row) = rows.next()? {
            let status_str: String = row.get(3)?;
            let status = CloudSubscriptionStatus::from_str(&status_str)
                .unwrap_or(CloudSubscriptionStatus::Active);

            Ok(Some(CloudSubscription {
                id: row.get(0)?,
                merchant_account_id: row.get(1)?,
                plan_code: row.get(2)?,
                status,
                started_at: row.get(4)?,
                expires_at: row.get(5)?,
                created_at: row.get(6)?,
                updated_at: row.get(7)?,
            }))
        } else {
            Ok(None)
        }
    }

    // ============================================================================================
    // CLOUD AUDIT LOGS
    // ============================================================================================

    pub fn insert_audit_log(
        &self,
        conn: &Connection,
        log: &CloudAuditLog,
    ) -> Result<(), CloudError> {
        conn.execute(
            "INSERT INTO cloud_audit_logs (id, merchant_account_id, actor_user_id, device_id, action, entity_type, entity_id, details, ip_address, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                log.id,
                log.merchant_account_id,
                log.actor_user_id,
                log.device_id,
                log.action,
                log.entity_type,
                log.entity_id,
                log.details,
                log.ip_address,
                log.created_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_audit_logs_by_merchant(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        limit: usize,
    ) -> Result<Vec<CloudAuditLog>, CloudError> {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_account_id, actor_user_id, device_id, action, entity_type, entity_id, details, ip_address, created_at
             FROM cloud_audit_logs
             WHERE merchant_account_id = ?1
             ORDER BY created_at DESC
             LIMIT ?2",
        )?;

        let rows = stmt.query_map(params![merchant_account_id, limit as i64], |row| {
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

        let mut list = Vec::new();
        for item in rows {
            list.push(item?);
        }
        Ok(list)
    }

    // ============================================================================================
    // BOOTSTRAP CHALLENGES
    // ============================================================================================

    pub fn create_bootstrap_challenge(
        &self,
        conn: &Connection,
        challenge: &CloudBootstrapChallenge,
    ) -> Result<(), CloudError> {
        conn.execute(
            "INSERT INTO cloud_bootstrap_challenges (id, merchant_account_id, business_id, owner_user_id, token_hash, salt, status, expires_at, consumed_at, consumed_device_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                challenge.id,
                challenge.merchant_account_id,
                challenge.business_id,
                challenge.owner_user_id,
                challenge.token_hash,
                challenge.salt,
                challenge.status.as_str(),
                challenge.expires_at,
                challenge.consumed_at,
                challenge.consumed_device_id,
                challenge.created_at,
                challenge.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_bootstrap_challenge_by_id(
        &self,
        conn: &Connection,
        id: &str,
    ) -> Result<Option<CloudBootstrapChallenge>, CloudError> {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_account_id, business_id, owner_user_id, token_hash, salt, status, expires_at, consumed_at, consumed_device_id, created_at, updated_at
             FROM cloud_bootstrap_challenges
             WHERE id = ?1",
        )?;

        let mut rows = stmt.query(params![id])?;
        if let Some(row) = rows.next()? {
            let status_str: String = row.get(6)?;
            let status = CloudBootstrapChallengeStatus::from_str(&status_str)
                .unwrap_or(CloudBootstrapChallengeStatus::Expired);
            Ok(Some(CloudBootstrapChallenge {
                id: row.get(0)?,
                merchant_account_id: row.get(1)?,
                business_id: row.get(2)?,
                owner_user_id: row.get(3)?,
                token_hash: row.get(4)?,
                salt: row.get(5)?,
                status,
                expires_at: row.get(7)?,
                consumed_at: row.get(8)?,
                consumed_device_id: row.get(9)?,
                created_at: row.get(10)?,
                updated_at: row.get(11)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn get_pending_bootstrap_challenge_by_merchant(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
    ) -> Result<Option<CloudBootstrapChallenge>, CloudError> {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_account_id, business_id, owner_user_id, token_hash, salt, status, expires_at, consumed_at, consumed_device_id, created_at, updated_at
             FROM cloud_bootstrap_challenges
             WHERE merchant_account_id = ?1 AND status = 'PENDING'
             ORDER BY created_at DESC LIMIT 1",
        )?;

        let mut rows = stmt.query(params![merchant_account_id])?;
        if let Some(row) = rows.next()? {
            let status_str: String = row.get(6)?;
            let status = CloudBootstrapChallengeStatus::from_str(&status_str)
                .unwrap_or(CloudBootstrapChallengeStatus::Pending);
            Ok(Some(CloudBootstrapChallenge {
                id: row.get(0)?,
                merchant_account_id: row.get(1)?,
                business_id: row.get(2)?,
                owner_user_id: row.get(3)?,
                token_hash: row.get(4)?,
                salt: row.get(5)?,
                status,
                expires_at: row.get(7)?,
                consumed_at: row.get(8)?,
                consumed_device_id: row.get(9)?,
                created_at: row.get(10)?,
                updated_at: row.get(11)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn consume_bootstrap_challenge_atomically(
        &self,
        conn: &Connection,
        id: &str,
        consumed_device_id: &str,
        now: &str,
    ) -> Result<bool, CloudError> {
        let updated = conn.execute(
            "UPDATE cloud_bootstrap_challenges
             SET status = 'CONSUMED', consumed_at = ?1, consumed_device_id = ?2, updated_at = ?1
             WHERE id = ?3 AND status = 'PENDING' AND expires_at > ?1",
            params![now, consumed_device_id, id],
        )?;
        Ok(updated > 0)
    }

    pub fn revoke_bootstrap_challenge(
        &self,
        conn: &Connection,
        id: &str,
        now: &str,
    ) -> Result<(), CloudError> {
        conn.execute(
            "UPDATE cloud_bootstrap_challenges
             SET status = 'REVOKED', updated_at = ?1
             WHERE id = ?2 AND status = 'PENDING'",
            params![now, id],
        )?;
        Ok(())
    }

    pub fn claim_bootstrap_device_enrollment_atomic(
        &self,
        conn: &Connection,
        token: &str,
        merchant_account_id: &str,
        device_name: &str,
        device_type: CloudDeviceType,
        public_key: &str,
        now: &str,
        client_ip: Option<&str>,
    ) -> Result<ClaimBootstrapResponse, CloudError> {
        conn.execute("BEGIN IMMEDIATE", [])?;

        let res = (|| -> Result<ClaimBootstrapResponse, CloudError> {
            // 1. Merchant Account Existence and Status
            let mut acct_stmt = conn.prepare(
                "SELECT id, name, status, created_at, updated_at
                 FROM cloud_merchant_accounts
                 WHERE id = ?1",
            )?;
            let mut acct_rows = acct_stmt.query(params![merchant_account_id])?;
            let merchant_account = match acct_rows.next()? {
                Some(row) => {
                    let status_str: String = row.get(2)?;
                    let status = CloudMerchantAccountStatus::from_str(&status_str)
                        .unwrap_or(CloudMerchantAccountStatus::Active);
                    if status != CloudMerchantAccountStatus::Active {
                        return Err(CloudError::Unauthorized(
                            "Invalid, expired, or consumed bootstrap token".to_string(),
                        ));
                    }
                    CloudMerchantAccount {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        status,
                        created_at: row.get(3)?,
                        updated_at: row.get(4)?,
                    }
                }
                None => {
                    return Err(CloudError::Unauthorized(
                        "Invalid, expired, or consumed bootstrap token".to_string(),
                    ));
                }
            };

            // 2. Pending Challenge Lookup
            let mut chal_stmt = conn.prepare(
                "SELECT id, merchant_account_id, business_id, owner_user_id, token_hash, salt, status, expires_at, consumed_at, consumed_device_id, created_at, updated_at
                 FROM cloud_bootstrap_challenges
                 WHERE merchant_account_id = ?1 AND status = 'PENDING'
                 ORDER BY created_at DESC LIMIT 1",
            )?;
            let mut chal_rows = chal_stmt.query(params![merchant_account_id])?;
            let challenge = match chal_rows.next()? {
                Some(row) => {
                    let status_str: String = row.get(6)?;
                    let status = CloudBootstrapChallengeStatus::from_str(&status_str)
                        .unwrap_or(CloudBootstrapChallengeStatus::Expired);
                    CloudBootstrapChallenge {
                        id: row.get(0)?,
                        merchant_account_id: row.get(1)?,
                        business_id: row.get(2)?,
                        owner_user_id: row.get(3)?,
                        token_hash: row.get(4)?,
                        salt: row.get(5)?,
                        status,
                        expires_at: row.get(7)?,
                        consumed_at: row.get(8)?,
                        consumed_device_id: row.get(9)?,
                        created_at: row.get(10)?,
                        updated_at: row.get(11)?,
                    }
                }
                None => {
                    return Err(CloudError::Unauthorized(
                        "Invalid, expired, or consumed bootstrap token".to_string(),
                    ));
                }
            };

            // 3. Expiration Check
            if challenge.expires_at.as_str() <= now {
                conn.execute(
                    "UPDATE cloud_bootstrap_challenges SET status = 'EXPIRED', updated_at = ?1 WHERE id = ?2",
                    params![now, challenge.id],
                )?;
                return Err(CloudError::Unauthorized(
                    "Bootstrap authorization token has expired".to_string(),
                ));
            }

            // 4. Token Cryptographic Hash Match
            let computed_hash = crate::cloud::crypto::hash_bootstrap_token(token, &challenge.salt);
            if computed_hash != challenge.token_hash {
                return Err(CloudError::Unauthorized(
                    "Invalid, expired, or consumed bootstrap token".to_string(),
                ));
            }

            // 5. Public Key Format & Curve Point Validation (Ed25519)
            crate::cloud::crypto::parse_verifying_key_hex(public_key)
                .map_err(|e| CloudError::BadRequest(format!("Invalid device public key: {}", e)))?;

            // 6. Overwrite Protection: public_key must not belong to another active device
            let has_pk_col =
                crate::db::migration::column_exists(conn, "cloud_devices", "public_key")
                    .unwrap_or(false);
            if has_pk_col {
                let key_count: i64 = conn.query_row(
                    "SELECT COUNT(*) FROM cloud_devices WHERE public_key = ?1 AND status != 'REVOKED'",
                    params![public_key],
                    |r| r.get(0),
                )?;
                if key_count > 0 {
                    return Err(CloudError::Conflict(
                        "Public key is already enrolled to an existing device".to_string(),
                    ));
                }
            }

            // 7. Primary Business Verification
            let mut biz_stmt = conn.prepare(
                "SELECT id, merchant_account_id, name, status, created_at, updated_at
                 FROM cloud_businesses
                 WHERE id = ?1 AND merchant_account_id = ?2",
            )?;
            let mut biz_rows =
                biz_stmt.query(params![challenge.business_id, merchant_account_id])?;
            let business = match biz_rows.next()? {
                Some(row) => {
                    let status_str: String = row.get(3)?;
                    let status = CloudBusinessStatus::from_str(&status_str)
                        .unwrap_or(CloudBusinessStatus::Active);
                    if status != CloudBusinessStatus::Active {
                        return Err(CloudError::BadRequest(
                            "Associated business is not active".to_string(),
                        ));
                    }
                    CloudBusiness {
                        id: row.get(0)?,
                        merchant_account_id: row.get(1)?,
                        name: row.get(2)?,
                        status,
                        created_at: row.get(4)?,
                        updated_at: row.get(5)?,
                    }
                }
                None => {
                    return Err(CloudError::NotFound(
                        "Associated business not found".to_string(),
                    ));
                }
            };

            // 8. Owner User Identity Verification
            let owner_count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM cloud_business_users
                 WHERE merchant_account_id = ?1 AND business_id = ?2 AND user_id = ?3 AND role = 'OWNER' AND status = 'ACTIVE'",
                params![merchant_account_id, challenge.business_id, challenge.owner_user_id],
                |r| r.get(0),
            )?;
            if owner_count == 0 {
                return Err(CloudError::BadRequest(
                    "Owner identity verification failed for bootstrap authorization".to_string(),
                ));
            }

            // 9. Device Creation
            let has_device_role =
                crate::db::migration::column_exists(conn, "cloud_devices", "device_role")
                    .unwrap_or(false);
            let device_id = crate::cloud::crypto::generate_entity_id("cdev");
            let device = CloudDevice {
                id: device_id.clone(),
                merchant_account_id: merchant_account_id.to_string(),
                device_type,
                device_name: device_name.to_string(),
                status: CloudDeviceStatus::Active,
                last_authenticated_at: Some(now.to_string()),
                last_seen_at: Some(now.to_string()),
                created_at: now.to_string(),
                updated_at: now.to_string(),
                public_key: Some(public_key.to_string()),
                device_role: Some(CloudUserRole::Owner),
            };

            if has_pk_col && has_device_role {
                conn.execute(
                    "INSERT INTO cloud_devices (id, merchant_account_id, device_type, device_name, status, last_authenticated_at, last_seen_at, created_at, updated_at, public_key, device_role)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                    params![
                        device.id,
                        device.merchant_account_id,
                        device.device_type.as_str(),
                        device.device_name,
                        device.status.as_str(),
                        device.last_authenticated_at,
                        device.last_seen_at,
                        device.created_at,
                        device.updated_at,
                        device.public_key,
                        device.device_role.map(|r| r.as_str().to_string()),
                    ],
                )?;
            } else if has_pk_col {
                conn.execute(
                    "INSERT INTO cloud_devices (id, merchant_account_id, device_type, device_name, status, last_authenticated_at, last_seen_at, created_at, updated_at, public_key)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        device.id,
                        device.merchant_account_id,
                        device.device_type.as_str(),
                        device.device_name,
                        device.status.as_str(),
                        device.last_authenticated_at,
                        device.last_seen_at,
                        device.created_at,
                        device.updated_at,
                        device.public_key,
                    ],
                )?;
            } else {
                conn.execute(
                    "INSERT INTO cloud_devices (id, merchant_account_id, device_type, device_name, status, last_authenticated_at, last_seen_at, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        device.id,
                        device.merchant_account_id,
                        device.device_type.as_str(),
                        device.device_name,
                        device.status.as_str(),
                        device.last_authenticated_at,
                        device.last_seen_at,
                        device.created_at,
                        device.updated_at,
                    ],
                )?;
            }

            // 10. Atomic Challenge Consumption
            let updated = conn.execute(
                "UPDATE cloud_bootstrap_challenges
                 SET status = 'CONSUMED', consumed_at = ?1, consumed_device_id = ?2, updated_at = ?1
                 WHERE id = ?3 AND status = 'PENDING' AND expires_at > ?1",
                params![now, device_id, challenge.id],
            )?;
            if updated == 0 {
                return Err(CloudError::Conflict(
                    "Bootstrap authorization has already been consumed or has expired".to_string(),
                ));
            }

            // 11. Transactional Audit Log
            let audit_id = crate::cloud::crypto::generate_entity_id("caud");
            let details = format!(
                "Initial device '{}' ({}) successfully enrolled via bootstrap authorization for owner '{}'",
                device_name, device_id, challenge.owner_user_id
            );
            conn.execute(
                "INSERT INTO cloud_audit_logs (id, merchant_account_id, actor_user_id, device_id, action, entity_type, entity_id, details, ip_address, created_at)
                 VALUES (?1, ?2, ?3, ?4, 'DEVICE_BOOTSTRAPPED', 'DEVICE', ?4, ?5, ?6, ?7)",
                params![
                    audit_id,
                    merchant_account_id,
                    challenge.owner_user_id,
                    device_id,
                    details,
                    client_ip,
                    now,
                ],
            )?;

            Ok(ClaimBootstrapResponse {
                device,
                merchant_account,
                business,
                owner_user_id: challenge.owner_user_id,
            })
        })();

        match res {
            Ok(resp) => {
                if let Err(commit_err) = conn.execute("COMMIT", []) {
                    let _ = conn.execute("ROLLBACK", []);
                    Err(CloudError::DatabaseError(format!(
                        "Failed to commit bootstrap claim transaction: {}",
                        commit_err
                    )))
                } else {
                    Ok(resp)
                }
            }
            Err(e) => {
                let _ = conn.execute("ROLLBACK", []);
                Err(e)
            }
        }
    }

    // ============================================================================================
    // PAIRING CHALLENGES
    // ============================================================================================

    pub fn create_pairing_challenge(
        &self,
        conn: &Connection,
        challenge: &CloudPairingChallenge,
    ) -> Result<(), CloudError> {
        conn.execute(
            "INSERT INTO cloud_device_pairing_challenges (id, merchant_account_id, pairing_pin_hash, pairing_token_hash, salt, target_device_name, target_device_type, status, attempts, max_attempts, expires_at, approved_by_user_id, approved_at, consumed_device_id, consumed_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
            params![
                challenge.id,
                challenge.merchant_account_id,
                challenge.pairing_pin_hash,
                challenge.pairing_token_hash,
                challenge.salt,
                challenge.target_device_name,
                challenge.target_device_type.as_str(),
                challenge.status.as_str(),
                challenge.attempts,
                challenge.max_attempts,
                challenge.expires_at,
                challenge.approved_by_user_id,
                challenge.approved_at,
                challenge.consumed_device_id,
                challenge.consumed_at,
                challenge.created_at,
                challenge.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_pairing_challenge_by_id(
        &self,
        conn: &Connection,
        id: &str,
    ) -> Result<Option<CloudPairingChallenge>, CloudError> {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_account_id, pairing_pin_hash, pairing_token_hash, salt, target_device_name, target_device_type, status, attempts, max_attempts, expires_at, approved_by_user_id, approved_at, consumed_device_id, consumed_at, created_at, updated_at
             FROM cloud_device_pairing_challenges
             WHERE id = ?1",
        )?;

        let mut rows = stmt.query(params![id])?;
        if let Some(row) = rows.next()? {
            let type_str: String = row.get(6)?;
            let status_str: String = row.get(7)?;
            let target_device_type =
                CloudDeviceType::from_str(&type_str).unwrap_or(CloudDeviceType::Desktop);
            let status = CloudPairingChallengeStatus::from_str(&status_str)
                .unwrap_or(CloudPairingChallengeStatus::Expired);

            Ok(Some(CloudPairingChallenge {
                id: row.get(0)?,
                merchant_account_id: row.get(1)?,
                pairing_pin_hash: row.get(2)?,
                pairing_token_hash: row.get(3)?,
                salt: row.get(4)?,
                target_device_name: row.get(5)?,
                target_device_type,
                status,
                attempts: row.get(8)?,
                max_attempts: row.get(9)?,
                expires_at: row.get(10)?,
                approved_by_user_id: row.get(11)?,
                approved_at: row.get(12)?,
                consumed_device_id: row.get(13)?,
                consumed_at: row.get(14)?,
                created_at: row.get(15)?,
                updated_at: row.get(16)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn update_pairing_challenge_status(
        &self,
        conn: &Connection,
        id: &str,
        status: CloudPairingChallengeStatus,
        approved_by_user_id: Option<&str>,
        now: &str,
    ) -> Result<(), CloudError> {
        conn.execute(
            "UPDATE cloud_device_pairing_challenges
             SET status = ?1, approved_by_user_id = ?2, approved_at = CASE WHEN ?1 = 'APPROVED' THEN ?3 ELSE approved_at END, updated_at = ?3
             WHERE id = ?4",
            params![status.as_str(), approved_by_user_id, now, id],
        )?;
        Ok(())
    }

    pub fn update_pairing_challenge_attempts(
        &self,
        conn: &Connection,
        id: &str,
        attempts: u32,
        new_status: Option<CloudPairingChallengeStatus>,
        now: &str,
    ) -> Result<(), CloudError> {
        if let Some(status) = new_status {
            conn.execute(
                "UPDATE cloud_device_pairing_challenges
                 SET attempts = ?1, status = ?2, updated_at = ?3
                 WHERE id = ?4",
                params![attempts, status.as_str(), now, id],
            )?;
        } else {
            conn.execute(
                "UPDATE cloud_device_pairing_challenges
                 SET attempts = ?1, updated_at = ?2
                 WHERE id = ?3",
                params![attempts, now, id],
            )?;
        }
        Ok(())
    }

    pub fn consume_pairing_challenge_atomically(
        &self,
        conn: &Connection,
        id: &str,
        consumed_device_id: &str,
        now: &str,
    ) -> Result<bool, CloudError> {
        let updated = conn.execute(
            "UPDATE cloud_device_pairing_challenges
             SET status = 'CONSUMED', consumed_at = ?1, consumed_device_id = ?2, updated_at = ?1
             WHERE id = ?3 AND status = 'APPROVED' AND expires_at > ?1",
            params![now, consumed_device_id, id],
        )?;
        Ok(updated > 0)
    }

    /// Transactionally claims an approved pairing challenge (FIX 2 & FIX 3).
    /// Atomically validates challenge, checks public key uniqueness, creates device,
    /// consumes challenge, and writes audit record in a single BEGIN IMMEDIATE transaction.
    pub fn claim_device_pairing_atomic(
        &self,
        conn: &Connection,
        challenge_id: &str,
        token: &str,
        public_key: &str,
        now: &str,
        client_ip: Option<&str>,
    ) -> Result<CloudPairingClaimResponse, CloudError> {
        conn.execute("BEGIN IMMEDIATE", [])?;

        let res = (|| -> Result<CloudPairingClaimResponse, CloudError> {
            // 1. Validate public key format and curve point
            crate::cloud::crypto::parse_verifying_key_hex(public_key)
                .map_err(|e| CloudError::BadRequest(format!("Invalid public key: {}", e)))?;

            // 2. Fetch pairing challenge
            let mut chal_stmt = conn.prepare(
                "SELECT id, merchant_account_id, pairing_pin_hash, pairing_token_hash, salt, target_device_name, target_device_type, status, attempts, max_attempts, expires_at, approved_by_user_id, approved_at, consumed_device_id, consumed_at, created_at, updated_at
                 FROM cloud_device_pairing_challenges
                 WHERE id = ?1",
            )?;
            let mut chal_rows = chal_stmt.query(params![challenge_id])?;
            let challenge = match chal_rows.next()? {
                Some(row) => {
                    let type_str: String = row.get(6)?;
                    let status_str: String = row.get(7)?;
                    let target_device_type =
                        CloudDeviceType::from_str(&type_str).unwrap_or(CloudDeviceType::Desktop);
                    let status = CloudPairingChallengeStatus::from_str(&status_str)
                        .unwrap_or(CloudPairingChallengeStatus::Expired);
                    CloudPairingChallenge {
                        id: row.get(0)?,
                        merchant_account_id: row.get(1)?,
                        pairing_pin_hash: row.get(2)?,
                        pairing_token_hash: row.get(3)?,
                        salt: row.get(4)?,
                        target_device_name: row.get(5)?,
                        target_device_type,
                        status,
                        attempts: row.get(8)?,
                        max_attempts: row.get(9)?,
                        expires_at: row.get(10)?,
                        approved_by_user_id: row.get(11)?,
                        approved_at: row.get(12)?,
                        consumed_device_id: row.get(13)?,
                        consumed_at: row.get(14)?,
                        created_at: row.get(15)?,
                        updated_at: row.get(16)?,
                    }
                }
                None => {
                    return Err(CloudError::NotFound(format!(
                        "Pairing challenge '{}' not found",
                        challenge_id
                    )));
                }
            };

            // 3. Status must be APPROVED
            if challenge.status != CloudPairingChallengeStatus::Approved {
                return Err(CloudError::BadRequest(format!(
                    "Pairing challenge cannot be claimed in '{}' status (must be APPROVED)",
                    challenge.status.as_str()
                )));
            }

            // 4. Check expiry
            if challenge.expires_at.as_str() <= now {
                conn.execute(
                    "UPDATE cloud_device_pairing_challenges SET status = 'EXPIRED', updated_at = ?1 WHERE id = ?2",
                    params![now, challenge.id],
                )?;
                return Err(CloudError::BadRequest(
                    "Pairing challenge has expired".to_string(),
                ));
            }

            // 5. Verify pairing token hash
            let expected_token_hash =
                crate::cloud::crypto::hash_pairing_token(&challenge.salt, challenge_id, token);
            if challenge.pairing_token_hash != expected_token_hash {
                return Err(CloudError::Unauthorized(
                    "Invalid pairing token".to_string(),
                ));
            }

            // 6. Verify merchant account exists and is ACTIVE
            let mut acct_stmt = conn.prepare(
                "SELECT id, name, status, created_at, updated_at FROM cloud_merchant_accounts WHERE id = ?1",
            )?;
            let mut acct_rows = acct_stmt.query(params![challenge.merchant_account_id])?;
            let merchant = match acct_rows.next()? {
                Some(row) => {
                    let status_str: String = row.get(2)?;
                    let status = CloudMerchantAccountStatus::from_str(&status_str)
                        .unwrap_or(CloudMerchantAccountStatus::Active);
                    if status != CloudMerchantAccountStatus::Active {
                        return Err(CloudError::AccountInactive(format!(
                            "Merchant account '{}' is not active",
                            challenge.merchant_account_id
                        )));
                    }
                    CloudMerchantAccount {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        status,
                        created_at: row.get(3)?,
                        updated_at: row.get(4)?,
                    }
                }
                None => {
                    return Err(CloudError::NotFound(format!(
                        "Merchant account '{}' not found",
                        challenge.merchant_account_id
                    )));
                }
            };

            // 7. Verify active business exists
            let mut biz_stmt = conn.prepare(
                "SELECT id, merchant_account_id, name, status, created_at, updated_at FROM cloud_businesses WHERE merchant_account_id = ?1 AND status = 'ACTIVE' LIMIT 1",
            )?;
            let mut biz_rows = biz_stmt.query(params![challenge.merchant_account_id])?;
            let business = match biz_rows.next()? {
                Some(row) => CloudBusiness {
                    id: row.get(0)?,
                    merchant_account_id: row.get(1)?,
                    name: row.get(2)?,
                    status: CloudBusinessStatus::Active,
                    created_at: row.get(4)?,
                    updated_at: row.get(5)?,
                },
                None => {
                    return Err(CloudError::NotFound(format!(
                        "No active business found for merchant '{}'",
                        challenge.merchant_account_id
                    )));
                }
            };

            // 8. Public-Key Uniqueness Check (FIX 3): Reject if public key is already enrolled to an active device
            let has_pk_col =
                crate::db::migration::column_exists(conn, "cloud_devices", "public_key")
                    .unwrap_or(false);
            if has_pk_col {
                let key_count: i64 = conn.query_row(
                    "SELECT COUNT(*) FROM cloud_devices WHERE public_key = ?1 AND status != 'REVOKED'",
                    params![public_key],
                    |r| r.get(0),
                )?;
                if key_count > 0 {
                    return Err(CloudError::Conflict(
                        "Public key is already enrolled to an existing device".to_string(),
                    ));
                }
            }

            // 9. Register Target Device (FIX 2)
            let has_device_role =
                crate::db::migration::column_exists(conn, "cloud_devices", "device_role")
                    .unwrap_or(false);
            let device_id = crate::cloud::crypto::generate_entity_id("cdev");
            let device = CloudDevice {
                id: device_id.clone(),
                merchant_account_id: challenge.merchant_account_id.clone(),
                device_type: challenge.target_device_type,
                device_name: challenge.target_device_name.clone(),
                status: CloudDeviceStatus::Active,
                last_authenticated_at: Some(now.to_string()),
                last_seen_at: Some(now.to_string()),
                created_at: now.to_string(),
                updated_at: now.to_string(),
                public_key: Some(public_key.to_string()),
                device_role: Some(CloudUserRole::Employee),
            };

            if has_pk_col && has_device_role {
                conn.execute(
                    "INSERT INTO cloud_devices (id, merchant_account_id, device_type, device_name, status, last_authenticated_at, last_seen_at, created_at, updated_at, public_key, device_role)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                    params![
                        device.id,
                        device.merchant_account_id,
                        device.device_type.as_str(),
                        device.device_name,
                        device.status.as_str(),
                        device.last_authenticated_at,
                        device.last_seen_at,
                        device.created_at,
                        device.updated_at,
                        device.public_key,
                        device.device_role.map(|r| r.as_str().to_string()),
                    ],
                )?;
            } else if has_pk_col {
                conn.execute(
                    "INSERT INTO cloud_devices (id, merchant_account_id, device_type, device_name, status, last_authenticated_at, last_seen_at, created_at, updated_at, public_key)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        device.id,
                        device.merchant_account_id,
                        device.device_type.as_str(),
                        device.device_name,
                        device.status.as_str(),
                        device.last_authenticated_at,
                        device.last_seen_at,
                        device.created_at,
                        device.updated_at,
                        device.public_key,
                    ],
                )?;
            } else {
                conn.execute(
                    "INSERT INTO cloud_devices (id, merchant_account_id, device_type, device_name, status, last_authenticated_at, last_seen_at, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        device.id,
                        device.merchant_account_id,
                        device.device_type.as_str(),
                        device.device_name,
                        device.status.as_str(),
                        device.last_authenticated_at,
                        device.last_seen_at,
                        device.created_at,
                        device.updated_at,
                    ],
                )?;
            }

            // 10. Atomic Challenge Consumption (FIX 2)
            let updated = conn.execute(
                "UPDATE cloud_device_pairing_challenges
                 SET status = 'CONSUMED', consumed_at = ?1, consumed_device_id = ?2, updated_at = ?1
                 WHERE id = ?3 AND status = 'APPROVED' AND expires_at > ?1",
                params![now, device_id, challenge.id],
            )?;
            if updated == 0 {
                return Err(CloudError::Conflict(
                    "Pairing challenge was already consumed or is no longer valid".to_string(),
                ));
            }

            // 11. Transactional Audit Log (FIX 2)
            let audit_id = crate::cloud::crypto::generate_entity_id("caud");
            let details = format!("Paired device '{}'", challenge.target_device_name);
            conn.execute(
                "INSERT INTO cloud_audit_logs (id, merchant_account_id, actor_user_id, device_id, action, entity_type, entity_id, details, ip_address, created_at)
                 VALUES (?1, ?2, ?3, ?4, 'DEVICE_PAIRING_CLAIMED', 'DEVICE', ?4, ?5, ?6, ?7)",
                params![
                    audit_id,
                    challenge.merchant_account_id,
                    challenge.approved_by_user_id,
                    device_id,
                    details,
                    client_ip,
                    now,
                ],
            )?;

            Ok(CloudPairingClaimResponse {
                device,
                merchant_account: merchant,
                business,
            })
        })();

        match res {
            Ok(resp) => {
                if let Err(commit_err) = conn.execute("COMMIT", []) {
                    let _ = conn.execute("ROLLBACK", []);
                    Err(CloudError::DatabaseError(format!(
                        "Failed to commit pairing claim: {}",
                        commit_err
                    )))
                } else {
                    Ok(resp)
                }
            }
            Err(e) => {
                let _ = conn.execute("ROLLBACK", []);
                Err(e)
            }
        }
    }

    // ============================================================================================
    // AUTH CHALLENGES
    // ============================================================================================

    pub fn create_auth_challenge(
        &self,
        conn: &Connection,
        challenge: &CloudAuthChallenge,
    ) -> Result<(), CloudError> {
        conn.execute(
            "INSERT INTO cloud_auth_challenges (id, challenge, merchant_account_id, device_id, user_id, status, expires_at, consumed_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                challenge.id,
                challenge.challenge,
                challenge.merchant_account_id,
                challenge.device_id,
                challenge.user_id,
                challenge.status.as_str(),
                challenge.expires_at,
                challenge.consumed_at,
                challenge.created_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_auth_challenge(
        &self,
        conn: &Connection,
        challenge: &str,
    ) -> Result<Option<CloudAuthChallenge>, CloudError> {
        let mut stmt = conn.prepare(
            "SELECT id, challenge, merchant_account_id, device_id, user_id, status, expires_at, consumed_at, created_at
             FROM cloud_auth_challenges
             WHERE challenge = ?1",
        )?;

        let mut rows = stmt.query(params![challenge])?;
        if let Some(row) = rows.next()? {
            let status_str: String = row.get(5)?;
            let status = CloudAuthChallengeStatus::from_str(&status_str)
                .unwrap_or(CloudAuthChallengeStatus::Expired);

            Ok(Some(CloudAuthChallenge {
                id: row.get(0)?,
                challenge: row.get(1)?,
                merchant_account_id: row.get(2)?,
                device_id: row.get(3)?,
                user_id: row.get(4)?,
                status,
                expires_at: row.get(6)?,
                consumed_at: row.get(7)?,
                created_at: row.get(8)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn consume_auth_challenge_atomically(
        &self,
        conn: &Connection,
        challenge: &str,
        merchant_account_id: &str,
        device_id: &str,
        now: &str,
    ) -> Result<bool, CloudError> {
        let updated = conn.execute(
            "UPDATE cloud_auth_challenges
             SET status = 'CONSUMED', consumed_at = ?1
             WHERE challenge = ?2 AND merchant_account_id = ?3 AND device_id = ?4 AND status = 'PENDING' AND expires_at > ?1",
            params![now, challenge, merchant_account_id, device_id],
        )?;
        Ok(updated > 0)
    }

    /// Atomically validates challenge, device, merchant account, business, and user identity,
    /// verifies user binding, enforces privilege escalation boundaries, consumes the challenge,
    /// issues a session with authoritative role, updates device timestamps, and logs audit event
    /// within a single SQLite BEGIN IMMEDIATE transaction.
    pub fn authenticate_with_challenge_atomic(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        device_id: &str,
        challenge_nonce: &str,
        user_id: &str,
        password: Option<&str>,
        client_ip: Option<&str>,
        now: &str,
    ) -> Result<(String, CloudSession, CloudBusinessUser), CloudError> {
        conn.execute("BEGIN IMMEDIATE", [])?;

        let res = (|| -> Result<(String, CloudSession, CloudBusinessUser), CloudError> {
            // 1. Re-validate challenge in database within transaction
            let mut stmt = conn.prepare(
                "SELECT status, expires_at, user_id FROM cloud_auth_challenges
                 WHERE challenge = ?1 AND merchant_account_id = ?2 AND device_id = ?3",
            )?;
            let (status_str, expires_at, challenge_user_id): (String, String, String) = stmt
                .query_row(params![challenge_nonce, merchant_account_id, device_id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })
                .map_err(|_| {
                    CloudError::Unauthorized("Invalid or expired authentication challenge".to_string())
                })?;

            if status_str != "PENDING" {
                return Err(CloudError::Unauthorized(
                    "Authentication challenge has already been consumed".to_string(),
                ));
            }

            if expires_at.as_str() <= now {
                return Err(CloudError::Unauthorized(
                    "Authentication challenge has expired".to_string(),
                ));
            }

            // 2. Re-validate merchant account status
            let mut merch_stmt = conn.prepare(
                "SELECT status FROM cloud_merchant_accounts WHERE id = ?1",
            )?;
            let merch_status: String = merch_stmt
                .query_row(params![merchant_account_id], |r| r.get(0))
                .map_err(|_| {
                    CloudError::NotFound(format!("Merchant account '{}' not found", merchant_account_id))
                })?;

            if merch_status != "ACTIVE" {
                return Err(CloudError::AccountInactive(format!(
                    "Merchant account '{}' is not active",
                    merchant_account_id
                )));
            }

            // 3. Re-validate device status and device role
            let has_device_role =
                crate::db::migration::column_exists(conn, "cloud_devices", "device_role")
                    .unwrap_or(false);
            let (dev_status, dev_role_str): (String, Option<String>) = if has_device_role {
                let mut dev_stmt = conn.prepare(
                    "SELECT status, device_role FROM cloud_devices WHERE id = ?1 AND merchant_account_id = ?2",
                )?;
                dev_stmt.query_row(params![device_id, merchant_account_id], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
            } else {
                let mut dev_stmt = conn.prepare(
                    "SELECT status, NULL FROM cloud_devices WHERE id = ?1 AND merchant_account_id = ?2",
                )?;
                dev_stmt.query_row(params![device_id, merchant_account_id], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
            }.map_err(|_| {
                CloudError::NotFound(format!("Device '{}' not found", device_id))
            })?;

            if dev_status != "ACTIVE" {
                return Err(CloudError::Forbidden("Device is not active".to_string()));
            }

            let dev_role = dev_role_str.as_deref().and_then(CloudUserRole::from_str);

            // 4. Re-validate user existence, merchant membership, active business membership, and active user status
            let has_pwd_col = crate::db::migration::column_exists(conn, "cloud_business_users", "password_hash")
                .unwrap_or(false);
            let (u_id, u_maid, u_bid, u_uid, u_role_str, u_status_str, u_created, u_updated, b_status, pwd_hash_opt, failed_attempts, locked_until_opt): (
                String, String, String, String, String, String, String, String, String, Option<String>, u32, Option<String>
            ) = if has_pwd_col {
                let mut user_stmt = conn.prepare(
                    "SELECT u.id, u.merchant_account_id, u.business_id, u.user_id, u.role, u.status, u.created_at, u.updated_at, b.status, u.password_hash, u.failed_auth_attempts, u.locked_until
                     FROM cloud_business_users u
                     JOIN cloud_businesses b ON u.business_id = b.id
                     WHERE (u.id = ?1 OR u.user_id = ?1) AND u.merchant_account_id = ?2",
                )?;
                user_stmt.query_row(params![user_id, merchant_account_id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get::<_, Option<u32>>(10)?.unwrap_or(0), r.get(11)?))
                })
            } else {
                let mut user_stmt = conn.prepare(
                    "SELECT u.id, u.merchant_account_id, u.business_id, u.user_id, u.role, u.status, u.created_at, u.updated_at, b.status, NULL, 0, NULL
                     FROM cloud_business_users u
                     JOIN cloud_businesses b ON u.business_id = b.id
                     WHERE (u.id = ?1 OR u.user_id = ?1) AND u.merchant_account_id = ?2",
                )?;
                user_stmt.query_row(params![user_id, merchant_account_id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get::<_, Option<u32>>(10)?.unwrap_or(0), r.get(11)?))
                })
            }.map_err(|_| {
                CloudError::NotFound(format!("Business user '{}' not found in merchant account", user_id))
            })?;

            // Bind challenge strictly to intended user identity (must match canonical user id or business user_id)
            if challenge_user_id != u_id && challenge_user_id != u_uid {
                return Err(CloudError::Unauthorized(
                    "Challenge was not issued for the specified user".to_string(),
                ));
            }

            if b_status != "ACTIVE" {
                return Err(CloudError::BusinessInactive("User's business is not active".to_string()));
            }

            if u_status_str != "ACTIVE" {
                return Err(CloudError::UserInactive("User account is disabled or inactive".to_string()));
            }

            // Check if user is currently locked out
            if let Some(until) = &locked_until_opt {
                if until.as_str() > now {
                    return Err(CloudError::Unauthorized(format!(
                        "User account is temporarily locked due to repeated failed login attempts until {}",
                        until
                    )));
                }
            }

            // Human user credential verification:
            // Every cloud session creation requires BOTH valid human password and Ed25519 device proof.
            // Accounts without an enrolled password hash (legacy accounts) must FAIL CLOSED.
            let stored_hash = match &pwd_hash_opt {
                Some(h) if !h.trim().is_empty() => h.as_str(),
                _ => {
                    return Err(CloudError::Unauthorized(
                        "User account has no cloud password enrolled. Credential enrollment by merchant Owner is required before cloud access.".to_string(),
                    ));
                }
            };

            let supplied_pwd = match password {
                Some(p) if !p.trim().is_empty() => p.trim(),
                _ => {
                    return Err(CloudError::Unauthorized(
                        "Missing human user credential. Cloud sessions require both valid human user authentication and Ed25519 device proof.".to_string(),
                    ));
                }
            };

            let is_valid = crate::auth::password::verify_password(supplied_pwd, stored_hash)
                .map_err(|e| CloudError::Internal(format!("Cryptographic password verification error: {}", e)))?;

            if !is_valid {
                let new_failed = failed_attempts + 1;
                let new_locked = if new_failed >= 5 {
                    Some(crate::cloud::crypto::expires_at_iso(900)) // 15-minute temporary lockout
                } else {
                    None
                };

                if has_pwd_col {
                    conn.execute(
                        "UPDATE cloud_business_users SET failed_auth_attempts = ?1, locked_until = ?2, updated_at = ?3 WHERE id = ?4",
                        params![new_failed, new_locked, now, u_id],
                    )?;
                }

                let audit_action = if new_failed >= 5 { "USER_AUTH_LOCKOUT" } else { "USER_AUTH_FAILED" };
                let audit_id = crate::cloud::crypto::generate_entity_id("caud");
                conn.execute(
                    "INSERT INTO cloud_audit_logs (id, merchant_account_id, actor_user_id, device_id, action, entity_type, entity_id, details, ip_address, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, 'USER', ?3, ?6, ?7, ?8)",
                    params![
                        audit_id,
                        merchant_account_id,
                        u_id,
                        device_id,
                        audit_action,
                        if new_failed >= 5 { "Repeated failed authentication attempts; account locked" } else { "Incorrect user credential" },
                        client_ip,
                        now,
                    ],
                )?;

                let _ = conn.execute("COMMIT", []);

                if new_failed >= 5 {
                    return Err(CloudError::Unauthorized(
                        "User account is temporarily locked due to repeated failed login attempts".to_string(),
                    ));
                } else {
                    return Err(CloudError::Unauthorized("Invalid user credentials".to_string()));
                }
            }

            // Password valid: reset failed attempts if there were prior failures
            if (failed_attempts > 0 || locked_until_opt.is_some()) && has_pwd_col {
                conn.execute(
                    "UPDATE cloud_business_users SET failed_auth_attempts = 0, locked_until = NULL, updated_at = ?1 WHERE id = ?2",
                    params![now, u_id],
                )?;
            }

            let authoritative_role = CloudUserRole::from_str(&u_role_str)
                .ok_or_else(|| CloudError::Internal("Invalid role recorded in user table".to_string()))?;

            // 5. Fail-closed device-to-user role authorization boundary:
            // A device may obtain an OWNER session ONLY if its persisted device_role is explicitly OWNER.
            // device_role = EMPLOYEE must never obtain an OWNER session.
            // device_role = NULL must never obtain an OWNER session.
            if authoritative_role == CloudUserRole::Owner && dev_role != Some(CloudUserRole::Owner) {
                return Err(CloudError::Forbidden(
                    "Only devices explicitly authorized as Owner can obtain an owner session".to_string(),
                ));
            }

            // 6. Atomically consume the challenge (guarantees single-use against replay)
            let rows = conn.execute(
                "UPDATE cloud_auth_challenges
                 SET status = 'CONSUMED', consumed_at = ?1
                 WHERE challenge = ?2 AND merchant_account_id = ?3 AND device_id = ?4 AND user_id = ?5 AND status = 'PENDING' AND expires_at > ?1",
                params![now, challenge_nonce, merchant_account_id, device_id, challenge_user_id],
            )?;

            if rows == 0 {
                return Err(CloudError::Conflict(
                    "Authentication challenge was already consumed or expired".to_string(),
                ));
            }

            // 7. Generate Session Token and Hash
            let raw_token = crate::cloud::crypto::generate_cloud_token();
            let token_hash = crate::cloud::crypto::hash_cloud_token(&raw_token);
            let session_id = crate::cloud::crypto::generate_entity_id("csess");
            let expires_at_sess = crate::cloud::crypto::expires_at_iso(86_400); // 24 hours

            let session = CloudSession {
                id: session_id.clone(),
                session_token_hash: token_hash.clone(),
                merchant_account_id: merchant_account_id.to_string(),
                business_id: u_bid.clone(),
                business_user_id: u_id.clone(),
                device_id: device_id.to_string(),
                role: authoritative_role,
                status: CloudSessionStatus::Active,
                expires_at: expires_at_sess.clone(),
                revoked_at: None,
                created_at: now.to_string(),
                updated_at: now.to_string(),
            };

            conn.execute(
                "INSERT INTO cloud_sessions (id, session_token_hash, merchant_account_id, business_id, business_user_id, device_id, role, status, expires_at, revoked_at, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    session.id,
                    session.session_token_hash,
                    session.merchant_account_id,
                    session.business_id,
                    session.business_user_id,
                    session.device_id,
                    session.role.as_str(),
                    session.status.as_str(),
                    session.expires_at,
                    session.revoked_at,
                    session.created_at,
                    session.updated_at,
                ],
            )?;

            // 8. Update device timestamps
            conn.execute(
                "UPDATE cloud_devices
                 SET last_authenticated_at = ?1, last_seen_at = ?1, updated_at = ?1
                 WHERE id = ?2 AND merchant_account_id = ?3",
                params![now, device_id, merchant_account_id],
            )?;

            // 9. Record authoritative audit log in cloud_audit_logs
            let audit_id = crate::cloud::crypto::generate_entity_id("caud");
            let details = "Authenticated via Ed25519 challenge-response";
            conn.execute(
                "INSERT INTO cloud_audit_logs (id, merchant_account_id, actor_user_id, device_id, action, entity_type, entity_id, details, ip_address, created_at)
                 VALUES (?1, ?2, ?3, ?4, 'DEVICE_AUTHENTICATED', 'SESSION', ?5, ?6, ?7, ?8)",
                params![
                    audit_id,
                    merchant_account_id,
                    u_id,
                    device_id,
                    session.id,
                    details,
                    client_ip,
                    now,
                ],
            )?;

            let business_user = CloudBusinessUser {
                id: u_id,
                merchant_account_id: u_maid,
                business_id: u_bid,
                user_id: u_uid,
                role: authoritative_role,
                status: CloudBusinessUserStatus::from_str(&u_status_str)
                    .unwrap_or(CloudBusinessUserStatus::Active),
                password_hash: pwd_hash_opt,
                failed_auth_attempts: 0,
                locked_until: None,
                created_at: u_created,
                updated_at: u_updated,
            };

            Ok((raw_token, session, business_user))
        })();

        match res {
            Ok(val) => {
                if let Err(commit_err) = conn.execute("COMMIT", []) {
                    let _ = conn.execute("ROLLBACK", []);
                    Err(CloudError::DatabaseError(format!("Failed to commit authentication session: {}", commit_err)))
                } else {
                    Ok(val)
                }
            }
            Err(e) => {
                let _ = conn.execute("ROLLBACK", []);
                Err(e)
            }
        }
    }

    /// Internal test helper for creating active test sessions without HTTP bypass.
    pub fn create_test_session(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        business_id: &str,
        business_user_id: &str,
        device_id: &str,
        role: CloudUserRole,
    ) -> Result<CloudSessionAuthResponse, CloudError> {
        let now = crate::cloud::crypto::now_iso();
        let raw_token = crate::cloud::crypto::generate_cloud_token();
        let token_hash = crate::cloud::crypto::hash_cloud_token(&raw_token);
        let session_id = crate::cloud::crypto::generate_entity_id("csess");
        let expires_at = crate::cloud::crypto::expires_at_iso(86_400);

        let session = CloudSession {
            id: session_id,
            session_token_hash: token_hash,
            merchant_account_id: merchant_account_id.to_string(),
            business_id: business_id.to_string(),
            business_user_id: business_user_id.to_string(),
            device_id: device_id.to_string(),
            role,
            status: CloudSessionStatus::Active,
            expires_at,
            revoked_at: None,
            created_at: now.clone(),
            updated_at: now.clone(),
        };

        self.create_session(conn, &session)?;

        let user = self
            .get_business_user_by_id(conn, business_user_id)?
            .unwrap_or_else(|| CloudBusinessUser {
                id: business_user_id.to_string(),
                merchant_account_id: merchant_account_id.to_string(),
                business_id: business_id.to_string(),
                user_id: business_user_id.to_string(),
                role,
                status: CloudBusinessUserStatus::Active,
                password_hash: None,
                failed_auth_attempts: 0,
                locked_until: None,
                created_at: now.clone(),
                updated_at: now.clone(),
            });

        let device = self
            .get_device_by_id(conn, device_id)?
            .unwrap_or_else(|| CloudDevice {
                id: device_id.to_string(),
                merchant_account_id: merchant_account_id.to_string(),
                device_type: CloudDeviceType::Desktop,
                device_name: "Test Device".to_string(),
                status: CloudDeviceStatus::Active,
                last_authenticated_at: Some(now.clone()),
                last_seen_at: Some(now.clone()),
                created_at: now.clone(),
                updated_at: now,
                public_key: None,
                device_role: None,
            });

        Ok(CloudSessionAuthResponse {
            token: raw_token,
            session,
            user,
            device,
        })
    }
}
