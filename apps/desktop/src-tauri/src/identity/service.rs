use rusqlite::Connection;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::error::IdentityError;
use super::models::{
    generate_account_id, generate_business_id, generate_business_user_id, generate_device_id,
    normalize_mobile_number, now_timestamp, AccountStatus, Business, BusinessStatus,
    BusinessUser, BusinessUserRole, BusinessUserStatus, Device, DeviceStatus, DeviceType,
    MerchantAccount,
};
use super::repository::IdentityRepository;

static IDENTITY_AUDIT_COUNTER: AtomicU64 = AtomicU64::new(1);

fn next_identity_audit_id(entity_id: &str) -> String {
    let count = IDENTITY_AUDIT_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("audit_id_{}_{}_{}", entity_id, nanos, count)
}

/// Production-quality Identity Foundation Service for Merchant OS 2.0.
///
/// Security Boundaries & Domain Invariants:
/// - Sole authoritative business/identity validation layer.
/// - Normalizes all mobile numbers before persistence.
/// - Strictly prevents duplicate normalized mobile numbers across Merchant Accounts.
/// - Enforces referential integrity (MerchantAccount -> Business, MerchantAccount -> Device, Business -> BusinessUser).
/// - Enforces lifecycle states and transitions.
/// - Does not delete historical identity records.
/// - Integrates with existing audit logging architecture preserving WHO, WHAT, WHEN.
/// - Completely decoupled from business transactions (POS, sales, purchases, inventory).
pub struct IdentityService {
    repo: IdentityRepository,
}

impl Default for IdentityService {
    fn default() -> Self {
        Self::new()
    }
}

impl IdentityService {
    pub fn new() -> Self {
        Self {
            repo: IdentityRepository::new(),
        }
    }

    /// Explicitly runs the Identity Foundation migration on the database connection.
    pub fn ensure_schema(&self, conn: &mut Connection) -> Result<(), IdentityError> {
        crate::db::migration::run_identity_migrations(conn)?;
        Ok(())
    }

    // ============================================================================================
    // AUDIT LOG HELPER
    // ============================================================================================

    fn record_audit(
        &self,
        conn: &Connection,
        actor_id: Option<&str>,
        action: &str,
        entity_type: &str,
        entity_id: &str,
        details: &str,
    ) -> Result<(), IdentityError> {
        let now = now_timestamp();
        if let Some(actor) = actor_id {
            if self.repo.user_exists(conn, actor)? {
                let audit_id = next_identity_audit_id(entity_id);
                conn.execute(
                    "INSERT INTO audit_logs (id, user_id, action, entity_type, entity_id, details, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    rusqlite::params![audit_id, actor, action, entity_type, entity_id, details, now],
                )?;
            }
        }
        Ok(())
    }

    // ============================================================================================
    // 1. MERCHANT ACCOUNT
    // ============================================================================================

    pub fn create_merchant_account(
        &self,
        conn: &Connection,
        actor_id: Option<&str>,
        mobile_number: &str,
        custom_id: Option<&str>,
    ) -> Result<MerchantAccount, IdentityError> {
        let normalized_mobile = normalize_mobile_number(mobile_number)?;

        // Ensure uniqueness of normalized mobile number
        if self.repo.get_merchant_account_by_mobile(conn, &normalized_mobile)?.is_some() {
            return Err(IdentityError::DuplicateMobileNumber(normalized_mobile));
        }

        let account_id = match custom_id {
            Some(id) if !id.trim().is_empty() => id.trim().to_string(),
            _ => generate_account_id(),
        };

        let account = MerchantAccount::new(account_id, normalized_mobile.clone(), AccountStatus::Active)?;
        self.repo.create_merchant_account(conn, &account)?;

        let details = format!(
            "{{\"accountId\":\"{}\",\"mobileNumber\":\"{}\",\"status\":\"ACTIVE\"}}",
            account.id, account.mobile_number
        );
        self.record_audit(
            conn,
            actor_id,
            "MERCHANT_ACCOUNT_CREATED",
            "merchant_accounts",
            &account.id,
            &details,
        )?;

        Ok(account)
    }

    pub fn get_merchant_account(
        &self,
        conn: &Connection,
        account_id: &str,
    ) -> Result<MerchantAccount, IdentityError> {
        self.repo
            .get_merchant_account_by_id(conn, account_id)?
            .ok_or_else(|| IdentityError::MerchantAccountNotFound(account_id.to_string()))
    }

    pub fn get_merchant_account_by_mobile(
        &self,
        conn: &Connection,
        mobile_number: &str,
    ) -> Result<MerchantAccount, IdentityError> {
        let normalized = normalize_mobile_number(mobile_number)?;
        self.repo
            .get_merchant_account_by_mobile(conn, &normalized)?
            .ok_or_else(|| IdentityError::MerchantAccountNotFound(normalized))
    }

    pub fn update_account_status(
        &self,
        conn: &Connection,
        actor_id: Option<&str>,
        account_id: &str,
        new_status: AccountStatus,
    ) -> Result<MerchantAccount, IdentityError> {
        let mut account = self.get_merchant_account(conn, account_id)?;
        if account.status == new_status {
            return Ok(account);
        }

        let now = now_timestamp();
        self.repo
            .update_merchant_account_status(conn, account_id, new_status, &now)?;
        account.status = new_status;
        account.updated_at = now;

        let details = format!(
            "{{\"accountId\":\"{}\",\"status\":\"{}\"}}",
            account.id, new_status.as_str()
        );
        self.record_audit(
            conn,
            actor_id,
            "MERCHANT_ACCOUNT_STATUS_CHANGED",
            "merchant_accounts",
            account_id,
            &details,
        )?;

        Ok(account)
    }

    // ============================================================================================
    // 2. BUSINESS
    // ============================================================================================

    pub fn create_business(
        &self,
        conn: &Connection,
        actor_id: Option<&str>,
        merchant_account_id: &str,
        name: &str,
        phone: &str,
        address: &str,
        custom_id: Option<&str>,
    ) -> Result<Business, IdentityError> {
        // Enforce boundary: A Business must always reference a valid MerchantAccount
        if self.repo.get_merchant_account_by_id(conn, merchant_account_id)?.is_none() {
            return Err(IdentityError::MerchantAccountNotFound(merchant_account_id.to_string()));
        }

        let business_id = match custom_id {
            Some(id) if !id.trim().is_empty() => id.trim().to_string(),
            _ => generate_business_id(),
        };

        let business = Business::new(
            business_id,
            merchant_account_id.to_string(),
            name.to_string(),
            phone.to_string(),
            address.to_string(),
            BusinessStatus::Active,
        )?;

        self.repo.create_business(conn, &business)?;

        let details = format!(
            "{{\"businessId\":\"{}\",\"merchantAccountId\":\"{}\",\"name\":\"{}\",\"status\":\"ACTIVE\"}}",
            business.id, business.merchant_account_id, business.name
        );
        self.record_audit(
            conn,
            actor_id,
            "BUSINESS_CREATED",
            "businesses",
            &business.id,
            &details,
        )?;

        Ok(business)
    }

    pub fn get_business(
        &self,
        conn: &Connection,
        business_id: &str,
    ) -> Result<Business, IdentityError> {
        self.repo
            .get_business_by_id(conn, business_id)?
            .ok_or_else(|| IdentityError::BusinessNotFound(business_id.to_string()))
    }

    pub fn list_businesses_for_account(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
    ) -> Result<Vec<Business>, IdentityError> {
        if self.repo.get_merchant_account_by_id(conn, merchant_account_id)?.is_none() {
            return Err(IdentityError::MerchantAccountNotFound(merchant_account_id.to_string()));
        }
        self.repo.list_businesses_by_account(conn, merchant_account_id)
    }

    pub fn update_business_status(
        &self,
        conn: &Connection,
        actor_id: Option<&str>,
        business_id: &str,
        new_status: BusinessStatus,
    ) -> Result<Business, IdentityError> {
        let mut business = self.get_business(conn, business_id)?;
        if business.status == new_status {
            return Ok(business);
        }

        let now = now_timestamp();
        self.repo.update_business_status(conn, business_id, new_status, &now)?;
        business.status = new_status;
        business.updated_at = now;

        let details = format!(
            "{{\"businessId\":\"{}\",\"status\":\"{}\"}}",
            business.id, new_status.as_str()
        );
        self.record_audit(
            conn,
            actor_id,
            "BUSINESS_STATUS_CHANGED",
            "businesses",
            business_id,
            &details,
        )?;

        Ok(business)
    }

    // ============================================================================================
    // 3. BUSINESS USER
    // ============================================================================================

    pub fn assign_business_user(
        &self,
        conn: &Connection,
        actor_id: Option<&str>,
        business_id: &str,
        user_id: &str,
        role: BusinessUserRole,
    ) -> Result<BusinessUser, IdentityError> {
        // Enforce boundary: A BusinessUser must belong to a valid Business
        if self.repo.get_business_by_id(conn, business_id)?.is_none() {
            return Err(IdentityError::BusinessNotFound(business_id.to_string()));
        }

        // Enforce boundary: user must exist in the authoritative users table
        if !self.repo.user_exists(conn, user_id)? {
            return Err(IdentityError::UserNotFound(user_id.to_string()));
        }

        // Prevent duplicate assignment to same business
        if self.repo.get_business_user(conn, business_id, user_id)?.is_some() {
            return Err(IdentityError::DuplicateBusinessUser(format!(
                "User '{}' already assigned to business '{}'",
                user_id, business_id
            )));
        }

        let membership_id = generate_business_user_id();
        let bu = BusinessUser::new(
            membership_id,
            user_id.to_string(),
            business_id.to_string(),
            role,
            BusinessUserStatus::Active,
        )?;

        self.repo.assign_business_user(conn, &bu)?;

        let details = format!(
            "{{\"businessId\":\"{}\",\"userId\":\"{}\",\"role\":\"{}\",\"status\":\"ACTIVE\"}}",
            bu.business_id, bu.user_id, bu.role.as_str()
        );
        self.record_audit(
            conn,
            actor_id,
            "BUSINESS_USER_ASSIGNED",
            "business_users",
            &bu.id,
            &details,
        )?;

        Ok(bu)
    }

    pub fn get_business_user(
        &self,
        conn: &Connection,
        business_id: &str,
        user_id: &str,
    ) -> Result<BusinessUser, IdentityError> {
        self.repo
            .get_business_user(conn, business_id, user_id)?
            .ok_or_else(|| {
                IdentityError::ValidationError(format!(
                    "User '{}' has no membership in business '{}'",
                    user_id, business_id
                ))
            })
    }

    pub fn list_business_users(
        &self,
        conn: &Connection,
        business_id: &str,
    ) -> Result<Vec<BusinessUser>, IdentityError> {
        if self.repo.get_business_by_id(conn, business_id)?.is_none() {
            return Err(IdentityError::BusinessNotFound(business_id.to_string()));
        }
        self.repo.list_business_users(conn, business_id)
    }

    pub fn update_business_user_status(
        &self,
        conn: &Connection,
        actor_id: Option<&str>,
        business_id: &str,
        user_id: &str,
        new_status: BusinessUserStatus,
    ) -> Result<BusinessUser, IdentityError> {
        let mut bu = self.get_business_user(conn, business_id, user_id)?;
        if bu.status == new_status {
            return Ok(bu);
        }

        let now = now_timestamp();
        self.repo
            .update_business_user_status(conn, business_id, user_id, new_status, &now)?;
        bu.status = new_status;
        bu.updated_at = now;

        let details = format!(
            "{{\"businessId\":\"{}\",\"userId\":\"{}\",\"status\":\"{}\"}}",
            business_id, user_id, new_status.as_str()
        );
        self.record_audit(
            conn,
            actor_id,
            "BUSINESS_USER_STATUS_CHANGED",
            "business_users",
            &bu.id,
            &details,
        )?;

        Ok(bu)
    }

    // ============================================================================================
    // 4. DEVICE
    // ============================================================================================

    pub fn register_device(
        &self,
        conn: &Connection,
        actor_id: Option<&str>,
        merchant_account_id: &str,
        device_type: DeviceType,
        device_name: &str,
        custom_id: Option<&str>,
    ) -> Result<Device, IdentityError> {
        // Enforce boundary: A Device belongs to a MerchantAccount (NOT directly to an employee)
        if self.repo.get_merchant_account_by_id(conn, merchant_account_id)?.is_none() {
            return Err(IdentityError::MerchantAccountNotFound(merchant_account_id.to_string()));
        }

        let device_id = match custom_id {
            Some(id) if !id.trim().is_empty() => {
                let trimmed = id.trim();
                if self.repo.get_device_by_id(conn, trimmed)?.is_some() {
                    return Err(IdentityError::DuplicateDeviceId(trimmed.to_string()));
                }
                trimmed.to_string()
            }
            _ => generate_device_id(),
        };

        let device = Device::new(
            device_id,
            merchant_account_id.to_string(),
            device_type,
            device_name.to_string(),
            DeviceStatus::Active,
        )?;

        self.repo.create_device(conn, &device)?;

        let details = format!(
            "{{\"deviceId\":\"{}\",\"merchantAccountId\":\"{}\",\"deviceType\":\"{}\",\"name\":\"{}\",\"status\":\"ACTIVE\"}}",
            device.id, device.merchant_account_id, device.device_type.as_str(), device.device_name
        );
        self.record_audit(
            conn,
            actor_id,
            "DEVICE_REGISTERED",
            "devices",
            &device.id,
            &details,
        )?;

        Ok(device)
    }

    pub fn get_device(
        &self,
        conn: &Connection,
        device_id: &str,
    ) -> Result<Device, IdentityError> {
        self.repo
            .get_device_by_id(conn, device_id)?
            .ok_or_else(|| IdentityError::DeviceNotFound(device_id.to_string()))
    }

    pub fn list_devices_for_account(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
    ) -> Result<Vec<Device>, IdentityError> {
        if self.repo.get_merchant_account_by_id(conn, merchant_account_id)?.is_none() {
            return Err(IdentityError::MerchantAccountNotFound(merchant_account_id.to_string()));
        }
        self.repo.list_devices_by_account(conn, merchant_account_id)
    }

    pub fn update_device_status(
        &self,
        conn: &Connection,
        actor_id: Option<&str>,
        device_id: &str,
        new_status: DeviceStatus,
    ) -> Result<Device, IdentityError> {
        let mut device = self.get_device(conn, device_id)?;
        if device.status == new_status {
            return Ok(device);
        }

        let now = now_timestamp();
        self.repo.update_device_status(conn, device_id, new_status, &now)?;
        device.status = new_status;
        device.last_seen_at = now;

        let details = format!(
            "{{\"deviceId\":\"{}\",\"status\":\"{}\"}}",
            device.id, new_status.as_str()
        );
        self.record_audit(
            conn,
            actor_id,
            "DEVICE_STATUS_CHANGED",
            "devices",
            device_id,
            &details,
        )?;

        Ok(device)
    }

    pub fn update_device_last_seen(
        &self,
        conn: &Connection,
        device_id: &str,
    ) -> Result<Device, IdentityError> {
        let mut device = self.get_device(conn, device_id)?;
        let now = now_timestamp();
        self.repo.update_device_last_seen(conn, device_id, &now)?;
        device.last_seen_at = now;
        Ok(device)
    }
}
