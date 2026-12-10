use rusqlite::{params, Connection, OptionalExtension};

use super::error::IdentityError;
use super::models::{
    AccountStatus, Business, BusinessStatus, BusinessUser, BusinessUserRole, BusinessUserStatus,
    Device, DeviceStatus, DeviceType, MerchantAccount,
};

pub struct IdentityRepository;

impl IdentityRepository {
    pub fn new() -> Self {
        Self
    }

    // ============================================================================================
    // MERCHANT ACCOUNT
    // ============================================================================================

    pub fn create_merchant_account(
        &self,
        conn: &Connection,
        account: &MerchantAccount,
    ) -> Result<(), IdentityError> {
        let verified_int: i64 = if account.mobile_verified { 1 } else { 0 };
        conn.execute(
            "INSERT INTO merchant_accounts (id, mobile_number, mobile_verified, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                account.id,
                account.mobile_number,
                verified_int,
                account.status.as_str(),
                account.created_at,
                account.updated_at,
            ],
        )
        .map_err(|e| match e {
            rusqlite::Error::SqliteFailure(err, _) if err.extended_code == 2067 || err.extended_code == 1555 => {
                IdentityError::DuplicateMobileNumber(account.mobile_number.clone())
            }
            other => IdentityError::DatabaseError(other.to_string()),
        })?;
        Ok(())
    }

    pub fn get_merchant_account_by_id(
        &self,
        conn: &Connection,
        id: &str,
    ) -> Result<Option<MerchantAccount>, IdentityError> {
        let mut stmt = conn.prepare(
            "SELECT id, mobile_number, mobile_verified, status, created_at, updated_at
             FROM merchant_accounts WHERE id = ?1",
        )?;

        let account = stmt
            .query_row(params![id], |row| {
                let id: String = row.get(0)?;
                let mobile: String = row.get(1)?;
                let verified_int: i64 = row.get(2)?;
                let status_str: String = row.get(3)?;
                let created_at: String = row.get(4)?;
                let updated_at: String = row.get(5)?;

                Ok((id, mobile, verified_int != 0, status_str, created_at, updated_at))
            })
            .optional()?;

        match account {
            Some((id, mobile, verified, status_str, created_at, updated_at)) => {
                let status = AccountStatus::from_str(&status_str)?;
                Ok(Some(MerchantAccount {
                    id,
                    mobile_number: mobile,
                    mobile_verified: verified,
                    status,
                    created_at,
                    updated_at,
                }))
            }
            None => Ok(None),
        }
    }

    pub fn get_merchant_account_by_mobile(
        &self,
        conn: &Connection,
        mobile_number: &str,
    ) -> Result<Option<MerchantAccount>, IdentityError> {
        let mut stmt = conn.prepare(
            "SELECT id, mobile_number, mobile_verified, status, created_at, updated_at
             FROM merchant_accounts WHERE mobile_number = ?1",
        )?;

        let account = stmt
            .query_row(params![mobile_number], |row| {
                let id: String = row.get(0)?;
                let mobile: String = row.get(1)?;
                let verified_int: i64 = row.get(2)?;
                let status_str: String = row.get(3)?;
                let created_at: String = row.get(4)?;
                let updated_at: String = row.get(5)?;

                Ok((id, mobile, verified_int != 0, status_str, created_at, updated_at))
            })
            .optional()?;

        match account {
            Some((id, mobile, verified, status_str, created_at, updated_at)) => {
                let status = AccountStatus::from_str(&status_str)?;
                Ok(Some(MerchantAccount {
                    id,
                    mobile_number: mobile,
                    mobile_verified: verified,
                    status,
                    created_at,
                    updated_at,
                }))
            }
            None => Ok(None),
        }
    }

    pub fn update_merchant_account_status(
        &self,
        conn: &Connection,
        id: &str,
        status: AccountStatus,
        updated_at: &str,
    ) -> Result<bool, IdentityError> {
        let rows = conn.execute(
            "UPDATE merchant_accounts SET status = ?1, updated_at = ?2 WHERE id = ?3",
            params![status.as_str(), updated_at, id],
        )?;
        Ok(rows > 0)
    }

    // ============================================================================================
    // BUSINESS
    // ============================================================================================

    pub fn create_business(
        &self,
        conn: &Connection,
        business: &Business,
    ) -> Result<(), IdentityError> {
        conn.execute(
            "INSERT INTO businesses (id, merchant_account_id, name, phone, address, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                business.id,
                business.merchant_account_id,
                business.name,
                business.phone,
                business.address,
                business.status.as_str(),
                business.created_at,
                business.updated_at,
            ],
        )
        .map_err(|e| match e {
            rusqlite::Error::SqliteFailure(err, _) if err.extended_code == 787 => {
                IdentityError::MerchantAccountNotFound(business.merchant_account_id.clone())
            }
            other => IdentityError::DatabaseError(other.to_string()),
        })?;
        Ok(())
    }

    pub fn get_business_by_id(
        &self,
        conn: &Connection,
        id: &str,
    ) -> Result<Option<Business>, IdentityError> {
        let mut stmt = conn.prepare(
            "SELECT id, COALESCE(merchant_account_id, ''), name, phone, address, COALESCE(status, 'ACTIVE'), created_at, updated_at
             FROM businesses WHERE id = ?1",
        )?;

        let row = stmt
            .query_row(params![id], |r| {
                let id: String = r.get(0)?;
                let acc_id: String = r.get(1)?;
                let name: String = r.get(2)?;
                let phone: String = r.get(3)?;
                let address: String = r.get(4)?;
                let status_str: String = r.get(5)?;
                let created_at: String = r.get(6)?;
                let updated_at: String = r.get(7)?;
                Ok((id, acc_id, name, phone, address, status_str, created_at, updated_at))
            })
            .optional()?;

        match row {
            Some((id, acc_id, name, phone, address, status_str, created_at, updated_at)) => {
                let status = BusinessStatus::from_str(&status_str)?;
                Ok(Some(Business {
                    id,
                    merchant_account_id: acc_id,
                    name,
                    phone,
                    address,
                    status,
                    created_at,
                    updated_at,
                }))
            }
            None => Ok(None),
        }
    }

    pub fn list_businesses_by_account(
        &self,
        conn: &Connection,
        account_id: &str,
    ) -> Result<Vec<Business>, IdentityError> {
        let mut stmt = conn.prepare(
            "SELECT id, COALESCE(merchant_account_id, ''), name, phone, address, COALESCE(status, 'ACTIVE'), created_at, updated_at
             FROM businesses WHERE merchant_account_id = ?1 ORDER BY created_at ASC",
        )?;

        let rows = stmt.query_map(params![account_id], |r| {
            let id: String = r.get(0)?;
            let acc_id: String = r.get(1)?;
            let name: String = r.get(2)?;
            let phone: String = r.get(3)?;
            let address: String = r.get(4)?;
            let status_str: String = r.get(5)?;
            let created_at: String = r.get(6)?;
            let updated_at: String = r.get(7)?;
            Ok((id, acc_id, name, phone, address, status_str, created_at, updated_at))
        })?;

        let mut list = Vec::new();
        for item in rows {
            let (id, acc_id, name, phone, address, status_str, created_at, updated_at) = item?;
            let status = BusinessStatus::from_str(&status_str)?;
            list.push(Business {
                id,
                merchant_account_id: acc_id,
                name,
                phone,
                address,
                status,
                created_at,
                updated_at,
            });
        }
        Ok(list)
    }

    pub fn update_business_status(
        &self,
        conn: &Connection,
        id: &str,
        status: BusinessStatus,
        updated_at: &str,
    ) -> Result<bool, IdentityError> {
        let rows = conn.execute(
            "UPDATE businesses SET status = ?1, updated_at = ?2 WHERE id = ?3",
            params![status.as_str(), updated_at, id],
        )?;
        Ok(rows > 0)
    }

    // ============================================================================================
    // BUSINESS USER
    // ============================================================================================

    pub fn assign_business_user(
        &self,
        conn: &Connection,
        bu: &BusinessUser,
    ) -> Result<(), IdentityError> {
        conn.execute(
            "INSERT INTO business_users (id, user_id, business_id, role, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                bu.id,
                bu.user_id,
                bu.business_id,
                bu.role.as_str(),
                bu.status.as_str(),
                bu.created_at,
                bu.updated_at,
            ],
        )
        .map_err(|e| match e {
            rusqlite::Error::SqliteFailure(err, _) if err.extended_code == 2067 || err.extended_code == 1555 => {
                IdentityError::DuplicateBusinessUser(format!(
                    "User '{}' is already assigned to business '{}'",
                    bu.user_id, bu.business_id
                ))
            }
            rusqlite::Error::SqliteFailure(err, _) if err.extended_code == 787 => {
                IdentityError::ValidationError(format!(
                    "Foreign key constraint violation when assigning user '{}' to business '{}'",
                    bu.user_id, bu.business_id
                ))
            }
            other => IdentityError::DatabaseError(other.to_string()),
        })?;
        Ok(())
    }

    pub fn get_business_user(
        &self,
        conn: &Connection,
        business_id: &str,
        user_id: &str,
    ) -> Result<Option<BusinessUser>, IdentityError> {
        let mut stmt = conn.prepare(
            "SELECT id, user_id, business_id, role, status, created_at, updated_at
             FROM business_users WHERE business_id = ?1 AND user_id = ?2",
        )?;

        let row = stmt
            .query_row(params![business_id, user_id], |r| {
                let id: String = r.get(0)?;
                let u_id: String = r.get(1)?;
                let b_id: String = r.get(2)?;
                let role_str: String = r.get(3)?;
                let status_str: String = r.get(4)?;
                let created_at: String = r.get(5)?;
                let updated_at: String = r.get(6)?;
                Ok((id, u_id, b_id, role_str, status_str, created_at, updated_at))
            })
            .optional()?;

        match row {
            Some((id, u_id, b_id, role_str, status_str, created_at, updated_at)) => {
                let role = BusinessUserRole::from_str(&role_str)?;
                let status = BusinessUserStatus::from_str(&status_str)?;
                Ok(Some(BusinessUser {
                    id,
                    user_id: u_id,
                    business_id: b_id,
                    role,
                    status,
                    created_at,
                    updated_at,
                }))
            }
            None => Ok(None),
        }
    }

    pub fn list_business_users(
        &self,
        conn: &Connection,
        business_id: &str,
    ) -> Result<Vec<BusinessUser>, IdentityError> {
        let mut stmt = conn.prepare(
            "SELECT id, user_id, business_id, role, status, created_at, updated_at
             FROM business_users WHERE business_id = ?1 ORDER BY created_at ASC",
        )?;

        let rows = stmt.query_map(params![business_id], |r| {
            let id: String = r.get(0)?;
            let u_id: String = r.get(1)?;
            let b_id: String = r.get(2)?;
            let role_str: String = r.get(3)?;
            let status_str: String = r.get(4)?;
            let created_at: String = r.get(5)?;
            let updated_at: String = r.get(6)?;
            Ok((id, u_id, b_id, role_str, status_str, created_at, updated_at))
        })?;

        let mut list = Vec::new();
        for item in rows {
            let (id, u_id, b_id, role_str, status_str, created_at, updated_at) = item?;
            let role = BusinessUserRole::from_str(&role_str)?;
            let status = BusinessUserStatus::from_str(&status_str)?;
            list.push(BusinessUser {
                id,
                user_id: u_id,
                business_id: b_id,
                role,
                status,
                created_at,
                updated_at,
            });
        }
        Ok(list)
    }

    pub fn update_business_user_status(
        &self,
        conn: &Connection,
        business_id: &str,
        user_id: &str,
        status: BusinessUserStatus,
        updated_at: &str,
    ) -> Result<bool, IdentityError> {
        let rows = conn.execute(
            "UPDATE business_users SET status = ?1, updated_at = ?2 WHERE business_id = ?3 AND user_id = ?4",
            params![status.as_str(), updated_at, business_id, user_id],
        )?;
        Ok(rows > 0)
    }

    // ============================================================================================
    // DEVICE
    // ============================================================================================

    pub fn create_device(&self, conn: &Connection, device: &Device) -> Result<(), IdentityError> {
        conn.execute(
            "INSERT INTO devices (id, merchant_account_id, device_type, device_name, status, registered_at, last_seen_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                device.id,
                device.merchant_account_id,
                device.device_type.as_str(),
                device.device_name,
                device.status.as_str(),
                device.registered_at,
                device.last_seen_at,
            ],
        )
        .map_err(|e| match e {
            rusqlite::Error::SqliteFailure(err, _) if err.extended_code == 2067 || err.extended_code == 1555 => {
                IdentityError::DuplicateDeviceId(device.id.clone())
            }
            rusqlite::Error::SqliteFailure(err, _) if err.extended_code == 787 => {
                IdentityError::MerchantAccountNotFound(device.merchant_account_id.clone())
            }
            other => IdentityError::DatabaseError(other.to_string()),
        })?;
        Ok(())
    }

    pub fn get_device_by_id(
        &self,
        conn: &Connection,
        id: &str,
    ) -> Result<Option<Device>, IdentityError> {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_account_id, device_type, device_name, status, registered_at, last_seen_at
             FROM devices WHERE id = ?1",
        )?;

        let row = stmt
            .query_row(params![id], |r| {
                let id: String = r.get(0)?;
                let acc_id: String = r.get(1)?;
                let type_str: String = r.get(2)?;
                let name: String = r.get(3)?;
                let status_str: String = r.get(4)?;
                let reg_at: String = r.get(5)?;
                let seen_at: String = r.get(6)?;
                Ok((id, acc_id, type_str, name, status_str, reg_at, seen_at))
            })
            .optional()?;

        match row {
            Some((id, acc_id, type_str, name, status_str, reg_at, seen_at)) => {
                let device_type = DeviceType::from_str(&type_str)?;
                let status = DeviceStatus::from_str(&status_str)?;
                Ok(Some(Device {
                    id,
                    merchant_account_id: acc_id,
                    device_type,
                    device_name: name,
                    status,
                    registered_at: reg_at,
                    last_seen_at: seen_at,
                }))
            }
            None => Ok(None),
        }
    }

    pub fn list_devices_by_account(
        &self,
        conn: &Connection,
        account_id: &str,
    ) -> Result<Vec<Device>, IdentityError> {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_account_id, device_type, device_name, status, registered_at, last_seen_at
             FROM devices WHERE merchant_account_id = ?1 ORDER BY registered_at ASC",
        )?;

        let rows = stmt.query_map(params![account_id], |r| {
            let id: String = r.get(0)?;
            let acc_id: String = r.get(1)?;
            let type_str: String = r.get(2)?;
            let name: String = r.get(3)?;
            let status_str: String = r.get(4)?;
            let reg_at: String = r.get(5)?;
            let seen_at: String = r.get(6)?;
            Ok((id, acc_id, type_str, name, status_str, reg_at, seen_at))
        })?;

        let mut list = Vec::new();
        for item in rows {
            let (id, acc_id, type_str, name, status_str, reg_at, seen_at) = item?;
            let device_type = DeviceType::from_str(&type_str)?;
            let status = DeviceStatus::from_str(&status_str)?;
            list.push(Device {
                id,
                merchant_account_id: acc_id,
                device_type,
                device_name: name,
                status,
                registered_at: reg_at,
                last_seen_at: seen_at,
            });
        }
        Ok(list)
    }

    pub fn update_device_status(
        &self,
        conn: &Connection,
        id: &str,
        status: DeviceStatus,
        updated_at: &str,
    ) -> Result<bool, IdentityError> {
        let rows = conn.execute(
            "UPDATE devices SET status = ?1, last_seen_at = ?2 WHERE id = ?3",
            params![status.as_str(), updated_at, id],
        )?;
        Ok(rows > 0)
    }

    pub fn update_device_last_seen(
        &self,
        conn: &Connection,
        id: &str,
        last_seen_at: &str,
    ) -> Result<bool, IdentityError> {
        let rows = conn.execute(
            "UPDATE devices SET last_seen_at = ?1 WHERE id = ?2",
            params![last_seen_at, id],
        )?;
        Ok(rows > 0)
    }

    // ============================================================================================
    // HELPER VERIFICATIONS
    // ============================================================================================

    pub fn user_exists(&self, conn: &Connection, user_id: &str) -> Result<bool, IdentityError> {
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM users WHERE id = ?1",
            params![user_id],
            |r| r.get(0),
        )?;
        Ok(count > 0)
    }
}
