use rusqlite::{params, Connection, OptionalExtension};

use super::error::SubscriptionError;
use super::models::{
    AccountEntitlementSource, AccountEntitlementState, MerchantAccountEntitlement,
    Subscription, SubscriptionPlan, SubscriptionPlanCode, SubscriptionStatus,
};

#[derive(Debug, Default, Clone)]
pub struct SubscriptionRepository;

impl SubscriptionRepository {
    pub fn new() -> Self {
        Self
    }

    // ============================================================================================
    // 1. SUBSCRIPTION PLANS
    // ============================================================================================

    pub fn create_plan(&self, conn: &Connection, plan: &SubscriptionPlan) -> Result<(), SubscriptionError> {
        conn.execute(
            "INSERT INTO subscription_plans (id, code, name, description, is_active, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                plan.id,
                plan.code.as_str(),
                plan.name,
                plan.description,
                if plan.is_active { 1 } else { 0 },
                plan.created_at,
                plan.updated_at
            ],
        )?;
        Ok(())
    }

    pub fn get_plan_by_id(&self, conn: &Connection, id: &str) -> Result<Option<SubscriptionPlan>, SubscriptionError> {
        let mut stmt = conn.prepare(
            "SELECT id, code, name, description, is_active, created_at, updated_at
             FROM subscription_plans WHERE id = ?1",
        )?;
        let mut rows = stmt.query(params![id])?;
        if let Some(row) = rows.next()? {
            let is_active_int: i64 = row.get(4)?;
            let code_str: String = row.get(1)?;
            Ok(Some(SubscriptionPlan {
                id: row.get(0)?,
                code: SubscriptionPlanCode::from_str(&code_str),
                name: row.get(2)?,
                description: row.get(3)?,
                is_active: is_active_int == 1,
                created_at: row.get(5)?,
                updated_at: row.get(6)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn get_plan_by_code(&self, conn: &Connection, code: &str) -> Result<Option<SubscriptionPlan>, SubscriptionError> {
        let mut stmt = conn.prepare(
            "SELECT id, code, name, description, is_active, created_at, updated_at
             FROM subscription_plans WHERE UPPER(code) = UPPER(?1)",
        )?;
        let mut rows = stmt.query(params![code])?;
        if let Some(row) = rows.next()? {
            let is_active_int: i64 = row.get(4)?;
            let code_str: String = row.get(1)?;
            Ok(Some(SubscriptionPlan {
                id: row.get(0)?,
                code: SubscriptionPlanCode::from_str(&code_str),
                name: row.get(2)?,
                description: row.get(3)?,
                is_active: is_active_int == 1,
                created_at: row.get(5)?,
                updated_at: row.get(6)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn list_plans(&self, conn: &Connection, only_active: bool) -> Result<Vec<SubscriptionPlan>, SubscriptionError> {
        let sql = if only_active {
            "SELECT id, code, name, description, is_active, created_at, updated_at
             FROM subscription_plans WHERE is_active = 1 ORDER BY code ASC"
        } else {
            "SELECT id, code, name, description, is_active, created_at, updated_at
             FROM subscription_plans ORDER BY code ASC"
        };
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map([], |row| {
            let is_active_int: i64 = row.get(4)?;
            let code_str: String = row.get(1)?;
            Ok(SubscriptionPlan {
                id: row.get(0)?,
                code: SubscriptionPlanCode::from_str(&code_str),
                name: row.get(2)?,
                description: row.get(3)?,
                is_active: is_active_int == 1,
                created_at: row.get(5)?,
                updated_at: row.get(6)?,
            })
        })?;

        let mut list = Vec::new();
        for item in rows {
            list.push(item?);
        }
        Ok(list)
    }

    // ============================================================================================
    // 2. SUBSCRIPTIONS
    // ============================================================================================

    pub fn create_subscription(&self, conn: &Connection, sub: &Subscription) -> Result<(), SubscriptionError> {
        conn.execute(
            "INSERT INTO subscriptions (id, merchant_account_id, plan_id, status, started_at, expires_at, cancelled_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                sub.id,
                sub.merchant_account_id,
                sub.plan_id,
                sub.status.as_str(),
                sub.started_at,
                sub.expires_at,
                sub.cancelled_at,
                sub.created_at,
                sub.updated_at
            ],
        )?;
        Ok(())
    }

    pub fn get_subscription_by_id(&self, conn: &Connection, id: &str) -> Result<Option<Subscription>, SubscriptionError> {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_account_id, plan_id, status, started_at, expires_at, cancelled_at, created_at, updated_at
             FROM subscriptions WHERE id = ?1",
        )?;
        let mut rows = stmt.query(params![id])?;
        if let Some(row) = rows.next()? {
            let status_str: String = row.get(3)?;
            let status = SubscriptionStatus::from_str(&status_str)
                .unwrap_or(SubscriptionStatus::Expired);
            Ok(Some(Subscription {
                id: row.get(0)?,
                merchant_account_id: row.get(1)?,
                plan_id: row.get(2)?,
                status,
                started_at: row.get(4)?,
                expires_at: row.get(5)?,
                cancelled_at: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            }))
        } else {
            Ok(None)
        }
    }

    /// Fetches the current primary active or trial subscription for a merchant account.
    /// Returns the most recently updated one if multiple exist.
    pub fn get_active_subscription_for_account(&self, conn: &Connection, account_id: &str) -> Result<Option<Subscription>, SubscriptionError> {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_account_id, plan_id, status, started_at, expires_at, cancelled_at, created_at, updated_at
             FROM subscriptions
             WHERE merchant_account_id = ?1 AND status IN ('ACTIVE', 'TRIAL')
             ORDER BY updated_at DESC, created_at DESC, rowid DESC LIMIT 1",
        )?;
        let mut rows = stmt.query(params![account_id])?;
        if let Some(row) = rows.next()? {
            let status_str: String = row.get(3)?;
            let status = SubscriptionStatus::from_str(&status_str)
                .unwrap_or(SubscriptionStatus::Expired);
            Ok(Some(Subscription {
                id: row.get(0)?,
                merchant_account_id: row.get(1)?,
                plan_id: row.get(2)?,
                status,
                started_at: row.get(4)?,
                expires_at: row.get(5)?,
                cancelled_at: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            }))
        } else {
            Ok(None)
        }
    }

    /// Fetches the latest subscription regardless of status (historical or active).
    pub fn get_latest_subscription_for_account(&self, conn: &Connection, account_id: &str) -> Result<Option<Subscription>, SubscriptionError> {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_account_id, plan_id, status, started_at, expires_at, cancelled_at, created_at, updated_at
             FROM subscriptions
             WHERE merchant_account_id = ?1
             ORDER BY updated_at DESC, created_at DESC, rowid DESC LIMIT 1",
        )?;
        let mut rows = stmt.query(params![account_id])?;
        if let Some(row) = rows.next()? {
            let status_str: String = row.get(3)?;
            let status = SubscriptionStatus::from_str(&status_str)
                .unwrap_or(SubscriptionStatus::Expired);
            Ok(Some(Subscription {
                id: row.get(0)?,
                merchant_account_id: row.get(1)?,
                plan_id: row.get(2)?,
                status,
                started_at: row.get(4)?,
                expires_at: row.get(5)?,
                cancelled_at: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            }))
        } else {
            Ok(None)
        }
    }

    /// Lists all historical subscriptions for an account (chronological desc).
    pub fn list_subscriptions_for_account(&self, conn: &Connection, account_id: &str) -> Result<Vec<Subscription>, SubscriptionError> {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_account_id, plan_id, status, started_at, expires_at, cancelled_at, created_at, updated_at
             FROM subscriptions
             WHERE merchant_account_id = ?1
             ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map(params![account_id], |row| {
            let status_str: String = row.get(3)?;
            let status = SubscriptionStatus::from_str(&status_str)
                .unwrap_or(SubscriptionStatus::Expired);
            Ok(Subscription {
                id: row.get(0)?,
                merchant_account_id: row.get(1)?,
                plan_id: row.get(2)?,
                status,
                started_at: row.get(4)?,
                expires_at: row.get(5)?,
                cancelled_at: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            })
        })?;

        let mut list = Vec::new();
        for item in rows {
            list.push(item?);
        }
        Ok(list)
    }

    pub fn update_subscription_status(
        &self,
        conn: &Connection,
        id: &str,
        status: SubscriptionStatus,
        updated_at: &str,
    ) -> Result<(), SubscriptionError> {
        conn.execute(
            "UPDATE subscriptions SET status = ?1, updated_at = ?2 WHERE id = ?3",
            params![status.as_str(), updated_at, id],
        )?;
        Ok(())
    }

    pub fn cancel_subscription(
        &self,
        conn: &Connection,
        id: &str,
        cancelled_at: &str,
        updated_at: &str,
    ) -> Result<(), SubscriptionError> {
        conn.execute(
            "UPDATE subscriptions SET status = 'CANCELLED', cancelled_at = ?1, updated_at = ?2 WHERE id = ?3",
            params![cancelled_at, updated_at, id],
        )?;
        Ok(())
    }

    /// Sets all currently ACTIVE or TRIAL subscriptions for an account to EXPIRED.
    /// Preserves historical records without deletion.
    pub fn expire_active_subscriptions_for_account(
        &self,
        conn: &Connection,
        account_id: &str,
        updated_at: &str,
    ) -> Result<usize, SubscriptionError> {
        let count = conn.execute(
            "UPDATE subscriptions SET status = 'EXPIRED', updated_at = ?1
             WHERE merchant_account_id = ?2 AND status IN ('ACTIVE', 'TRIAL')",
            params![updated_at, account_id],
        )?;
        Ok(count)
    }

    // ============================================================================================
    // 3. MERCHANT ACCOUNT ENTITLEMENTS
    // ============================================================================================

    pub fn create_or_replace_account_entitlement(
        &self,
        conn: &Connection,
        ent: &MerchantAccountEntitlement,
    ) -> Result<(), SubscriptionError> {
        // Upsert by merchant_account_id
        let existing: Option<String> = conn
            .query_row(
                "SELECT id FROM merchant_account_entitlements WHERE merchant_account_id = ?1",
                params![ent.merchant_account_id],
                |r| r.get(0),
            )
            .optional()?;

        if let Some(existing_id) = existing {
            conn.execute(
                "UPDATE merchant_account_entitlements
                 SET subscription_id = ?1, state = ?2, source = ?3, granted_at = ?4, expires_at = ?5, revoked_at = ?6, updated_at = ?7
                 WHERE id = ?8",
                params![
                    ent.subscription_id,
                    ent.state.as_str(),
                    ent.source.as_str(),
                    ent.granted_at,
                    ent.expires_at,
                    ent.revoked_at,
                    ent.updated_at,
                    existing_id
                ],
            )?;
        } else {
            conn.execute(
                "INSERT INTO merchant_account_entitlements (id, merchant_account_id, subscription_id, state, source, granted_at, expires_at, revoked_at, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    ent.id,
                    ent.merchant_account_id,
                    ent.subscription_id,
                    ent.state.as_str(),
                    ent.source.as_str(),
                    ent.granted_at,
                    ent.expires_at,
                    ent.revoked_at,
                    ent.created_at,
                    ent.updated_at
                ],
            )?;
        }
        Ok(())
    }

    pub fn get_account_entitlement(&self, conn: &Connection, account_id: &str) -> Result<Option<MerchantAccountEntitlement>, SubscriptionError> {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_account_id, subscription_id, state, source, granted_at, expires_at, revoked_at, created_at, updated_at
             FROM merchant_account_entitlements WHERE merchant_account_id = ?1 LIMIT 1",
        )?;
        let mut rows = stmt.query(params![account_id])?;
        if let Some(row) = rows.next()? {
            let state_str: String = row.get(3)?;
            let source_str: String = row.get(4)?;
            let state = AccountEntitlementState::from_str(&state_str).unwrap_or(AccountEntitlementState::Expired);
            let source = AccountEntitlementSource::from_str(&source_str).unwrap_or(AccountEntitlementSource::Subscription);

            Ok(Some(MerchantAccountEntitlement {
                id: row.get(0)?,
                merchant_account_id: row.get(1)?,
                subscription_id: row.get(2)?,
                state,
                source,
                granted_at: row.get(5)?,
                expires_at: row.get(6)?,
                revoked_at: row.get(7)?,
                created_at: row.get(8)?,
                updated_at: row.get(9)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn update_account_entitlement_state(
        &self,
        conn: &Connection,
        account_id: &str,
        state: AccountEntitlementState,
        revoked_at: Option<&str>,
        updated_at: &str,
    ) -> Result<(), SubscriptionError> {
        conn.execute(
            "UPDATE merchant_account_entitlements
             SET state = ?1, revoked_at = ?2, updated_at = ?3
             WHERE merchant_account_id = ?4",
            params![state.as_str(), revoked_at, updated_at, account_id],
        )?;
        Ok(())
    }

    // ============================================================================================
    // 4. CROSS-BOUNDARY HELPERS
    // ============================================================================================

    pub fn get_merchant_account_status(&self, conn: &Connection, account_id: &str) -> Result<Option<String>, SubscriptionError> {
        let status: Option<String> = conn
            .query_row(
                "SELECT status FROM merchant_accounts WHERE id = ?1",
                params![account_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(status)
    }

    pub fn get_device_details(
        &self,
        conn: &Connection,
        _account_id: &str,
        device_id: &str,
    ) -> Result<Option<(String, String)>, SubscriptionError> {
        // returns (device.merchant_account_id, device.status)
        let res: Option<(String, String)> = conn
            .query_row(
                "SELECT merchant_account_id, status FROM devices WHERE id = ?1",
                params![device_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;

        Ok(res)
    }

    pub fn get_device_access_entitlement(
        &self,
        conn: &Connection,
        account_id: &str,
        device_id: &str,
    ) -> Result<Option<(String, Option<String>)>, SubscriptionError> {
        // returns (state, expires_at)
        if !crate::db::migration::table_exists(conn, "device_access_entitlements")? {
            return Ok(None);
        }
        let res: Option<(String, Option<String>)> = conn
            .query_row(
                "SELECT state, expires_at FROM device_access_entitlements
                 WHERE merchant_account_id = ?1 AND device_id = ?2
                 ORDER BY created_at DESC LIMIT 1",
                params![account_id, device_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(res)
    }
}
