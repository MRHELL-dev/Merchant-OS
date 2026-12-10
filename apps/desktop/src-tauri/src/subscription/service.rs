use rusqlite::Connection;
use std::sync::Arc;
use argon2::password_hash::rand_core::{OsRng, RngCore};

use super::error::SubscriptionError;
use super::models::{
    now_timestamp, timestamp_plus_days,
    AccessEvaluationResult, AccountEntitlementSource, AccountEntitlementState,
    MerchantAccountEntitlement, Subscription,
    SubscriptionDto, SubscriptionOverviewDto, SubscriptionPlan, SubscriptionPlanCode,
    SubscriptionPlanDto, SubscriptionStatus,
};
use super::repository::SubscriptionRepository;

pub fn generate_id(prefix: &str) -> String {
    let mut bytes = [0u8; 8];
    OsRng.fill_bytes(&mut bytes);
    let rand_num = u64::from_le_bytes(bytes);
    let now_nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{}_{:x}_{:x}", prefix, now_nanos, rand_num)
}

#[derive(Debug, Clone)]
pub struct SubscriptionService {
    repo: Arc<SubscriptionRepository>,
}

impl Default for SubscriptionService {
    fn default() -> Self {
        Self::new()
    }
}

impl SubscriptionService {
    pub fn new() -> Self {
        Self {
            repo: Arc::new(SubscriptionRepository::new()),
        }
    }

    pub fn ensure_schema(&self, conn: &mut Connection) -> Result<(), SubscriptionError> {
        crate::db::migration::run_subscription_migrations(conn)?;
        Ok(())
    }

    // ============================================================================================
    // AUDIT LOG HELPER
    // ============================================================================================

    fn record_audit(
        &self,
        conn: &Connection,
        user_id: Option<&str>,
        action: &str,
        entity_type: &str,
        entity_id: &str,
        details: &str,
    ) -> Result<(), SubscriptionError> {
        let now = now_timestamp();
        let audit_id = generate_id("aud");

        // Resolve an existing user_id if none provided to satisfy foreign key constraints
        let fallback_user: Option<String> = if user_id.is_none() {
            conn.query_row("SELECT id FROM users LIMIT 1", [], |r| r.get(0)).ok()
        } else {
            None
        };
        let actor = user_id.or(fallback_user.as_deref());

        if let Some(uid) = actor {
            let _ = conn.execute(
                "INSERT INTO audit_logs (id, user_id, action, entity_type, entity_id, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![audit_id, uid, format!("{}: {}", action, details), entity_type, entity_id, now],
            );
        }
        Ok(())
    }

    // ============================================================================================
    // 1. SUBSCRIPTION PLANS
    // ============================================================================================

    pub fn create_plan(
        &self,
        conn: &Connection,
        code: &str,
        name: &str,
        description: Option<&str>,
        is_active: bool,
        actor_id: Option<&str>,
    ) -> Result<SubscriptionPlanDto, SubscriptionError> {
        let code_clean = code.trim().to_uppercase();
        if code_clean.is_empty() {
            return Err(SubscriptionError::ValidationError("Plan code cannot be empty".to_string()));
        }
        if name.trim().is_empty() {
            return Err(SubscriptionError::ValidationError("Plan name cannot be empty".to_string()));
        }

        if self.repo.get_plan_by_code(conn, &code_clean)?.is_some() {
            return Err(SubscriptionError::ValidationError(format!("Plan code '{}' already exists", code_clean)));
        }

        let now = now_timestamp();
        let plan_id = format!("plan_{}", code_clean.to_lowercase());

        let plan = SubscriptionPlan {
            id: plan_id.clone(),
            code: SubscriptionPlanCode::from_str(&code_clean),
            name: name.trim().to_string(),
            description: description.map(|s| s.trim().to_string()),
            is_active,
            created_at: now.clone(),
            updated_at: now.clone(),
        };

        self.repo.create_plan(conn, &plan)?;

        self.record_audit(
            conn,
            actor_id,
            "SUBSCRIPTION_PLAN_CREATED",
            "subscription_plans",
            &plan_id,
            &format!("{{\"code\":\"{}\",\"name\":\"{}\"}}", code_clean, name),
        )?;

        Ok(plan.into())
    }

    pub fn list_plans(&self, conn: &Connection, only_active: bool) -> Result<Vec<SubscriptionPlanDto>, SubscriptionError> {
        let plans = self.repo.list_plans(conn, only_active)?;
        Ok(plans.into_iter().map(Into::into).collect())
    }

    pub fn get_plan(&self, conn: &Connection, code_or_id: &str) -> Result<SubscriptionPlan, SubscriptionError> {
        if let Some(plan) = self.repo.get_plan_by_id(conn, code_or_id)? {
            return Ok(plan);
        }
        if let Some(plan) = self.repo.get_plan_by_code(conn, code_or_id)? {
            return Ok(plan);
        }
        Err(SubscriptionError::PlanNotFound(code_or_id.to_string()))
    }

    // ============================================================================================
    // 2. SUBSCRIPTION LIFECYCLE
    // ============================================================================================

    /// Creates a subscription record. If an active subscription already exists and replace_active is false,
    /// returns SubscriptionAlreadyActive.
    pub fn create_subscription(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        plan_code_or_id: &str,
        duration_days: Option<u32>,
        actor_id: Option<&str>,
    ) -> Result<SubscriptionDto, SubscriptionError> {
        // 1. Verify merchant account exists
        let acct_status = self.repo.get_merchant_account_status(conn, merchant_account_id)?
            .ok_or_else(|| SubscriptionError::MerchantAccountNotFound(merchant_account_id.to_string()))?;
        if acct_status != "ACTIVE" {
            return Err(SubscriptionError::MerchantAccountInactive(merchant_account_id.to_string()));
        }

        // 2. Resolve plan
        let plan = self.get_plan(conn, plan_code_or_id)?;
        if !plan.is_active {
            return Err(SubscriptionError::PlanInactive(plan.code.as_str().to_string()));
        }

        if plan.code == SubscriptionPlanCode::Trial {
            let has_prior_trial: bool = conn
                .query_row(
                    "SELECT COUNT(*) FROM subscriptions s
                     JOIN subscription_plans p ON s.plan_id = p.id
                     WHERE s.merchant_account_id = ?1 AND (p.code = 'TRIAL' OR s.status = 'TRIAL')",
                    rusqlite::params![merchant_account_id],
                    |r| r.get::<_, i64>(0),
                )
                .map(|c| c > 0)
                .unwrap_or(false);

            if has_prior_trial {
                return Err(SubscriptionError::TrialIneligible(format!(
                    "Merchant account '{}' is not eligible for trial: trial already utilized",
                    merchant_account_id
                )));
            }
        }

        // 3. Enforce single active subscription rule
        let now = now_timestamp();
        if let Some(existing) = self.repo.get_active_subscription_for_account(conn, merchant_account_id)? {
            let (_, is_active) = self.evaluate_subscription_status(&existing, &now);
            if is_active {
                return Err(SubscriptionError::SubscriptionAlreadyActive(existing.id));
            }
        }

        // 4. Create subscription
        let sub_id = generate_id("sub");
        let expires_at = duration_days.map(timestamp_plus_days);

        let sub = Subscription {
            id: sub_id.clone(),
            merchant_account_id: merchant_account_id.to_string(),
            plan_id: plan.id.clone(),
            status: SubscriptionStatus::Active,
            started_at: now.clone(),
            expires_at: expires_at.clone(),
            cancelled_at: None,
            created_at: now.clone(),
            updated_at: now.clone(),
        };

        self.repo.create_subscription(conn, &sub)?;

        // 5. Update / Create Account Entitlement
        let ent = MerchantAccountEntitlement {
            id: generate_id("acct_ent"),
            merchant_account_id: merchant_account_id.to_string(),
            subscription_id: Some(sub_id.clone()),
            state: AccountEntitlementState::Active,
            source: AccountEntitlementSource::Subscription,
            granted_at: now.clone(),
            expires_at: expires_at.clone(),
            revoked_at: None,
            created_at: now.clone(),
            updated_at: now.clone(),
        };
        self.repo.create_or_replace_account_entitlement(conn, &ent)?;

        self.record_audit(
            conn,
            actor_id,
            "SUBSCRIPTION_CREATED",
            "subscriptions",
            &sub_id,
            &format!("{{\"plan_code\":\"{}\",\"expires_at\":{:?}}}", plan.code.as_str(), expires_at),
        )?;
        self.record_audit(
            conn,
            actor_id,
            "ACCOUNT_ENTITLEMENT_GRANTED",
            "merchant_account_entitlements",
            merchant_account_id,
            "{\"state\":\"ACTIVE\",\"source\":\"SUBSCRIPTION\"}",
        )?;

        Ok(SubscriptionDto {
            id: sub.id,
            merchant_account_id: sub.merchant_account_id,
            plan_id: sub.plan_id,
            plan_code: Some(plan.code.as_str().to_string()),
            plan_name: Some(plan.name),
            status: sub.status.as_str().to_string(),
            started_at: sub.started_at,
            expires_at: sub.expires_at,
            cancelled_at: sub.cancelled_at,
            created_at: sub.created_at,
            updated_at: sub.updated_at,
        })
    }

    /// Activates a subscription for a merchant account, replacing/superseding any previous active subscription.
    /// Strictly preserves historical subscriptions without deleting old records.
    pub fn activate_subscription(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        plan_code_or_id: &str,
        duration_days: Option<u32>,
        actor_id: Option<&str>,
    ) -> Result<SubscriptionDto, SubscriptionError> {
        // 1. Verify merchant account
        let acct_status = self.repo.get_merchant_account_status(conn, merchant_account_id)?
            .ok_or_else(|| SubscriptionError::MerchantAccountNotFound(merchant_account_id.to_string()))?;
        if acct_status != "ACTIVE" {
            return Err(SubscriptionError::MerchantAccountInactive(merchant_account_id.to_string()));
        }

        // 2. Resolve plan
        let plan = self.get_plan(conn, plan_code_or_id)?;
        if !plan.is_active {
            return Err(SubscriptionError::PlanInactive(plan.code.as_str().to_string()));
        }

        if plan.code == SubscriptionPlanCode::Trial {
            let has_prior_trial: bool = conn
                .query_row(
                    "SELECT COUNT(*) FROM subscriptions s
                     JOIN subscription_plans p ON s.plan_id = p.id
                     WHERE s.merchant_account_id = ?1 AND (p.code = 'TRIAL' OR s.status = 'TRIAL')",
                    rusqlite::params![merchant_account_id],
                    |r| r.get::<_, i64>(0),
                )
                .map(|c| c > 0)
                .unwrap_or(false);

            if has_prior_trial {
                return Err(SubscriptionError::TrialIneligible(format!(
                    "Merchant account '{}' is not eligible for trial: trial already utilized",
                    merchant_account_id
                )));
            }
        }

        let now = now_timestamp();

        // 3. Atomically supersede any existing active/trial subscriptions
        self.repo.expire_active_subscriptions_for_account(conn, merchant_account_id, &now)?;

        // 4. Create new subscription
        let sub_id = generate_id("sub");
        let expires_at = duration_days.map(timestamp_plus_days);

        let sub = Subscription {
            id: sub_id.clone(),
            merchant_account_id: merchant_account_id.to_string(),
            plan_id: plan.id.clone(),
            status: SubscriptionStatus::Active,
            started_at: now.clone(),
            expires_at: expires_at.clone(),
            cancelled_at: None,
            created_at: now.clone(),
            updated_at: now.clone(),
        };
        self.repo.create_subscription(conn, &sub)?;

        // 5. Update / Create Account Entitlement
        let ent = MerchantAccountEntitlement {
            id: generate_id("acct_ent"),
            merchant_account_id: merchant_account_id.to_string(),
            subscription_id: Some(sub_id.clone()),
            state: AccountEntitlementState::Active,
            source: AccountEntitlementSource::Subscription,
            granted_at: now.clone(),
            expires_at: expires_at.clone(),
            revoked_at: None,
            created_at: now.clone(),
            updated_at: now.clone(),
        };
        self.repo.create_or_replace_account_entitlement(conn, &ent)?;

        self.record_audit(
            conn,
            actor_id,
            "SUBSCRIPTION_ACTIVATED",
            "subscriptions",
            &sub_id,
            &format!("{{\"plan_code\":\"{}\",\"expires_at\":{:?}}}", plan.code.as_str(), expires_at),
        )?;
        self.record_audit(
            conn,
            actor_id,
            "ACCOUNT_ENTITLEMENT_GRANTED",
            "merchant_account_entitlements",
            merchant_account_id,
            "{\"state\":\"ACTIVE\",\"source\":\"SUBSCRIPTION\"}",
        )?;

        Ok(SubscriptionDto {
            id: sub.id,
            merchant_account_id: sub.merchant_account_id,
            plan_id: sub.plan_id,
            plan_code: Some(plan.code.as_str().to_string()),
            plan_name: Some(plan.name),
            status: sub.status.as_str().to_string(),
            started_at: sub.started_at,
            expires_at: sub.expires_at,
            cancelled_at: sub.cancelled_at,
            created_at: sub.created_at,
            updated_at: sub.updated_at,
        })
    }

    /// Starts a trial subscription for a merchant account with explicit expiration.
    pub fn start_trial(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        duration_days: Option<u32>,
        actor_id: Option<&str>,
    ) -> Result<SubscriptionDto, SubscriptionError> {
        // 1. Verify merchant account
        let acct_status = self.repo.get_merchant_account_status(conn, merchant_account_id)?
            .ok_or_else(|| SubscriptionError::MerchantAccountNotFound(merchant_account_id.to_string()))?;
        if acct_status != "ACTIVE" {
            return Err(SubscriptionError::MerchantAccountInactive(merchant_account_id.to_string()));
        }

        // 1b. Verify trial eligibility: merchant must not have already used a trial
        let has_prior_trial: bool = conn
            .query_row(
                "SELECT COUNT(*) FROM subscriptions s
                 JOIN subscription_plans p ON s.plan_id = p.id
                 WHERE s.merchant_account_id = ?1 AND (p.code = 'TRIAL' OR s.status = 'TRIAL')",
                rusqlite::params![merchant_account_id],
                |r| r.get::<_, i64>(0),
            )
            .map(|c| c > 0)
            .unwrap_or(false);

        if has_prior_trial {
            return Err(SubscriptionError::TrialIneligible(format!(
                "Merchant account '{}' is not eligible for trial: trial already utilized",
                merchant_account_id
            )));
        }

        // 2. Resolve Trial plan
        let plan = match self.get_plan(conn, "TRIAL") {
            Ok(p) => p,
            Err(_) => self.get_plan(conn, "plan_trial")?,
        };

        let now = now_timestamp();
        let trial_days = duration_days.unwrap_or(14);
        let expires_at = Some(timestamp_plus_days(trial_days));

        // 3. Supersede prior active subscriptions
        self.repo.expire_active_subscriptions_for_account(conn, merchant_account_id, &now)?;

        // 4. Create Trial subscription
        let sub_id = generate_id("sub_trial");
        let sub = Subscription {
            id: sub_id.clone(),
            merchant_account_id: merchant_account_id.to_string(),
            plan_id: plan.id.clone(),
            status: SubscriptionStatus::Trial,
            started_at: now.clone(),
            expires_at: expires_at.clone(),
            cancelled_at: None,
            created_at: now.clone(),
            updated_at: now.clone(),
        };
        self.repo.create_subscription(conn, &sub)?;

        // 5. Grant Account Entitlement
        let ent = MerchantAccountEntitlement {
            id: generate_id("acct_ent"),
            merchant_account_id: merchant_account_id.to_string(),
            subscription_id: Some(sub_id.clone()),
            state: AccountEntitlementState::Active,
            source: AccountEntitlementSource::Subscription,
            granted_at: now.clone(),
            expires_at: expires_at.clone(),
            revoked_at: None,
            created_at: now.clone(),
            updated_at: now.clone(),
        };
        self.repo.create_or_replace_account_entitlement(conn, &ent)?;

        self.record_audit(
            conn,
            actor_id,
            "TRIAL_STARTED",
            "subscriptions",
            &sub_id,
            &format!("{{\"duration_days\":{},\"expires_at\":{:?}}}", trial_days, expires_at),
        )?;
        self.record_audit(
            conn,
            actor_id,
            "ACCOUNT_ENTITLEMENT_GRANTED",
            "merchant_account_entitlements",
            merchant_account_id,
            "{\"state\":\"ACTIVE\",\"source\":\"SUBSCRIPTION\"}",
        )?;

        Ok(SubscriptionDto {
            id: sub.id,
            merchant_account_id: sub.merchant_account_id,
            plan_id: sub.plan_id,
            plan_code: Some(plan.code.as_str().to_string()),
            plan_name: Some(plan.name),
            status: sub.status.as_str().to_string(),
            started_at: sub.started_at,
            expires_at: sub.expires_at,
            cancelled_at: sub.cancelled_at,
            created_at: sub.created_at,
            updated_at: sub.updated_at,
        })
    }

    /// Non-destructively cancels the active subscription and revokes account entitlement.
    /// Preserves all historical records.
    pub fn cancel_subscription(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        reason: Option<&str>,
        actor_id: Option<&str>,
    ) -> Result<SubscriptionDto, SubscriptionError> {
        let active_sub = self.repo.get_active_subscription_for_account(conn, merchant_account_id)?
            .ok_or_else(|| SubscriptionError::SubscriptionNotFound(format!("No active subscription for account '{}'", merchant_account_id)))?;

        let now = now_timestamp();
        self.repo.cancel_subscription(conn, &active_sub.id, &now, &now)?;

        // Invalidate account entitlement
        self.repo.update_account_entitlement_state(
            conn,
            merchant_account_id,
            AccountEntitlementState::Revoked,
            Some(&now),
            &now,
        )?;

        self.record_audit(
            conn,
            actor_id,
            "SUBSCRIPTION_CANCELLED",
            "subscriptions",
            &active_sub.id,
            &format!("{{\"reason\":{:?}}}", reason),
        )?;
        self.record_audit(
            conn,
            actor_id,
            "ACCOUNT_ENTITLEMENT_REVOKED",
            "merchant_account_entitlements",
            merchant_account_id,
            &format!("{{\"reason\":{:?}}}", reason),
        )?;

        let plan = self.repo.get_plan_by_id(conn, &active_sub.plan_id)?;

        Ok(SubscriptionDto {
            id: active_sub.id,
            merchant_account_id: active_sub.merchant_account_id,
            plan_id: active_sub.plan_id,
            plan_code: plan.as_ref().map(|p| p.code.as_str().to_string()),
            plan_name: plan.map(|p| p.name),
            status: SubscriptionStatus::Cancelled.as_str().to_string(),
            started_at: active_sub.started_at,
            expires_at: active_sub.expires_at,
            cancelled_at: Some(now.clone()),
            created_at: active_sub.created_at,
            updated_at: now,
        })
    }

    // ============================================================================================
    // 3. DETERMINISTIC EVALUATION & ACCESS CONTROL
    // ============================================================================================

    /// Deterministically evaluates a subscription record against current time.
    /// Returns (EffectiveStatus, is_currently_valid_for_access).
    pub fn evaluate_subscription_status(&self, sub: &Subscription, now: &str) -> (SubscriptionStatus, bool) {
        match sub.status {
            SubscriptionStatus::Cancelled => (SubscriptionStatus::Cancelled, false),
            SubscriptionStatus::Expired => (SubscriptionStatus::Expired, false),
            SubscriptionStatus::Active => {
                if let Some(ref exp) = sub.expires_at {
                    if now >= exp.as_str() {
                        (SubscriptionStatus::Expired, false)
                    } else {
                        (SubscriptionStatus::Active, true)
                    }
                } else {
                    (SubscriptionStatus::Active, true)
                }
            }
            SubscriptionStatus::Trial => {
                if let Some(ref exp) = sub.expires_at {
                    if now >= exp.as_str() {
                        (SubscriptionStatus::Expired, false)
                    } else {
                        (SubscriptionStatus::Trial, true)
                    }
                } else {
                    (SubscriptionStatus::Trial, true)
                }
            }
        }
    }

    /// Evaluates account entitlement state against current time.
    pub fn evaluate_entitlement_state(&self, ent: &MerchantAccountEntitlement, now: &str) -> (AccountEntitlementState, bool) {
        match ent.state {
            AccountEntitlementState::Revoked => (AccountEntitlementState::Revoked, false),
            AccountEntitlementState::Expired => (AccountEntitlementState::Expired, false),
            AccountEntitlementState::Active => {
                if let Some(ref exp) = ent.expires_at {
                    if now >= exp.as_str() {
                        (AccountEntitlementState::Expired, false)
                    } else {
                        (AccountEntitlementState::Active, true)
                    }
                } else {
                    (AccountEntitlementState::Active, true)
                }
            }
        }
    }

    /// Fetches a complete overview of the merchant account's subscription & entitlement state.
    pub fn get_subscription_overview(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
    ) -> Result<SubscriptionOverviewDto, SubscriptionError> {
        let now = now_timestamp();

        let entitlement = self.repo.get_account_entitlement(conn, merchant_account_id)?;
        let latest_sub = if let Some(ref ent) = entitlement {
            if let Some(ref sub_id) = ent.subscription_id {
                self.repo.get_subscription_by_id(conn, sub_id)?
            } else {
                self.repo.get_latest_subscription_for_account(conn, merchant_account_id)?
            }
        } else {
            self.repo.get_latest_subscription_for_account(conn, merchant_account_id)?
        };
        let plan = if let Some(ref sub) = latest_sub {
            self.repo.get_plan_by_id(conn, &sub.plan_id)?
        } else {
            None
        };

        let (effective_sub_status, is_sub_valid) = if let Some(ref sub) = latest_sub {
            let (status, valid) = self.evaluate_subscription_status(sub, &now);
            (status.as_str().to_string(), valid)
        } else {
            ("NONE".to_string(), false)
        };

        let (effective_ent_state, is_ent_valid) = if let Some(ref ent) = entitlement {
            let (state, valid) = self.evaluate_entitlement_state(ent, &now);
            (state.as_str().to_string(), valid)
        } else {
            ("INACTIVE".to_string(), false)
        };

        let can_access = is_sub_valid && is_ent_valid;

        let has_prior_trial: bool = conn
            .query_row(
                "SELECT COUNT(*) FROM subscriptions s
                 JOIN subscription_plans p ON s.plan_id = p.id
                 WHERE s.merchant_account_id = ?1 AND (p.code = 'TRIAL' OR s.status = 'TRIAL')",
                rusqlite::params![merchant_account_id],
                |r| r.get::<_, i64>(0),
            )
            .map(|c| c > 0)
            .unwrap_or(false);
        let is_trial_eligible = !has_prior_trial;

        Ok(SubscriptionOverviewDto {
            merchant_account_id: merchant_account_id.to_string(),
            plan: plan.map(Into::into),
            subscription: latest_sub.map(|s| SubscriptionDto {
                id: s.id,
                merchant_account_id: s.merchant_account_id,
                plan_id: s.plan_id,
                plan_code: None,
                plan_name: None,
                status: s.status.as_str().to_string(),
                started_at: s.started_at,
                expires_at: s.expires_at,
                cancelled_at: s.cancelled_at,
                created_at: s.created_at,
                updated_at: s.updated_at,
            }),
            account_entitlement: entitlement.map(Into::into),
            effective_subscription_status: effective_sub_status,
            effective_entitlement_state: effective_ent_state,
            can_access,
            is_trial_eligible,
        })
    }

    /// Evaluates multi-layered access authorization to Merchant OS:
    /// 1. Merchant Account ACTIVE
    /// 2. Subscription valid (ACTIVE/TRIAL, not expired, not cancelled)
    /// 3. Account Entitlement ACTIVE
    /// 4. Device exists, belongs to Merchant Account, and is ACTIVE
    /// 5. Device Entitlement ACTIVE (Build 03)
    pub fn can_access_merchant_os(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        device_id: Option<&str>,
    ) -> Result<AccessEvaluationResult, SubscriptionError> {
        let now = now_timestamp();

        // Monotonic clock evaluation & rollback protection
        // Uses effective_now = max(current_time, max_observed) so an expired subscription
        // can NEVER be revived by rolling back the clock, while unexpired subscriptions
        // receive a clock_warning and can continue essential offline business operations.
        let clock_eval = crate::license::clock::evaluate_monotonic_clock(conn, &now);
        let effective_now = clock_eval.effective_time().to_string();
        let clock_warning = clock_eval.clock_warning();

        // 1. Merchant Account check
        let acct_status = self.repo.get_merchant_account_status(conn, merchant_account_id)?
            .ok_or_else(|| SubscriptionError::MerchantAccountNotFound(merchant_account_id.to_string()))?;
        if acct_status != "ACTIVE" {
            return Ok(AccessEvaluationResult {
                allowed: false,
                reason: Some(format!("MERCHANT_ACCOUNT_INACTIVE ({})", acct_status)),
                merchant_account_id: merchant_account_id.to_string(),
                device_id: device_id.map(ToString::to_string),
                subscription_status: None,
                account_entitlement_state: None,
                device_status: None,
                device_entitlement_state: None,
                clock_warning,
            });
        }

        // 2. Subscription check (evaluated against monotonic effective_now)
        let latest_sub = self.repo.get_latest_subscription_for_account(conn, merchant_account_id)?;
        let (sub_status_str, sub_valid) = if let Some(ref sub) = latest_sub {
            let (status, valid) = self.evaluate_subscription_status(sub, &effective_now);
            (Some(status.as_str().to_string()), valid)
        } else {
            (None, false)
        };

        if !sub_valid {
            let reason = match sub_status_str.as_deref() {
                Some("CANCELLED") => "SUBSCRIPTION_CANCELLED",
                Some("EXPIRED") => "SUBSCRIPTION_EXPIRED",
                _ => "NO_VALID_SUBSCRIPTION",
            };
            return Ok(AccessEvaluationResult {
                allowed: false,
                reason: Some(reason.to_string()),
                merchant_account_id: merchant_account_id.to_string(),
                device_id: device_id.map(ToString::to_string),
                subscription_status: sub_status_str,
                account_entitlement_state: None,
                device_status: None,
                device_entitlement_state: None,
                clock_warning,
            });
        }

        // 3. Account Entitlement check (evaluated against monotonic effective_now)
        let acct_ent = self.repo.get_account_entitlement(conn, merchant_account_id)?;
        let (ent_state_str, ent_valid) = if let Some(ref ent) = acct_ent {
            let (state, valid) = self.evaluate_entitlement_state(ent, &effective_now);
            (Some(state.as_str().to_string()), valid)
        } else {
            (None, false)
        };

        if !ent_valid {
            let reason = match ent_state_str.as_deref() {
                Some("REVOKED") => "ACCOUNT_ENTITLEMENT_REVOKED",
                Some("EXPIRED") => "ACCOUNT_ENTITLEMENT_EXPIRED",
                _ => "ACCOUNT_ENTITLEMENT_INACTIVE",
            };
            return Ok(AccessEvaluationResult {
                allowed: false,
                reason: Some(reason.to_string()),
                merchant_account_id: merchant_account_id.to_string(),
                device_id: device_id.map(ToString::to_string),
                subscription_status: sub_status_str,
                account_entitlement_state: ent_state_str,
                device_status: None,
                device_entitlement_state: None,
                clock_warning,
            });
        }

        // 4. Device check (if specified)
        let mut dev_status_str = None;
        let mut dev_ent_state_str = None;

        if let Some(did) = device_id {
            let dev_info = self.repo.get_device_details(conn, merchant_account_id, did)?;
            if dev_info.is_none() {
                return Ok(AccessEvaluationResult {
                    allowed: false,
                    reason: Some("DEVICE_NOT_FOUND".to_string()),
                    merchant_account_id: merchant_account_id.to_string(),
                    device_id: Some(did.to_string()),
                    subscription_status: sub_status_str,
                    account_entitlement_state: ent_state_str,
                    device_status: None,
                    device_entitlement_state: None,
                    clock_warning,
                });
            }

            let (dev_acct_id, dev_status) = dev_info.unwrap();
            dev_status_str = Some(dev_status.clone());

            if dev_acct_id != merchant_account_id {
                return Ok(AccessEvaluationResult {
                    allowed: false,
                    reason: Some("DEVICE_ACCOUNT_MISMATCH".to_string()),
                    merchant_account_id: merchant_account_id.to_string(),
                    device_id: Some(did.to_string()),
                    subscription_status: sub_status_str,
                    account_entitlement_state: ent_state_str,
                    device_status: dev_status_str,
                    device_entitlement_state: None,
                    clock_warning,
                });
            }

            if dev_status == "REVOKED" {
                return Ok(AccessEvaluationResult {
                    allowed: false,
                    reason: Some("DEVICE_REVOKED".to_string()),
                    merchant_account_id: merchant_account_id.to_string(),
                    device_id: Some(did.to_string()),
                    subscription_status: sub_status_str,
                    account_entitlement_state: ent_state_str,
                    device_status: dev_status_str,
                    device_entitlement_state: None,
                    clock_warning,
                });
            }

            // 5. Device Entitlement check (Build 03)
            if let Some((d_state, d_exp)) = self.repo.get_device_access_entitlement(conn, merchant_account_id, did)? {
                dev_ent_state_str = Some(d_state.clone());
                if d_state == "REVOKED" {
                    return Ok(AccessEvaluationResult {
                        allowed: false,
                        reason: Some("DEVICE_ENTITLEMENT_REVOKED".to_string()),
                        merchant_account_id: merchant_account_id.to_string(),
                        device_id: Some(did.to_string()),
                        subscription_status: sub_status_str,
                        account_entitlement_state: ent_state_str,
                        device_status: dev_status_str,
                        device_entitlement_state: dev_ent_state_str,
                        clock_warning,
                    });
                }
                if let Some(exp) = d_exp {
                    if effective_now > exp {
                        return Ok(AccessEvaluationResult {
                            allowed: false,
                            reason: Some("DEVICE_ENTITLEMENT_EXPIRED".to_string()),
                            merchant_account_id: merchant_account_id.to_string(),
                            device_id: Some(did.to_string()),
                            subscription_status: sub_status_str,
                            account_entitlement_state: ent_state_str,
                            device_status: dev_status_str,
                            device_entitlement_state: Some("EXPIRED".to_string()),
                            clock_warning,
                        });
                    }
                }
                if d_state != "ACTIVE" {
                    return Ok(AccessEvaluationResult {
                        allowed: false,
                        reason: Some("DEVICE_ENTITLEMENT_INACTIVE".to_string()),
                        merchant_account_id: merchant_account_id.to_string(),
                        device_id: Some(did.to_string()),
                        subscription_status: sub_status_str,
                        account_entitlement_state: ent_state_str,
                        device_status: dev_status_str,
                        device_entitlement_state: dev_ent_state_str,
                        clock_warning,
                    });
                }
            }
        }

        // Access Granted across all boundaries
        Ok(AccessEvaluationResult {
            allowed: true,
            reason: None,
            merchant_account_id: merchant_account_id.to_string(),
            device_id: device_id.map(ToString::to_string),
            subscription_status: sub_status_str,
            account_entitlement_state: ent_state_str,
            device_status: dev_status_str,
            device_entitlement_state: dev_ent_state_str,
            clock_warning,
        })
    }

    /// Checks whether a specific operation category is permitted.
    /// Essential offline operations ("POS", "BILLING", "INVENTORY", "PURCHASE", "REPORTS") are permitted
    /// during a clock rollback warning provided subscription and device entitlements are unexpired.
    /// Genuinely restricted operations ("LICENSE_MANAGEMENT", "LICENSE_IMPORT", "DEVICE_ACTIVATION", "CLOUD_SYNC", "SUBSCRIPTION_RENEWAL")
    /// are strictly rejected if a clock rollback is detected.
    pub fn is_operation_allowed(
        &self,
        access: &AccessEvaluationResult,
        operation: &str,
    ) -> (bool, Option<String>) {
        if !access.allowed {
            return (false, access.reason.clone());
        }

        let op = operation.trim().to_uppercase();
        if access.clock_warning.is_some() {
            match op.as_str() {
                "LICENSE_MANAGEMENT"
                | "LICENSE_IMPORT"
                | "DEVICE_ACTIVATION"
                | "CLOUD_SYNC"
                | "SUBSCRIPTION_RENEWAL" => (
                    false,
                    Some(
                        "RESTRICTED_OPERATION_DURING_CLOCK_ROLLBACK: Operation requires an accurate system clock"
                            .to_string(),
                    ),
                ),
                _ => (true, None),
            }
        } else {
            (true, None)
        }
    }
}
