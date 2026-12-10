use argon2::password_hash::rand_core::{OsRng, RngCore};
use ed25519_dalek::VerifyingKey;
use rusqlite::Connection;

use super::crypto::{
    build_canonical_payload, parse_verifying_key_hex, verify_signature, OFFICIAL_PUBLIC_KEY_HEX,
};
use super::error::LicenseError;
use super::models::{
    now_iso, DeviceBindingMode, ImportLicenseTokenPayload, LicenseAccessDecision,
    LicenseActivation, LicenseActivationDto, LicenseActivationStatus, LicenseGrant,
    LicenseGrantDto, LicenseOverviewDto, LicenseStatus,
};
use super::repository::LicenseRepository;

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

#[derive(Clone)]
pub struct LicenseService {
    verifying_key: VerifyingKey,
}

impl Default for LicenseService {
    fn default() -> Self {
        Self::new()
    }
}

impl LicenseService {
    pub fn new() -> Self {
        let key = parse_verifying_key_hex(OFFICIAL_PUBLIC_KEY_HEX)
            .expect("Embedded official public key must be valid 32-byte Ed25519 hex");
        Self { verifying_key: key }
    }

    pub fn with_verifying_key(key: VerifyingKey) -> Self {
        Self { verifying_key: key }
    }

    pub fn ensure_schema(&self, conn: &mut Connection) -> Result<(), LicenseError> {
        crate::db::migration::run_license_migrations(conn)?;
        Ok(())
    }

    fn record_audit(
        &self,
        conn: &Connection,
        user_id: Option<&str>,
        action: &str,
        entity_type: &str,
        entity_id: &str,
        details: &str,
    ) {
        let now = now_iso();
        let audit_id = generate_id("aud_lic");
        let fallback_user: Option<String> = if user_id.is_none() {
            conn.query_row("SELECT id FROM users LIMIT 1", [], |r| r.get(0))
                .ok()
        } else {
            None
        };
        let actor = user_id.or(fallback_user.as_deref());

        if let Some(uid) = actor {
            let _ = conn.execute(
                "INSERT INTO audit_logs (id, user_id, action, entity_type, entity_id, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![
                    audit_id,
                    uid,
                    format!("{}: {}", action, details),
                    entity_type,
                    entity_id,
                    now
                ],
            );
        }
    }

    pub fn import_license(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        license_token_or_json: &str,
        user_id: Option<&str>,
    ) -> Result<LicenseGrantDto, LicenseError> {
        let trimmed = license_token_or_json.trim();

        // 1. Parse JSON directly or base64 decode
        let json_str = if trimmed.starts_with('{') {
            trimmed.to_string()
        } else {
            match hex::decode(trimmed) {
                Ok(bytes) => String::from_utf8(bytes).map_err(|e| LicenseError::Json(e.to_string()))?,
                Err(_) => match base64::Engine::decode(&base64::engine::general_purpose::STANDARD, trimmed) {
                    Ok(bytes) => String::from_utf8(bytes).map_err(|e| LicenseError::Json(e.to_string()))?,
                    Err(_) => trimmed.to_string(),
                },
            }
        };

        let token: ImportLicenseTokenPayload =
            serde_json::from_str(&json_str).map_err(|e| LicenseError::Json(e.to_string()))?;

        // 2. Validate license version
        if token.license_version != 1 {
            return Err(LicenseError::LicenseInvalidVersion(token.license_version));
        }

        // 3. Multi-account isolation: license must belong to the caller merchant account
        if token.merchant_account_id != merchant_account_id {
            self.record_audit(
                conn,
                user_id,
                "LICENSE_VERIFICATION_FAILED",
                "license_grant",
                &token.license_id,
                "Merchant Account ID in license does not match target account",
            );
            return Err(LicenseError::MerchantAccountMismatch);
        }

        // 4. Verify Merchant Account exists and is ACTIVE
        let account_status: Option<String> = conn
            .query_row(
                "SELECT status FROM merchant_accounts WHERE id = ?1",
                rusqlite::params![merchant_account_id],
                |r| r.get(0),
            )
            .ok();

        match account_status.as_deref() {
            Some("ACTIVE") => {}
            _ => return Err(LicenseError::MerchantAccountMismatch),
        }

        // 5. Verify underlying Subscription exists and belongs to Merchant Account
        let sub_info: Option<(String, String)> = conn
            .query_row(
                "SELECT id, status FROM subscriptions WHERE id = ?1 AND merchant_account_id = ?2",
                rusqlite::params![token.subscription_id, merchant_account_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok();

        match sub_info {
            Some((_, status)) if status == "ACTIVE" || status == "TRIAL" => {}
            _ => return Err(LicenseError::SubscriptionMismatch),
        }

        // 6. Build and verify canonical payload
        let canonical = build_canonical_payload(
            &token.license_id,
            &token.merchant_account_id,
            &token.subscription_id,
            &token.plan_code,
            &token.valid_from,
            token.expires_at.as_deref(),
            token.device_limit,
            &token.device_binding_mode,
            token.license_version,
        );

        // Strict cryptographic Ed25519 signature verification against official embedded public key.
        // No development or legacy signature bypasses are permitted on import.
        verify_signature(&self.verifying_key, &canonical, &token.signature)?;

        // 7. Monotonic clock and deterministic expiration check
        let now = now_iso();
        let effective_now = super::clock::verify_and_update_monotonic_clock(conn, &now)?;
        if let Some(exp) = &token.expires_at {
            if effective_now.as_str() >= exp.as_str() {
                self.record_audit(
                    conn,
                    user_id,
                    "LICENSE_EXPIRED",
                    "license_grant",
                    &token.license_id,
                    "Attempted import of already-expired license grant",
                );
                return Err(LicenseError::LicenseExpired);
            }
        }

        // 8. Supersede any currently active license grant for this merchant account
        if let Some(existing) =
            LicenseRepository::find_active_grant_by_account(conn, merchant_account_id)?
        {
            LicenseRepository::update_grant_status(
                conn,
                &existing.id,
                LicenseStatus::Expired,
                &now,
            )?;
        }

        // 9. Persist the new active license grant
        let grant = LicenseGrant {
            id: token.license_id.clone(),
            merchant_account_id: token.merchant_account_id.clone(),
            subscription_id: token.subscription_id.clone(),
            plan_code: token.plan_code.clone(),
            issued_at: token.issued_at.clone(),
            valid_from: token.valid_from.clone(),
            expires_at: token.expires_at.clone(),
            device_limit: token.device_limit,
            device_binding_mode: DeviceBindingMode::from_str(&token.device_binding_mode)
                .unwrap_or(DeviceBindingMode::AccountLevel),
            status: LicenseStatus::Active,
            payload: canonical,
            signature: token.signature.clone(),
            license_version: token.license_version,
            created_at: now.clone(),
            updated_at: now.clone(),
        };

        LicenseRepository::insert_grant(conn, &grant)?;

        self.record_audit(
            conn,
            user_id,
            "LICENSE_IMPORTED",
            "license_grant",
            &grant.id,
            &format!("Plan: {}, Device Limit: {}", grant.plan_code, grant.device_limit),
        );

        Ok(grant.into())
    }

    pub fn activate_device(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        grant_id: Option<&str>,
        device_id: &str,
        user_id: Option<&str>,
    ) -> Result<LicenseActivationDto, LicenseError> {
        let now = now_iso();

        // 1. Resolve target license grant
        let grant = match grant_id {
            Some(gid) => LicenseRepository::find_grant_by_id(conn, gid)?
                .ok_or(LicenseError::LicenseNotFound)?,
            None => LicenseRepository::find_active_grant_by_account(conn, merchant_account_id)?
                .ok_or(LicenseError::LicenseNotFound)?,
        };

        if grant.merchant_account_id != merchant_account_id {
            return Err(LicenseError::MerchantAccountMismatch);
        }

        if grant.status != LicenseStatus::Active {
            return Err(match grant.status {
                LicenseStatus::Expired => LicenseError::LicenseExpired,
                LicenseStatus::Revoked => LicenseError::LicenseRevoked,
                _ => LicenseError::LicenseNotFound,
            });
        }

        // Deterministic monotonic expiration check
        let effective_now = super::clock::verify_and_update_monotonic_clock(conn, &now)?;
        if let Some(exp) = &grant.expires_at {
            if effective_now.as_str() >= exp.as_str() {
                return Err(LicenseError::LicenseExpired);
            }
        }

        // 2. Verify physical device exists and belongs to merchant account
        let dev_status: Option<String> = conn
            .query_row(
                "SELECT status FROM devices WHERE id = ?1 AND merchant_account_id = ?2",
                rusqlite::params![device_id, merchant_account_id],
                |r| r.get(0),
            )
            .ok();

        match dev_status.as_deref() {
            Some("ACTIVE") => {}
            Some("REVOKED") => return Err(LicenseError::DeviceRevoked),
            _ => return Err(LicenseError::DeviceNotAuthorized),
        }

        // 3. Verify device access entitlement (Build 03)
        let dev_ent_state: Option<String> = conn
            .query_row(
                "SELECT state FROM device_access_entitlements WHERE device_id = ?1 AND merchant_account_id = ?2",
                rusqlite::params![device_id, merchant_account_id],
                |r| r.get(0),
            )
            .ok();

        match dev_ent_state.as_deref() {
            Some("ACTIVE") => {}
            _ => return Err(LicenseError::DeviceEntitlementRevoked),
        }

        // 4. Seat Limit check
        if let Some(existing) = LicenseRepository::find_activation(conn, &grant.id, device_id)? {
            if existing.status == LicenseActivationStatus::Active {
                LicenseRepository::update_activation_last_verified(conn, &existing.id, &now)?;
                return Ok(existing.into());
            }
        }

        let current_active = LicenseRepository::count_active_activations(conn, &grant.id)?;
        if grant.device_limit > 0 && current_active >= grant.device_limit {
            self.record_audit(
                conn,
                user_id,
                "SEAT_LIMIT_EXCEEDED",
                "license_grant",
                &grant.id,
                &format!(
                    "Attempted activation of device {} rejected: {} of {} seats occupied",
                    device_id, current_active, grant.device_limit
                ),
            );
            return Err(LicenseError::SeatLimitExceeded {
                limit: grant.device_limit,
                current: current_active,
            });
        }

        // 5. Create or update activation record
        let activation = LicenseActivation {
            id: generate_id("act_lic"),
            license_grant_id: grant.id.clone(),
            merchant_account_id: merchant_account_id.to_string(),
            device_id: device_id.to_string(),
            activated_at: now.clone(),
            last_verified_at: now.clone(),
            status: LicenseActivationStatus::Active,
            created_at: now.clone(),
            updated_at: now,
        };

        LicenseRepository::insert_activation(conn, &activation)?;

        self.record_audit(
            conn,
            user_id,
            "LICENSE_ACTIVATED",
            "license_activation",
            &activation.id,
            &format!("Device: {}, Grant: {}", device_id, grant.id),
        );

        Ok(activation.into())
    }

    pub fn revoke_license(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        grant_id: &str,
        reason: Option<&str>,
        user_id: Option<&str>,
    ) -> Result<LicenseGrantDto, LicenseError> {
        let now = now_iso();

        let grant = LicenseRepository::find_grant_by_id(conn, grant_id)?
            .ok_or(LicenseError::LicenseNotFound)?;

        if grant.merchant_account_id != merchant_account_id {
            return Err(LicenseError::MerchantAccountMismatch);
        }

        LicenseRepository::update_grant_status(conn, grant_id, LicenseStatus::Revoked, &now)?;

        // Revoke all activations under this grant
        let activations = LicenseRepository::list_activations_for_grant(conn, grant_id)?;
        for act in activations {
            let _ = LicenseRepository::update_activation_status(
                conn,
                &act.id,
                LicenseActivationStatus::Revoked,
                &now,
            );
        }

        self.record_audit(
            conn,
            user_id,
            "LICENSE_REVOKED",
            "license_grant",
            grant_id,
            reason.unwrap_or("Administrative revocation"),
        );

        let updated = LicenseRepository::find_grant_by_id(conn, grant_id)?
            .ok_or(LicenseError::LicenseNotFound)?;

        Ok(updated.into())
    }

    pub fn get_overview(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        device_id: Option<&str>,
    ) -> Result<LicenseOverviewDto, LicenseError> {
        let now = now_iso();
        let effective_now = super::clock::verify_and_update_monotonic_clock(conn, &now)
            .unwrap_or_else(|_| now.clone());
        let grant = LicenseRepository::find_active_grant_by_account(conn, merchant_account_id)?;

        let (has_license, license_dto, count, limit, expired, valid, current_device_activated) =
            if let Some(g) = grant {
                let is_exp = if let Some(exp) = &g.expires_at {
                    effective_now.as_str() >= exp.as_str()
                } else {
                    false
                };

                let active_count = LicenseRepository::count_active_activations(conn, &g.id)?;
                let is_val = g.status == LicenseStatus::Active && !is_exp;

                let is_dev_activated = if let Some(did) = device_id {
                    LicenseRepository::find_activation(conn, &g.id, did)?
                        .map(|a| a.status == LicenseActivationStatus::Active)
                        .unwrap_or(false)
                } else {
                    false
                };

                (
                    true,
                    Some(g.clone().into()),
                    active_count,
                    g.device_limit,
                    is_exp,
                    is_val,
                    is_dev_activated,
                )
            } else {
                (false, None, 0, 0, false, false, false)
            };

        Ok(LicenseOverviewDto {
            merchant_account_id: merchant_account_id.to_string(),
            has_license,
            license: license_dto,
            activations_count: count,
            device_limit: limit,
            is_expired: expired,
            is_valid: valid,
            current_device_activated,
        })
    }

    /// Evaluates the complete 8-layer access decision:
    /// 1. Merchant Account ACTIVE
    /// 2. Subscription Valid (now < expires_at, not CANCELLED)
    /// 3. Account Entitlement ACTIVE (state == ACTIVE, now < expires_at)
    /// 4. License Grant valid (ACTIVE, valid signature or legacy, now < expires_at)
    /// 5. Device exists, belongs to Merchant Account, and ACTIVE
    /// 6. Device Entitlement ACTIVE (Build 03)
    /// 7. Device seat limit & activation valid
    /// 8. Business User and V1 User ACTIVE
    pub fn can_access_merchant_os(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        device_id: &str,
        user_id: Option<&str>,
    ) -> LicenseAccessDecision {
        let now = now_iso();

        // 0. Monotonic clock verification & rollback protection
        let effective_now = match super::clock::verify_and_update_monotonic_clock(conn, &now) {
            Ok(t) => t,
            Err(e) => {
                return LicenseAccessDecision {
                    allowed: false,
                    reason: Some(e.to_string()),
                    merchant_account_id: merchant_account_id.to_string(),
                    device_id: Some(device_id.to_string()),
                    license_status: None,
                    seats_used: 0,
                    seat_limit: 0,
                };
            }
        };

        // 1. Merchant Account ACTIVE
        let acct_status: Result<String, _> = conn.query_row(
            "SELECT status FROM merchant_accounts WHERE id = ?1",
            rusqlite::params![merchant_account_id],
            |r| r.get(0),
        );
        match acct_status {
            Ok(ref s) if s == "ACTIVE" => {}
            _ => {
                return LicenseAccessDecision {
                    allowed: false,
                    reason: Some("Merchant Account is suspended or inactive".to_string()),
                    merchant_account_id: merchant_account_id.to_string(),
                    device_id: Some(device_id.to_string()),
                    license_status: None,
                    seats_used: 0,
                    seat_limit: 0,
                };
            }
        }

        // 2. Subscription Valid
        let sub_res: Result<(String, Option<String>), _> = conn.query_row(
            "SELECT status, expires_at FROM subscriptions
             WHERE merchant_account_id = ?1 AND status IN ('ACTIVE', 'TRIAL')
             ORDER BY created_at DESC LIMIT 1",
            rusqlite::params![merchant_account_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        );
        match sub_res {
            Ok((_, Some(ref exp))) if effective_now.as_str() >= exp.as_str() => {
                return LicenseAccessDecision {
                    allowed: false,
                    reason: Some("Subscription has expired".to_string()),
                    merchant_account_id: merchant_account_id.to_string(),
                    device_id: Some(device_id.to_string()),
                    license_status: None,
                    seats_used: 0,
                    seat_limit: 0,
                };
            }
            Ok(_) => {}
            Err(_) => {
                return LicenseAccessDecision {
                    allowed: false,
                    reason: Some("No active subscription found".to_string()),
                    merchant_account_id: merchant_account_id.to_string(),
                    device_id: Some(device_id.to_string()),
                    license_status: None,
                    seats_used: 0,
                    seat_limit: 0,
                };
            }
        }

        // 3. Account Entitlement ACTIVE
        let ent_res: Result<(String, Option<String>), _> = conn.query_row(
            "SELECT state, expires_at FROM merchant_account_entitlements
             WHERE merchant_account_id = ?1 AND state = 'ACTIVE'
             ORDER BY created_at DESC LIMIT 1",
            rusqlite::params![merchant_account_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        );
        match ent_res {
            Ok((_, Some(ref exp))) if effective_now.as_str() >= exp.as_str() => {
                return LicenseAccessDecision {
                    allowed: false,
                    reason: Some("Account entitlement has expired".to_string()),
                    merchant_account_id: merchant_account_id.to_string(),
                    device_id: Some(device_id.to_string()),
                    license_status: None,
                    seats_used: 0,
                    seat_limit: 0,
                };
            }
            Ok(_) => {}
            Err(_) => {
                return LicenseAccessDecision {
                    allowed: false,
                    reason: Some("Merchant account entitlement is inactive".to_string()),
                    merchant_account_id: merchant_account_id.to_string(),
                    device_id: Some(device_id.to_string()),
                    license_status: None,
                    seats_used: 0,
                    seat_limit: 0,
                };
            }
        }

        // 4. License Grant valid
        let grant_opt =
            LicenseRepository::find_active_grant_by_account(conn, merchant_account_id).unwrap_or(None);
        let grant = match grant_opt {
            Some(g) => g,
            None => {
                return LicenseAccessDecision {
                    allowed: false,
                    reason: Some("No valid cryptographic license grant found".to_string()),
                    merchant_account_id: merchant_account_id.to_string(),
                    device_id: Some(device_id.to_string()),
                    license_status: None,
                    seats_used: 0,
                    seat_limit: 0,
                };
            }
        };

        if let Some(ref exp) = grant.expires_at {
            if effective_now.as_str() >= exp.as_str() {
                return LicenseAccessDecision {
                    allowed: false,
                    reason: Some("License grant has expired".to_string()),
                    merchant_account_id: merchant_account_id.to_string(),
                    device_id: Some(device_id.to_string()),
                    license_status: Some(LicenseStatus::Expired),
                    seats_used: 0,
                    seat_limit: grant.device_limit,
                };
            }
        }

        // 5. Device exists, belongs to Merchant Account, and is ACTIVE
        let dev_status: Result<String, _> = conn.query_row(
            "SELECT status FROM devices WHERE id = ?1 AND merchant_account_id = ?2",
            rusqlite::params![device_id, merchant_account_id],
            |r| r.get(0),
        );
        match dev_status {
            Ok(ref s) if s == "ACTIVE" => {}
            Ok(ref s) if s == "REVOKED" => {
                return LicenseAccessDecision {
                    allowed: false,
                    reason: Some("Physical device authorization is revoked".to_string()),
                    merchant_account_id: merchant_account_id.to_string(),
                    device_id: Some(device_id.to_string()),
                    license_status: Some(grant.status),
                    seats_used: 0,
                    seat_limit: grant.device_limit,
                };
            }
            _ => {
                return LicenseAccessDecision {
                    allowed: false,
                    reason: Some("Physical device is not authorized".to_string()),
                    merchant_account_id: merchant_account_id.to_string(),
                    device_id: Some(device_id.to_string()),
                    license_status: Some(grant.status),
                    seats_used: 0,
                    seat_limit: grant.device_limit,
                };
            }
        }

        // 6. Device Entitlement ACTIVE (Build 03)
        let dev_ent_state: Result<String, _> = conn.query_row(
            "SELECT state FROM device_access_entitlements WHERE device_id = ?1 AND merchant_account_id = ?2",
            rusqlite::params![device_id, merchant_account_id],
            |r| r.get(0),
        );
        match dev_ent_state {
            Ok(ref s) if s == "ACTIVE" => {}
            _ => {
                return LicenseAccessDecision {
                    allowed: false,
                    reason: Some("Device access entitlement is inactive or revoked".to_string()),
                    merchant_account_id: merchant_account_id.to_string(),
                    device_id: Some(device_id.to_string()),
                    license_status: Some(grant.status),
                    seats_used: 0,
                    seat_limit: grant.device_limit,
                };
            }
        }

        // 7. Device seat limit & activation
        let act_opt = LicenseRepository::find_activation(conn, &grant.id, device_id).unwrap_or(None);
        let active_seats = LicenseRepository::count_active_activations(conn, &grant.id).unwrap_or(0);

        let device_activated = match act_opt {
            Some(ref a) if a.status == LicenseActivationStatus::Active => true,
            _ => {
                // If not activated yet, check if seats are available to activate automatically
                if grant.device_limit > 0 && active_seats >= grant.device_limit {
                    return LicenseAccessDecision {
                        allowed: false,
                        reason: Some(format!(
                            "Device seat limit exceeded: {} of {} seats occupied",
                            active_seats, grant.device_limit
                        )),
                        merchant_account_id: merchant_account_id.to_string(),
                        device_id: Some(device_id.to_string()),
                        license_status: Some(grant.status),
                        seats_used: active_seats,
                        seat_limit: grant.device_limit,
                    };
                }
                // Automatically activate this authorized device
                let act = LicenseActivation {
                    id: generate_id("act_lic"),
                    license_grant_id: grant.id.clone(),
                    merchant_account_id: merchant_account_id.to_string(),
                    device_id: device_id.to_string(),
                    activated_at: now.clone(),
                    last_verified_at: now.clone(),
                    status: LicenseActivationStatus::Active,
                    created_at: now.clone(),
                    updated_at: now.clone(),
                };
                let _ = LicenseRepository::insert_activation(conn, &act);
                true
            }
        };

        if !device_activated {
            return LicenseAccessDecision {
                allowed: false,
                reason: Some("Device activation could not be confirmed".to_string()),
                merchant_account_id: merchant_account_id.to_string(),
                device_id: Some(device_id.to_string()),
                license_status: Some(grant.status),
                seats_used: active_seats,
                seat_limit: grant.device_limit,
            };
        }

        // 8. Business User and V1 User ACTIVE (if user_id provided)
        if let Some(uid) = user_id {
            let bu_status: Result<String, _> = conn.query_row(
                "SELECT status FROM business_users WHERE user_id = ?1 LIMIT 1",
                rusqlite::params![uid],
                |r| r.get(0),
            );
            if let Ok(ref s) = bu_status {
                if s != "ACTIVE" {
                    return LicenseAccessDecision {
                        allowed: false,
                        reason: Some("Business user account is disabled".to_string()),
                        merchant_account_id: merchant_account_id.to_string(),
                        device_id: Some(device_id.to_string()),
                        license_status: Some(grant.status),
                        seats_used: active_seats,
                        seat_limit: grant.device_limit,
                    };
                }
            }
        }

        LicenseAccessDecision {
            allowed: true,
            reason: None,
            merchant_account_id: merchant_account_id.to_string(),
            device_id: Some(device_id.to_string()),
            license_status: Some(grant.status),
            seats_used: active_seats.max(1),
            seat_limit: grant.device_limit,
        }
    }
}
