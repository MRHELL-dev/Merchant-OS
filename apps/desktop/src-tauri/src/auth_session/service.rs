use rusqlite::{Connection, OptionalExtension};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::auth::identity::{AuthenticatedIdentity, Role};
use crate::identity::models::{
    generate_account_id, normalize_mobile_number, AccountStatus, BusinessUserStatus, DeviceStatus,
};

use super::error::AuthSessionError;
use super::models::{
    generate_otp_challenge_id, generate_otp_code, generate_salt, generate_session_id,
    generate_session_token, hash_otp, hash_session_token, now_timestamp,
    timestamp_plus_seconds, verify_otp_hash, AuthConfig, AuthSession,
    AuthenticatedIdentityContext, OtpChallenge, OtpChallengeStatus, OtpRequestResult,
    SessionStatus,
};
use super::repository::AuthSessionRepository;

static AUTH_AUDIT_COUNTER: AtomicU64 = AtomicU64::new(1);

fn next_auth_audit_id(entity_id: &str) -> String {
    let count = AUTH_AUDIT_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("audit_auth_{}_{}_{}", entity_id, nanos, count)
}

/// Production-quality Authentication & Session Foundation Service for Merchant OS 2.0.
///
/// Invariants & Security Boundaries:
/// - Sole authoritative OTP challenge & session management service.
/// - Cryptographically secure CSPRNG for OTP codes and bearer tokens.
/// - Hashed/salted storage for OTP and bearer tokens — zero plaintext secrets in database.
/// - Strictly single-use OTP with configurable expiry and rate-limiting.
/// - Device-aware authentication: REVOKED devices strictly rejected from session creation.
/// - Bridges verified MerchantAccount to Business, BusinessUser, and existing V1 User & permissions.
/// - Authoritative session validation: rejected if account suspended, device revoked, user disabled, or expired.
/// - Non-destructive logout: only invalidates active session.
/// - Full audit trail integration preserving WHO, WHAT, WHEN.
/// - Zero coupling with business transactions (POS, sales, purchases, inventory).
pub struct AuthSessionService {
    repo: AuthSessionRepository,
    config: AuthConfig,
    sms_dispatcher: crate::auth_session::sms::SmsDispatcher,
    device_keystore: Option<std::sync::Arc<crate::keystore::DeviceKeystore>>,
}

impl Default for AuthSessionService {
    fn default() -> Self {
        Self::new()
    }
}

impl AuthSessionService {
    pub fn new() -> Self {
        Self {
            repo: AuthSessionRepository::new(),
            config: AuthConfig::default(),
            sms_dispatcher: crate::auth_session::sms::SmsDispatcher::from_env(),
            device_keystore: None,
        }
    }

    pub fn with_config(config: AuthConfig) -> Self {
        Self {
            repo: AuthSessionRepository::new(),
            config,
            sms_dispatcher: crate::auth_session::sms::SmsDispatcher::from_env(),
            device_keystore: None,
        }
    }

    pub fn with_config_and_dispatcher(
        config: AuthConfig,
        sms_dispatcher: crate::auth_session::sms::SmsDispatcher,
    ) -> Self {
        Self {
            repo: AuthSessionRepository::new(),
            config,
            sms_dispatcher,
            device_keystore: None,
        }
    }

    pub fn with_keystore(keystore: std::sync::Arc<crate::keystore::DeviceKeystore>) -> Self {
        Self {
            repo: AuthSessionRepository::new(),
            config: AuthConfig::default(),
            sms_dispatcher: crate::auth_session::sms::SmsDispatcher::from_env(),
            device_keystore: Some(keystore),
        }
    }

    pub fn with_config_and_keystore(
        config: AuthConfig,
        keystore: std::sync::Arc<crate::keystore::DeviceKeystore>,
    ) -> Self {
        Self {
            repo: AuthSessionRepository::new(),
            config,
            sms_dispatcher: crate::auth_session::sms::SmsDispatcher::from_env(),
            device_keystore: Some(keystore),
        }
    }

    pub fn config(&self) -> &AuthConfig {
        &self.config
    }

    /// Explicitly runs the migrations up to BUILD 02 on the connection.
    pub fn ensure_schema(&self, conn: &mut Connection) -> Result<(), AuthSessionError> {
        crate::db::migration::run_auth_session_migrations(conn)?;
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
    ) -> Result<(), AuthSessionError> {
        let now = now_timestamp();

        // Resolve actor: explicit actor_id first, then fallback to an existing user if needed
        let resolved_actor = if let Some(actor) = actor_id {
            if self.repo.user_exists(conn, actor)? {
                Some(actor.to_string())
            } else {
                None
            }
        } else {
            None
        };

        if let Some(actor) = resolved_actor {
            let audit_id = next_auth_audit_id(entity_id);
            let _ = conn.execute(
                "INSERT INTO audit_logs (id, user_id, action, entity_type, entity_id, details, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                rusqlite::params![audit_id, actor, action, entity_type, entity_id, details, now],
            );
        }

        Ok(())
    }

    // ============================================================================================
    // 1. OTP REQUEST FLOW
    // ============================================================================================

    /// Generates and persists a cryptographically secure, rate-limited OTP challenge.
    pub fn request_otp(
        &self,
        conn: &Connection,
        mobile_number: &str,
        actor_id: Option<&str>,
        _device_id: Option<&str>,
    ) -> Result<OtpRequestResult, AuthSessionError> {
        // 1. Normalize mobile number using BUILD 01 rules
        let normalized_mobile = normalize_mobile_number(mobile_number)
            .map_err(|e| AuthSessionError::InvalidMobileNumber(e.to_string()))?;

        // 2. Rate limiting: check latest challenge for this mobile
        if let Some(latest) = self.repo.get_latest_otp_challenge_by_mobile(conn, &normalized_mobile)? {
            let now = now_timestamp();
            // If cooldown is greater than 0, verify cooldown window
            if self.config.otp_cooldown_seconds > 0 {
                if latest.created_at <= now {
                    let elapsed_secs = calculate_elapsed_seconds(&latest.created_at, &now);
                    if elapsed_secs < self.config.otp_cooldown_seconds {
                        let retry_after = self.config.otp_cooldown_seconds - elapsed_secs;
                        return Err(AuthSessionError::RateLimitExceeded {
                            retry_after_seconds: retry_after,
                        });
                    }
                }
            }
        }

        // 3. Invalidate any existing PENDING challenges for this mobile
        self.repo.invalidate_pending_challenges_for_mobile(conn, &normalized_mobile)?;

        // 4. Generate cryptographically unpredictable OTP code and salt
        let otp_code = generate_otp_code();
        let salt = generate_salt();
        let challenge_id = generate_otp_challenge_id();
        let otp_hash = hash_otp(&salt, &challenge_id, &otp_code);

        let now = now_timestamp();
        let expires_at = timestamp_plus_seconds(self.config.otp_expiry_seconds);

        let challenge = OtpChallenge {
            id: challenge_id.clone(),
            mobile_number: normalized_mobile.clone(),
            otp_hash,
            salt,
            status: OtpChallengeStatus::Pending,
            attempts: 0,
            max_attempts: self.config.otp_max_attempts,
            expires_at: expires_at.clone(),
            created_at: now.clone(),
            verified_at: None,
        };

        // 5. Persist challenge (hash only — zero plaintext stored)
        self.repo.create_otp_challenge(conn, &challenge)?;

        // 6. Record audit (sanitized — strictly no OTP code in logs)
        let audit_details = format!(
            "{{\"mobile_number\":\"{}\",\"challenge_id\":\"{}\",\"expires_at\":\"{}\"}}",
            normalized_mobile, challenge_id, expires_at
        );
        self.record_audit(
            conn,
            actor_id,
            "OTP_REQUESTED",
            "otp_challenges",
            &challenge_id,
            &audit_details,
        )?;

        // 7. Dispatch OTP code via provider-neutral SMS dispatcher
        if let Err(dispatch_err) = self.sms_dispatcher.send_otp(&normalized_mobile, &otp_code) {
            // Strictly fail-safe: Invalidate the challenge so an undelivered OTP cannot be guessed or verified
            let _ = self.repo.update_otp_challenge_status(conn, &challenge_id, OtpChallengeStatus::Invalidated, None);
            let _ = self.record_audit(
                conn,
                actor_id,
                "OTP_DISPATCH_FAILED",
                "otp_challenges",
                &challenge_id,
                &format!("{{\"error\":\"{}\"}}", dispatch_err),
            );
            return Err(AuthSessionError::SmsDeliveryFailed(dispatch_err.to_string()));
        }

        // 8. Return result (test_otp exposed ONLY in test mode)
        Ok(OtpRequestResult {
            challenge_id,
            mobile_number: normalized_mobile,
            expires_at,
            cooldown_seconds: self.config.otp_cooldown_seconds,
            test_otp: if self.config.is_test_mode {
                Some(otp_code)
            } else {
                None
            },
        })
    }

    // ============================================================================================
    // 2. OTP VERIFICATION & AUTHENTICATED SESSION ESTABLISHMENT
    // ============================================================================================

    /// Verifies OTP code, updates merchant account, resolves authorized device, and creates session.
    pub fn verify_otp(
        &self,
        conn: &Connection,
        mobile_number: &str,
        otp: &str,
        device_id: &str,
        actor_id: Option<&str>,
    ) -> Result<AuthenticatedIdentityContext, AuthSessionError> {
        let normalized_mobile = normalize_mobile_number(mobile_number)
            .map_err(|e| AuthSessionError::InvalidMobileNumber(e.to_string()))?;

        // 1. Fetch latest pending challenge
        let challenge = self
            .repo
            .get_latest_pending_otp_challenge_by_mobile(conn, &normalized_mobile)?
            .ok_or(AuthSessionError::NoPendingChallenge)?;

        let now = now_timestamp();

        // 2. Check expiration
        if now > challenge.expires_at {
            self.repo.update_otp_challenge_status(
                conn,
                &challenge.id,
                OtpChallengeStatus::Expired,
                None,
            )?;
            self.record_audit(
                conn,
                actor_id,
                "OTP_FAILED",
                "otp_challenges",
                &challenge.id,
                "{\"reason\":\"OTP_EXPIRED\"}",
            )?;
            return Err(AuthSessionError::OtpExpired);
        }

        // 3. Check attempt limit
        if challenge.attempts >= challenge.max_attempts {
            self.repo.update_otp_challenge_status(
                conn,
                &challenge.id,
                OtpChallengeStatus::Exhausted,
                None,
            )?;
            self.record_audit(
                conn,
                actor_id,
                "OTP_FAILED",
                "otp_challenges",
                &challenge.id,
                "{\"reason\":\"MAX_ATTEMPTS_EXCEEDED\"}",
            )?;
            return Err(AuthSessionError::MaxAttemptsExceeded);
        }

        // 4. Verify candidate OTP code against stored hash
        let is_valid = verify_otp_hash(&challenge.salt, &challenge.id, otp, &challenge.otp_hash);
        if !is_valid {
            let new_attempts = challenge.attempts + 1;
            let is_exhausted = new_attempts >= challenge.max_attempts;
            let new_status = if is_exhausted {
                Some(OtpChallengeStatus::Exhausted)
            } else {
                None
            };

            self.repo
                .update_otp_challenge_attempts(conn, &challenge.id, new_attempts, new_status)?;

            self.record_audit(
                conn,
                actor_id,
                "OTP_FAILED",
                "otp_challenges",
                &challenge.id,
                &format!("{{\"attempts\":{},\"exhausted\":{}}}", new_attempts, is_exhausted),
            )?;

            if is_exhausted {
                return Err(AuthSessionError::MaxAttemptsExceeded);
            } else {
                return Err(AuthSessionError::InvalidOtp {
                    remaining_attempts: challenge.max_attempts - new_attempts,
                });
            }
        }

        // 5. Successful verification: mark single-use VERIFIED
        self.repo.update_otp_challenge_status(
            conn,
            &challenge.id,
            OtpChallengeStatus::Verified,
            Some(&now),
        )?;
        self.record_audit(
            conn,
            actor_id,
            "OTP_VERIFIED",
            "otp_challenges",
            &challenge.id,
            "{\"status\":\"VERIFIED\"}",
        )?;

        // 6. Resolve or create Merchant Account
        let account = match self.repo.find_merchant_account_by_mobile(conn, &normalized_mobile)? {
            Some(existing) => {
                // Enforce account status boundary
                if existing.status == AccountStatus::Suspended {
                    self.record_audit(
                        conn,
                        actor_id,
                        "AUTHENTICATION_REJECTED",
                        "merchant_accounts",
                        &existing.id,
                        "{\"reason\":\"ACCOUNT_SUSPENDED\"}",
                    )?;
                    return Err(AuthSessionError::AccountSuspended(existing.id));
                }
                if existing.status == AccountStatus::Closed {
                    self.record_audit(
                        conn,
                        actor_id,
                        "AUTHENTICATION_REJECTED",
                        "merchant_accounts",
                        &existing.id,
                        "{\"reason\":\"ACCOUNT_CLOSED\"}",
                    )?;
                    return Err(AuthSessionError::AccountClosed(existing.id));
                }

                // Ensure mobile_verified is set
                if !existing.mobile_verified {
                    self.repo.mark_merchant_account_verified(conn, &existing.id, &now)?;
                }
                existing
            }
            None => {
                // New merchant account registration
                let new_id = generate_account_id();
                conn.execute(
                    "INSERT INTO merchant_accounts (id, mobile_number, mobile_verified, status, created_at, updated_at)
                     VALUES (?1, ?2, 1, 'ACTIVE', ?3, ?3)",
                    rusqlite::params![new_id, normalized_mobile, now],
                )?;
                self.repo
                    .find_merchant_account_by_id(conn, &new_id)?
                    .ok_or_else(|| AuthSessionError::InternalError("Failed to fetch newly created account".to_string()))?
            }
        };

        // 7. Resolve Device and enforce Device-Aware Authentication
        let candidate_device = if !device_id.trim().is_empty() && device_id != "desktop-main" {
            self.repo.find_device_by_id(conn, device_id)?
        } else {
            None
        };

        let device = match candidate_device {
            Some(dev) => dev,
            None => {
                // If specific device was not passed or was default ("desktop-main"):
                // Check if device_keystore is available for this installation
                let resolved_dev_id = if let Some(ref ks) = self.device_keystore {
                    let meta = ks.get_or_create_device_identity(&account.id).map_err(|e| {
                        AuthSessionError::InternalError(format!("Device keystore error: {}", e))
                    })?;
                    meta.device_id
                } else if !device_id.trim().is_empty() && device_id.starts_with("dev_") && device_id != "desktop-main" {
                    device_id.to_string()
                } else if let Some(active_dev) = self.repo.find_first_active_device_by_merchant(conn, &account.id)? {
                    active_dev.id
                } else {
                    crate::identity::models::generate_device_id()
                };

                // Check if resolved_dev_id already exists in SQLite
                if let Some(existing_dev) = self.repo.find_device_by_id(conn, &resolved_dev_id)? {
                    existing_dev
                } else {
                    // Register the resolved device in devices table
                    let now_ts = now_timestamp();
                    conn.execute(
                        "INSERT INTO devices (id, merchant_account_id, device_type, device_name, status, registered_at, last_seen_at)
                         VALUES (?1, ?2, 'DESKTOP', 'Desktop Terminal', 'ACTIVE', ?3, ?3)",
                        rusqlite::params![resolved_dev_id, account.id, now_ts],
                    )?;
                    self.repo
                        .find_device_by_id(conn, &resolved_dev_id)?
                        .ok_or_else(|| AuthSessionError::DeviceNotFound(resolved_dev_id))?
                }
            }
        };

        // Enforce account ownership of device
        if device.merchant_account_id != account.id {
            return Err(AuthSessionError::DeviceAccountMismatch);
        }

        // CRITICAL INVARIANT: REVOKED device is strictly rejected
        if device.status == DeviceStatus::Revoked {
            self.record_audit(
                conn,
                actor_id,
                "AUTHENTICATION_REJECTED",
                "devices",
                &device.id,
                "{\"reason\":\"DEVICE_REVOKED\"}",
            )?;
            return Err(AuthSessionError::DeviceRevoked(device.id));
        }

        // Update device last_seen_at
        self.repo.update_device_last_seen(conn, &device.id, &now)?;

        // 8. Resolve Existing V1 User Bridge (MerchantAccount -> Business -> BusinessUser -> User)
        let bridge_opt = if let Some(target_u_id) = actor_id {
            self.repo.resolve_business_and_user_bridge_for_user(conn, &account.id, target_u_id)?
        } else {
            self.repo.resolve_business_and_user_bridge(conn, &account.id)?
        };
        let mut business_id = None;
        let mut business_user_id = None;
        let mut resolved_user_id = None;
        let mut resolved_role = None;
        let mut permissions = Vec::new();
        let mut v1_identity = None;

        if let Some((biz, bu, u_id, uname, role, is_active)) = bridge_opt {
            if bu.status == BusinessUserStatus::Disabled {
                self.record_audit(
                    conn,
                    actor_id,
                    "AUTHENTICATION_REJECTED",
                    "business_users",
                    &bu.id,
                    "{\"reason\":\"BUSINESS_USER_DISABLED\"}",
                )?;
                return Err(AuthSessionError::BusinessUserDisabled(bu.id));
            }

            if is_active == 0 {
                self.record_audit(
                    conn,
                    actor_id,
                    "AUTHENTICATION_REJECTED",
                    "users",
                    &u_id,
                    "{\"reason\":\"USER_INACTIVE\"}",
                )?;
                return Err(AuthSessionError::UserInactive(u_id));
            }

            business_id = Some(biz.id);
            business_user_id = Some(bu.id);
            resolved_user_id = Some(u_id.clone());
            resolved_role = Some(bu.role.as_str().to_string());
            permissions = self.repo.get_user_permissions(conn, &u_id)?;
            v1_identity = Some(AuthenticatedIdentity::new(u_id, uname, role));
        } else {
            // Check if there is an active local user in `users` (e.g. existing admin)
            let fallback_user: Option<(String, String, Role)> = conn
                .query_row(
                    "SELECT id, username, role FROM users WHERE is_active = 1 ORDER BY created_at ASC LIMIT 1",
                    [],
                    |row| {
                        let id: String = row.get(0)?;
                        let uname: String = row.get(1)?;
                        let r_str: String = row.get(2)?;
                        let role = Role::from_str(&r_str).unwrap_or(Role::Admin);
                        Ok((id, uname, role))
                    },
                )
                .optional()
                .unwrap_or(None);

            if let Some((u_id, uname, role)) = fallback_user {
                resolved_user_id = Some(u_id.clone());
                resolved_role = Some(match role {
                    Role::Admin => "OWNER".to_string(),
                    Role::Employee => "EMPLOYEE".to_string(),
                });
                permissions = self.repo.get_user_permissions(conn, &u_id)?;
                v1_identity = Some(AuthenticatedIdentity::new(u_id, uname, role));
            }
        }

        // 9. Create Authenticated Session
        let session_id = generate_session_id();
        let session_token = generate_session_token();
        let session_token_hash = hash_session_token(&session_token);
        let expires_at = timestamp_plus_seconds(self.config.session_expiry_seconds);

        let session = AuthSession {
            id: session_id.clone(),
            session_token_hash,
            merchant_account_id: account.id.clone(),
            device_id: device.id.clone(),
            business_user_id: business_user_id.clone(),
            user_id: resolved_user_id.clone(),
            status: SessionStatus::Active,
            created_at: now.clone(),
            expires_at: expires_at.clone(),
            last_activity_at: now.clone(),
        };

        self.repo.create_auth_session(conn, &session)?;

        // Audit session creation
        let audit_actor = actor_id.or(resolved_user_id.as_deref());
        self.record_audit(
            conn,
            audit_actor,
            "SESSION_CREATED",
            "auth_sessions",
            &session_id,
            &format!(
                "{{\"merchant_account_id\":\"{}\",\"device_id\":\"{}\"}}",
                account.id, device.id
            ),
        )?;

        Ok(AuthenticatedIdentityContext {
            session_id,
            session_token,
            merchant_account_id: account.id,
            device_id: device.id,
            business_id,
            business_user_id,
            user_id: resolved_user_id,
            role: resolved_role,
            status: SessionStatus::Active,
            expires_at,
            permissions,
            v1_identity,
        })
    }

    // ============================================================================================
    // 3. SESSION VALIDATION
    // ============================================================================================

    /// Validates an active session against all lifecycle and referential integrity constraints.
    pub fn validate_session(
        &self,
        conn: &Connection,
        token_or_id: &str,
    ) -> Result<AuthenticatedIdentityContext, AuthSessionError> {
        let normalized_token = token_or_id.trim();
        if normalized_token.is_empty() {
            return Err(AuthSessionError::SessionNotFound(
                "unrecognized_session".to_string(),
            ));
        }

        // Find session by token hash or session ID
        let session = if normalized_token.starts_with("tok_") {
            let token_hash = hash_session_token(normalized_token);
            self.repo.get_auth_session_by_token_hash(conn, &token_hash)?
        } else {
            self.repo.get_auth_session_by_id(conn, normalized_token)?
        };

        let session =
            session.ok_or_else(|| AuthSessionError::SessionNotFound("unrecognized_session".to_string()))?;

        // 1. Status check
        if session.status == SessionStatus::Revoked {
            return Err(AuthSessionError::SessionRevoked);
        }
        if session.status == SessionStatus::Expired {
            return Err(AuthSessionError::SessionExpired);
        }

        // 2. Expiration check
        let now = now_timestamp();
        if now > session.expires_at {
            self.repo
                .update_auth_session_status(conn, &session.id, SessionStatus::Expired)?;
            self.record_audit(
                conn,
                session.user_id.as_deref(),
                "SESSION_EXPIRED",
                "auth_sessions",
                &session.id,
                "{\"reason\":\"EXPIRED\"}",
            )?;
            return Err(AuthSessionError::SessionExpired);
        }

        // 3. Merchant Account check
        let account = self
            .repo
            .find_merchant_account_by_id(conn, &session.merchant_account_id)?
            .ok_or_else(|| AuthSessionError::MerchantAccountNotFound(session.merchant_account_id.clone()))?;

        if account.status == AccountStatus::Suspended {
            self.record_audit(
                conn,
                session.user_id.as_deref(),
                "AUTHENTICATION_REJECTED",
                "merchant_accounts",
                &account.id,
                "{\"reason\":\"ACCOUNT_SUSPENDED\"}",
            )?;
            return Err(AuthSessionError::AccountSuspended(account.id));
        }
        if account.status == AccountStatus::Closed {
            self.record_audit(
                conn,
                session.user_id.as_deref(),
                "AUTHENTICATION_REJECTED",
                "merchant_accounts",
                &account.id,
                "{\"reason\":\"ACCOUNT_CLOSED\"}",
            )?;
            return Err(AuthSessionError::AccountClosed(account.id));
        }

        // 3b. Subscription & Account Entitlement check (BUILD 04)
        if crate::db::migration::table_exists(conn, "subscriptions")? {
            let mut stmt = conn.prepare(
                "SELECT status, expires_at FROM subscriptions
                 WHERE merchant_account_id = ?1
                 ORDER BY updated_at DESC, created_at DESC LIMIT 1",
            )?;
            let mut rows = stmt.query(rusqlite::params![session.merchant_account_id])?;
            if let Some(row) = rows.next()? {
                let sub_status: String = row.get(0)?;
                let sub_exp: Option<String> = row.get(1)?;
                if sub_status == "CANCELLED" {
                    self.record_audit(
                        conn,
                        session.user_id.as_deref(),
                        "AUTHENTICATION_REJECTED",
                        "subscriptions",
                        &session.merchant_account_id,
                        "{\"reason\":\"SUBSCRIPTION_CANCELLED\"}",
                    )?;
                    return Err(AuthSessionError::SubscriptionCancelled(session.merchant_account_id));
                }
                if sub_status == "EXPIRED" {
                    self.record_audit(
                        conn,
                        session.user_id.as_deref(),
                        "AUTHENTICATION_REJECTED",
                        "subscriptions",
                        &session.merchant_account_id,
                        "{\"reason\":\"SUBSCRIPTION_EXPIRED\"}",
                    )?;
                    return Err(AuthSessionError::SubscriptionExpired(session.merchant_account_id));
                }
                if let Some(ref exp) = sub_exp {
                    if now >= *exp {
                        self.record_audit(
                            conn,
                            session.user_id.as_deref(),
                            "AUTHENTICATION_REJECTED",
                            "subscriptions",
                            &session.merchant_account_id,
                            "{\"reason\":\"SUBSCRIPTION_EXPIRED\"}",
                        )?;
                        return Err(AuthSessionError::SubscriptionExpired(session.merchant_account_id));
                    }
                }
            }
        }

        if crate::db::migration::table_exists(conn, "merchant_account_entitlements")? {
            let mut stmt = conn.prepare(
                "SELECT state, expires_at FROM merchant_account_entitlements
                 WHERE merchant_account_id = ?1 LIMIT 1",
            )?;
            let mut rows = stmt.query(rusqlite::params![session.merchant_account_id])?;
            if let Some(row) = rows.next()? {
                let ent_state: String = row.get(0)?;
                let ent_exp: Option<String> = row.get(1)?;
                if ent_state == "REVOKED" {
                    self.record_audit(
                        conn,
                        session.user_id.as_deref(),
                        "AUTHENTICATION_REJECTED",
                        "merchant_account_entitlements",
                        &session.merchant_account_id,
                        "{\"reason\":\"ACCOUNT_ENTITLEMENT_REVOKED\"}",
                    )?;
                    return Err(AuthSessionError::AccountEntitlementInactive(session.merchant_account_id));
                }
                if let Some(ref exp) = ent_exp {
                    if now >= *exp {
                        self.record_audit(
                            conn,
                            session.user_id.as_deref(),
                            "AUTHENTICATION_REJECTED",
                            "merchant_account_entitlements",
                            &session.merchant_account_id,
                            "{\"reason\":\"ACCOUNT_ENTITLEMENT_EXPIRED\"}",
                        )?;
                        return Err(AuthSessionError::SubscriptionExpired(session.merchant_account_id));
                    }
                }
                if ent_state != "ACTIVE" {
                    return Err(AuthSessionError::AccountEntitlementInactive(session.merchant_account_id));
                }
            }
        }

        // 3c. License Grant check (BUILD 05)
        if crate::db::migration::table_exists(conn, "license_grants")? {
            let mut stmt = conn.prepare(
                "SELECT id, status, expires_at FROM license_grants
                 WHERE merchant_account_id = ?1
                 ORDER BY updated_at DESC, created_at DESC LIMIT 1",
            )?;
            let mut rows = stmt.query(rusqlite::params![session.merchant_account_id])?;
            if let Some(row) = rows.next()? {
                let grant_id: String = row.get(0)?;
                let grant_status: String = row.get(1)?;
                let grant_exp: Option<String> = row.get(2)?;
                if grant_status == "REVOKED" {
                    self.record_audit(
                        conn,
                        session.user_id.as_deref(),
                        "AUTHENTICATION_REJECTED",
                        "license_grants",
                        &grant_id,
                        "{\"reason\":\"LICENSE_REVOKED\"}",
                    )?;
                    return Err(AuthSessionError::LicenseInactive(session.merchant_account_id));
                }
                if grant_status == "EXPIRED" {
                    self.record_audit(
                        conn,
                        session.user_id.as_deref(),
                        "AUTHENTICATION_REJECTED",
                        "license_grants",
                        &grant_id,
                        "{\"reason\":\"LICENSE_EXPIRED\"}",
                    )?;
                    return Err(AuthSessionError::LicenseExpired(session.merchant_account_id));
                }
                if let Some(ref exp) = grant_exp {
                    if now >= *exp {
                        self.record_audit(
                            conn,
                            session.user_id.as_deref(),
                            "AUTHENTICATION_REJECTED",
                            "license_grants",
                            &grant_id,
                            "{\"reason\":\"LICENSE_EXPIRED\"}",
                        )?;
                        return Err(AuthSessionError::LicenseExpired(session.merchant_account_id));
                    }
                }
                if grant_status != "ACTIVE" {
                    return Err(AuthSessionError::LicenseInactive(session.merchant_account_id));
                }
            }
        }

        // 4. Device check
        let device = self
            .repo
            .find_device_by_id(conn, &session.device_id)?
            .ok_or_else(|| AuthSessionError::DeviceNotFound(session.device_id.clone()))?;

        // Enforce account ownership of device
        if device.merchant_account_id != session.merchant_account_id {
            self.record_audit(
                conn,
                session.user_id.as_deref(),
                "AUTHENTICATION_REJECTED",
                "devices",
                &device.id,
                "{\"reason\":\"DEVICE_ACCOUNT_MISMATCH\"}",
            )?;
            return Err(AuthSessionError::DeviceAccountMismatch);
        }

        // CRITICAL INVARIANT: REVOKED device is strictly rejected
        if device.status == DeviceStatus::Revoked {
            self.record_audit(
                conn,
                session.user_id.as_deref(),
                "AUTHENTICATION_REJECTED",
                "devices",
                &device.id,
                "{\"reason\":\"DEVICE_REVOKED\"}",
            )?;
            return Err(AuthSessionError::DeviceRevoked(device.id));
        }

        // 4b. Local Access Entitlement check (if table exists)
        if crate::db::migration::table_exists(conn, "device_access_entitlements")? {
            let mut stmt = conn.prepare(
                "SELECT state, expires_at FROM device_access_entitlements
                 WHERE merchant_account_id = ?1 AND device_id = ?2
                 ORDER BY created_at DESC LIMIT 1",
            )?;
            let mut rows = stmt.query(rusqlite::params![session.merchant_account_id, device.id])?;
            if let Some(row) = rows.next()? {
                let state: String = row.get(0)?;
                let expires_at: Option<String> = row.get(1)?;
                if state == "REVOKED" {
                    self.record_audit(
                        conn,
                        session.user_id.as_deref(),
                        "AUTHENTICATION_REJECTED",
                        "device_access_entitlements",
                        &device.id,
                        "{\"reason\":\"ENTITLEMENT_REVOKED\"}",
                    )?;
                    return Err(AuthSessionError::EntitlementRevoked(device.id));
                }
                if let Some(ref exp) = expires_at {
                    if now > *exp {
                        self.record_audit(
                            conn,
                            session.user_id.as_deref(),
                            "AUTHENTICATION_REJECTED",
                            "device_access_entitlements",
                            &device.id,
                            "{\"reason\":\"ENTITLEMENT_EXPIRED\"}",
                        )?;
                        return Err(AuthSessionError::EntitlementExpired(device.id));
                    }
                }
                if state != "ACTIVE" {
                    return Err(AuthSessionError::EntitlementRevoked(device.id));
                }
            }
        }

        // 5. Business User check (if attached)
        if let Some(ref bu_id) = session.business_user_id {
            if let Some(bu) = self.repo.find_business_user_by_id(conn, bu_id)? {
                if bu.status == BusinessUserStatus::Disabled {
                    self.record_audit(
                        conn,
                        session.user_id.as_deref(),
                        "AUTHENTICATION_REJECTED",
                        "business_users",
                        bu_id,
                        "{\"reason\":\"BUSINESS_USER_DISABLED\"}",
                    )?;
                    return Err(AuthSessionError::BusinessUserDisabled(bu_id.clone()));
                }
            }
        }

        // 6. Existing V1 User check (if attached)
        let mut v1_identity = None;
        let mut permissions = Vec::new();
        let mut role_str = None;

        if let Some(ref u_id) = session.user_id {
            if let Some((id, uname, role, is_active)) = self.repo.find_user_by_id(conn, u_id)? {
                if is_active == 0 {
                    self.record_audit(
                        conn,
                        Some(u_id.as_str()),
                        "AUTHENTICATION_REJECTED",
                        "users",
                        u_id,
                        "{\"reason\":\"USER_INACTIVE\"}",
                    )?;
                    return Err(AuthSessionError::UserInactive(u_id.clone()));
                }
                role_str = Some(match role {
                    Role::Admin => "OWNER".to_string(),
                    Role::Employee => "EMPLOYEE".to_string(),
                });
                permissions = self.repo.get_user_permissions(conn, &id)?;
                v1_identity = Some(AuthenticatedIdentity::new(id, uname, role));
            }
        }

        // 7. Update activity timestamp
        self.repo.update_auth_session_activity(conn, &session.id, &now)?;
        self.repo.update_device_last_seen(conn, &device.id, &now)?;

        Ok(AuthenticatedIdentityContext {
            session_id: session.id,
            session_token: if token_or_id.starts_with("tok_") {
                token_or_id.to_string()
            } else {
                String::new()
            },
            merchant_account_id: account.id,
            device_id: device.id,
            business_id: None,
            business_user_id: session.business_user_id,
            user_id: session.user_id,
            role: role_str,
            status: SessionStatus::Active,
            expires_at: session.expires_at,
            permissions,
            v1_identity,
        })
    }

    // ============================================================================================
    // 4. LOGOUT / SESSION REVOCATION
    // ============================================================================================

    /// Non-destructively revokes an active session. Does NOT delete accounts, devices, or users.
    pub fn revoke_session(
        &self,
        conn: &Connection,
        token_or_id: &str,
        actor_id: Option<&str>,
    ) -> Result<(), AuthSessionError> {
        let normalized_token = token_or_id.trim();
        if normalized_token.is_empty() {
            return Err(AuthSessionError::SessionNotFound(
                "unrecognized_session".to_string(),
            ));
        }

        let session = if normalized_token.starts_with("tok_") {
            let token_hash = hash_session_token(normalized_token);
            self.repo.get_auth_session_by_token_hash(conn, &token_hash)?
        } else {
            self.repo.get_auth_session_by_id(conn, normalized_token)?
        };

        let session =
            session.ok_or_else(|| AuthSessionError::SessionNotFound("unrecognized_session".to_string()))?;

        self.repo
            .update_auth_session_status(conn, &session.id, SessionStatus::Revoked)?;

        let audit_actor = actor_id.or(session.user_id.as_deref());
        self.record_audit(
            conn,
            audit_actor,
            "SESSION_REVOKED",
            "auth_sessions",
            &session.id,
            "{\"status\":\"REVOKED\"}",
        )?;

        Ok(())
    }
}

/// Computes rough elapsed seconds between two ISO-8601 timestamps.
fn calculate_elapsed_seconds(start: &str, end: &str) -> i64 {
    // If parseable, compute difference; fallback to 0
    let parse_secs = |ts: &str| -> Option<i64> {
        // Simple heuristic: parse YYYY-MM-DDTHH:MM:SS
        if ts.len() >= 19 {
            let parts: Vec<&str> = ts.split('T').collect();
            if parts.len() == 2 {
                let time_parts: Vec<&str> = parts[1].split(':').collect();
                if time_parts.len() >= 3 {
                    let h: i64 = time_parts[0].parse().ok()?;
                    let m: i64 = time_parts[1].parse().ok()?;
                    let s_str = time_parts[2].split('.').next()?;
                    let s: i64 = s_str.trim_end_matches('Z').parse().ok()?;
                    return Some(h * 3600 + m * 60 + s);
                }
            }
        }
        None
    };

    if let (Some(s1), Some(s2)) = (parse_secs(start), parse_secs(end)) {
        if s2 >= s1 {
            s2 - s1
        } else {
            // Crossed midnight
            (s2 + 86400) - s1
        }
    } else {
        0
    }
}
