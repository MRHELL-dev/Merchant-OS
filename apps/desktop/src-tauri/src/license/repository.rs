use crate::license::error::LicenseError;
use crate::license::models::{
    DeviceBindingMode, LicenseActivation, LicenseActivationStatus, LicenseGrant, LicenseStatus,
};
use rusqlite::{params, Connection, OptionalExtension};

pub struct LicenseRepository;

impl LicenseRepository {
    pub fn find_active_grant_by_account(
        conn: &Connection,
        merchant_account_id: &str,
    ) -> Result<Option<LicenseGrant>, LicenseError> {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_account_id, subscription_id, plan_code, issued_at, valid_from,
                    expires_at, device_limit, device_binding_mode, status, payload, signature,
                    license_version, created_at, updated_at
             FROM license_grants
             WHERE merchant_account_id = ?1 AND status = 'ACTIVE'
             ORDER BY created_at DESC
             LIMIT 1",
        )?;

        let grant = stmt
            .query_row(params![merchant_account_id], |row| {
                let binding_mode_str: String = row.get(8)?;
                let status_str: String = row.get(9)?;

                Ok(LicenseGrant {
                    id: row.get(0)?,
                    merchant_account_id: row.get(1)?,
                    subscription_id: row.get(2)?,
                    plan_code: row.get(3)?,
                    issued_at: row.get(4)?,
                    valid_from: row.get(5)?,
                    expires_at: row.get(6)?,
                    device_limit: row.get(7)?,
                    device_binding_mode: DeviceBindingMode::from_str(&binding_mode_str)
                        .unwrap_or(DeviceBindingMode::AccountLevel),
                    status: LicenseStatus::from_str(&status_str).unwrap_or(LicenseStatus::Expired),
                    payload: row.get(10)?,
                    signature: row.get(11)?,
                    license_version: row.get(12)?,
                    created_at: row.get(13)?,
                    updated_at: row.get(14)?,
                })
            })
            .optional()?;

        Ok(grant)
    }

    pub fn find_grant_by_id(
        conn: &Connection,
        grant_id: &str,
    ) -> Result<Option<LicenseGrant>, LicenseError> {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_account_id, subscription_id, plan_code, issued_at, valid_from,
                    expires_at, device_limit, device_binding_mode, status, payload, signature,
                    license_version, created_at, updated_at
             FROM license_grants
             WHERE id = ?1",
        )?;

        let grant = stmt
            .query_row(params![grant_id], |row| {
                let binding_mode_str: String = row.get(8)?;
                let status_str: String = row.get(9)?;

                Ok(LicenseGrant {
                    id: row.get(0)?,
                    merchant_account_id: row.get(1)?,
                    subscription_id: row.get(2)?,
                    plan_code: row.get(3)?,
                    issued_at: row.get(4)?,
                    valid_from: row.get(5)?,
                    expires_at: row.get(6)?,
                    device_limit: row.get(7)?,
                    device_binding_mode: DeviceBindingMode::from_str(&binding_mode_str)
                        .unwrap_or(DeviceBindingMode::AccountLevel),
                    status: LicenseStatus::from_str(&status_str).unwrap_or(LicenseStatus::Expired),
                    payload: row.get(10)?,
                    signature: row.get(11)?,
                    license_version: row.get(12)?,
                    created_at: row.get(13)?,
                    updated_at: row.get(14)?,
                })
            })
            .optional()?;

        Ok(grant)
    }

    pub fn list_grants_by_account(
        conn: &Connection,
        merchant_account_id: &str,
    ) -> Result<Vec<LicenseGrant>, LicenseError> {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_account_id, subscription_id, plan_code, issued_at, valid_from,
                    expires_at, device_limit, device_binding_mode, status, payload, signature,
                    license_version, created_at, updated_at
             FROM license_grants
             WHERE merchant_account_id = ?1
             ORDER BY created_at DESC",
        )?;

        let rows = stmt.query_map(params![merchant_account_id], |row| {
            let binding_mode_str: String = row.get(8)?;
            let status_str: String = row.get(9)?;

            Ok(LicenseGrant {
                id: row.get(0)?,
                merchant_account_id: row.get(1)?,
                subscription_id: row.get(2)?,
                plan_code: row.get(3)?,
                issued_at: row.get(4)?,
                valid_from: row.get(5)?,
                expires_at: row.get(6)?,
                device_limit: row.get(7)?,
                device_binding_mode: DeviceBindingMode::from_str(&binding_mode_str)
                    .unwrap_or(DeviceBindingMode::AccountLevel),
                status: LicenseStatus::from_str(&status_str).unwrap_or(LicenseStatus::Expired),
                payload: row.get(10)?,
                signature: row.get(11)?,
                license_version: row.get(12)?,
                created_at: row.get(13)?,
                updated_at: row.get(14)?,
            })
        })?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn insert_grant(conn: &Connection, grant: &LicenseGrant) -> Result<(), LicenseError> {
        conn.execute(
            "INSERT INTO license_grants (
                id, merchant_account_id, subscription_id, plan_code, issued_at, valid_from,
                expires_at, device_limit, device_binding_mode, status, payload, signature,
                license_version, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                grant.id,
                grant.merchant_account_id,
                grant.subscription_id,
                grant.plan_code,
                grant.issued_at,
                grant.valid_from,
                grant.expires_at,
                grant.device_limit,
                grant.device_binding_mode.as_str(),
                grant.status.as_str(),
                grant.payload,
                grant.signature,
                grant.license_version,
                grant.created_at,
                grant.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn update_grant_status(
        conn: &Connection,
        grant_id: &str,
        status: LicenseStatus,
        updated_at: &str,
    ) -> Result<(), LicenseError> {
        conn.execute(
            "UPDATE license_grants
             SET status = ?1, updated_at = ?2
             WHERE id = ?3",
            params![status.as_str(), updated_at, grant_id],
        )?;
        Ok(())
    }

    pub fn find_activation(
        conn: &Connection,
        grant_id: &str,
        device_id: &str,
    ) -> Result<Option<LicenseActivation>, LicenseError> {
        let mut stmt = conn.prepare(
            "SELECT id, license_grant_id, merchant_account_id, device_id, activated_at,
                    last_verified_at, status, created_at, updated_at
             FROM license_activations
             WHERE license_grant_id = ?1 AND device_id = ?2",
        )?;

        let act = stmt
            .query_row(params![grant_id, device_id], |row| {
                let status_str: String = row.get(6)?;
                Ok(LicenseActivation {
                    id: row.get(0)?,
                    license_grant_id: row.get(1)?,
                    merchant_account_id: row.get(2)?,
                    device_id: row.get(3)?,
                    activated_at: row.get(4)?,
                    last_verified_at: row.get(5)?,
                    status: LicenseActivationStatus::from_str(&status_str)
                        .unwrap_or(LicenseActivationStatus::Revoked),
                    created_at: row.get(7)?,
                    updated_at: row.get(8)?,
                })
            })
            .optional()?;

        Ok(act)
    }

    pub fn count_active_activations(
        conn: &Connection,
        grant_id: &str,
    ) -> Result<i32, LicenseError> {
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM license_activations WHERE license_grant_id = ?1 AND status = 'ACTIVE'",
            params![grant_id],
            |row| row.get(0),
        )?;
        Ok(count as i32)
    }

    pub fn insert_activation(
        conn: &Connection,
        act: &LicenseActivation,
    ) -> Result<(), LicenseError> {
        conn.execute(
            "INSERT INTO license_activations (
                id, license_grant_id, merchant_account_id, device_id, activated_at,
                last_verified_at, status, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(license_grant_id, device_id) DO UPDATE SET
                status = excluded.status,
                last_verified_at = excluded.last_verified_at,
                updated_at = excluded.updated_at",
            params![
                act.id,
                act.license_grant_id,
                act.merchant_account_id,
                act.device_id,
                act.activated_at,
                act.last_verified_at,
                act.status.as_str(),
                act.created_at,
                act.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn update_activation_status(
        conn: &Connection,
        activation_id: &str,
        status: LicenseActivationStatus,
        updated_at: &str,
    ) -> Result<(), LicenseError> {
        conn.execute(
            "UPDATE license_activations
             SET status = ?1, updated_at = ?2
             WHERE id = ?3",
            params![status.as_str(), updated_at, activation_id],
        )?;
        Ok(())
    }

    pub fn update_activation_last_verified(
        conn: &Connection,
        activation_id: &str,
        verified_at: &str,
    ) -> Result<(), LicenseError> {
        conn.execute(
            "UPDATE license_activations
             SET last_verified_at = ?1, updated_at = ?1
             WHERE id = ?2",
            params![verified_at, activation_id],
        )?;
        Ok(())
    }

    pub fn list_activations_for_grant(
        conn: &Connection,
        grant_id: &str,
    ) -> Result<Vec<LicenseActivation>, LicenseError> {
        let mut stmt = conn.prepare(
            "SELECT id, license_grant_id, merchant_account_id, device_id, activated_at,
                    last_verified_at, status, created_at, updated_at
             FROM license_activations
             WHERE license_grant_id = ?1
             ORDER BY activated_at ASC",
        )?;

        let rows = stmt.query_map(params![grant_id], |row| {
            let status_str: String = row.get(6)?;
            Ok(LicenseActivation {
                id: row.get(0)?,
                license_grant_id: row.get(1)?,
                merchant_account_id: row.get(2)?,
                device_id: row.get(3)?,
                activated_at: row.get(4)?,
                last_verified_at: row.get(5)?,
                status: LicenseActivationStatus::from_str(&status_str)
                    .unwrap_or(LicenseActivationStatus::Revoked),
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
}
