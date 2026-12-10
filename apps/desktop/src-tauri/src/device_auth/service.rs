use rusqlite::Connection;

use crate::auth_session::service::AuthSessionService;
use crate::device_auth::error::DeviceAuthError;
use crate::device_auth::models::{
    generate_entitlement_id, generate_pairing_pin, generate_pairing_request_id,
    generate_pairing_token, generate_salt, hash_pairing_pin, hash_pairing_token,
    now_timestamp, timestamp_plus_seconds, verify_pin_hash, verify_token_hash,
    DeviceAccessEntitlement, DeviceEntitlementSource, DeviceEntitlementState,
    DeviceWithEntitlementDto, PairingRequest, PairingRequestCreatedDto, PairingRequestDto,
    PairingRequestStatus,
};
use crate::device_auth::repository::DeviceAuthRepository;
use crate::identity::models::{Device, DeviceStatus, DeviceType};
use crate::identity::service::IdentityService;

pub struct DeviceAuthService {
    repo: DeviceAuthRepository,
    identity_service: IdentityService,
    auth_service: AuthSessionService,
}

impl DeviceAuthService {
    pub fn new() -> Self {
        Self {
            repo: DeviceAuthRepository::new(),
            identity_service: IdentityService::new(),
            auth_service: AuthSessionService::new(),
        }
    }

    pub fn with_services(
        identity_service: IdentityService,
        auth_service: AuthSessionService,
    ) -> Self {
        Self {
            repo: DeviceAuthRepository::new(),
            identity_service,
            auth_service,
        }
    }

    pub fn ensure_schema(&self, conn: &mut Connection) -> Result<(), DeviceAuthError> {
        crate::db::migration::run_device_auth_migrations(conn)?;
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
    ) -> Result<(), DeviceAuthError> {
        let now = now_timestamp();
        let resolved_actor = if let Some(actor) = actor_id {
            if self.repo.user_exists(conn, actor)? {
                Some(actor.to_string())
            } else {
                conn.query_row("SELECT id FROM users LIMIT 1", [], |r| r.get::<_, String>(0)).ok()
            }
        } else {
            conn.query_row("SELECT id FROM users LIMIT 1", [], |r| r.get::<_, String>(0)).ok()
        };

        if let Some(actor) = resolved_actor {
            let rand_suffix = crate::device_auth::models::generate_salt();
            let audit_id = format!("aud_dev_{}_{}", entity_id, rand_suffix);
            let _ = conn.execute(
                "INSERT INTO audit_logs (id, user_id, action, entity_type, entity_id, details, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                rusqlite::params![audit_id, actor, action, entity_type, entity_id, details, now],
            );
        }

        Ok(())
    }

    // ============================================================================================
    // 1. PAIRING LIFECYCLE
    // ============================================================================================

    /// Initiates a device pairing challenge for a Merchant Account.
    /// Generates short-lived, cryptographically secure one-time credentials.
    pub fn create_pairing_request(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        target_device_name: &str,
        target_device_type: DeviceType,
        target_device_fingerprint: Option<String>,
        actor_id: Option<&str>,
    ) -> Result<PairingRequestCreatedDto, DeviceAuthError> {
        // 1. Enforce account status boundary: Merchant Account must exist and be ACTIVE
        let is_active = self.repo.merchant_account_exists_and_active(conn, merchant_account_id)?;
        if !is_active {
            return Err(DeviceAuthError::MerchantAccountInactive(merchant_account_id.to_string()));
        }

        // 2. Generate cryptographically unpredictable credentials and salt
        let pairing_pin = generate_pairing_pin();
        let pairing_token = generate_pairing_token();
        let salt = generate_salt();
        let req_id = generate_pairing_request_id();

        let pin_hash = hash_pairing_pin(&salt, &req_id, &pairing_pin);
        let token_hash = hash_pairing_token(&salt, &req_id, &pairing_token);

        let now = now_timestamp();
        let expires_at = timestamp_plus_seconds(600); // 10 minutes validity

        let req = PairingRequest {
            id: req_id.clone(),
            merchant_account_id: merchant_account_id.to_string(),
            pairing_pin_hash: pin_hash,
            pairing_token_hash: token_hash,
            salt,
            target_device_name: target_device_name.to_string(),
            target_device_type,
            target_device_fingerprint,
            status: PairingRequestStatus::Pending,
            attempts: 0,
            max_attempts: 5,
            expires_at: expires_at.clone(),
            approved_by_user_id: None,
            approved_at: None,
            consumed_device_id: None,
            consumed_at: None,
            created_at: now.clone(),
            updated_at: now.clone(),
        };

        // 3. Persist pairing request (hash only — zero raw credentials stored)
        self.repo.create_pairing_request(conn, &req)?;

        // 4. Record sanitized audit event
        let audit_details = format!(
            "{{\"merchant_account_id\":\"{}\",\"target_device_name\":\"{}\",\"target_device_type\":\"{}\",\"expires_at\":\"{}\"}}",
            merchant_account_id, target_device_name, target_device_type.as_str(), expires_at
        );
        self.record_audit(
            conn,
            actor_id,
            "PAIRING_REQUEST_CREATED",
            "pairing_requests",
            &req_id,
            &audit_details,
        )?;

        // 5. Construct QR payload JSON
        let qr_payload = serde_json::json!({
            "pairingRequestId": req_id,
            "merchantAccountId": merchant_account_id,
            "pairingPin": pairing_pin,
            "pairingToken": pairing_token,
            "targetDeviceName": target_device_name,
            "targetDeviceType": target_device_type.as_str(),
        }).to_string();

        Ok(PairingRequestCreatedDto {
            pairing_request_id: req_id,
            merchant_account_id: merchant_account_id.to_string(),
            pairing_pin,
            pairing_token,
            qr_payload,
            expires_at,
            target_device_name: target_device_name.to_string(),
            target_device_type,
        })
    }

    /// Fetches a safe, sanitized view of a pairing request and performs auto-expiry maintenance.
    pub fn get_pairing_request(
        &self,
        conn: &Connection,
        pairing_request_id: &str,
    ) -> Result<PairingRequestDto, DeviceAuthError> {
        let req = self
            .repo
            .get_pairing_request_by_id(conn, pairing_request_id)?
            .ok_or_else(|| DeviceAuthError::PairingRequestNotFound(pairing_request_id.to_string()))?;

        let now = now_timestamp();
        let mut current_status = req.status;

        // Auto-expire if past validity period
        if now > req.expires_at && req.status == PairingRequestStatus::Pending {
            self.repo.update_pairing_request_status(
                conn,
                &req.id,
                PairingRequestStatus::Expired,
                &now,
            )?;
            current_status = PairingRequestStatus::Expired;
            let _ = self.record_audit(
                conn,
                None,
                "PAIRING_REQUEST_EXPIRED",
                "pairing_requests",
                &req.id,
                "{\"reason\":\"EXPIRED_UPON_INSPECTION\"}",
            );
        }

        Ok(PairingRequestDto {
            id: req.id,
            merchant_account_id: req.merchant_account_id,
            target_device_name: req.target_device_name,
            target_device_type: req.target_device_type,
            target_device_fingerprint: req.target_device_fingerprint,
            status: current_status,
            attempts: req.attempts,
            max_attempts: req.max_attempts,
            expires_at: req.expires_at,
            approved_by_user_id: req.approved_by_user_id,
            approved_at: req.approved_at,
            consumed_device_id: req.consumed_device_id,
            consumed_at: req.consumed_at,
            created_at: req.created_at,
            updated_at: req.updated_at,
        })
    }

    /// Owner/Admin explicitly verifies and approves a pending pairing request.
    pub fn approve_pairing_request(
        &self,
        conn: &Connection,
        admin_session_token: &str,
        pairing_request_id: &str,
        candidate_pin: Option<&str>,
    ) -> Result<PairingRequestDto, DeviceAuthError> {
        // 1. Authoritative verification of admin session
        let admin_ctx = self
            .auth_service
            .validate_session(conn, admin_session_token)
            .map_err(|e| DeviceAuthError::PairingUnauthorized(format!("Admin session validation failed: {}", e)))?;

        // 2. Enforce Administrative Authority (OWNER or ADMIN only, employees rejected)
        let is_owner = admin_ctx.role.as_deref() == Some("OWNER");
        let is_admin = admin_ctx
            .v1_identity
            .as_ref()
            .map(|u| u.role() == crate::auth::identity::Role::Admin)
            .unwrap_or(false)
            || admin_ctx.permissions.iter().any(|p| p == "PERMISSIONS" || p == "STAFF");

        if !is_owner && !is_admin {
            return Err(DeviceAuthError::PairingUnauthorized(
                "Unauthorized: Only an account Owner or Administrator can approve device pairing".to_string(),
            ));
        }

        // 3. Retrieve pairing request
        let req = self
            .repo
            .get_pairing_request_by_id(conn, pairing_request_id)?
            .ok_or_else(|| DeviceAuthError::PairingRequestNotFound(pairing_request_id.to_string()))?;

        // 4. Enforce Account Binding: Pairing request must belong to the Admin's Merchant Account
        if req.merchant_account_id != admin_ctx.merchant_account_id {
            return Err(DeviceAuthError::DeviceAccountMismatch);
        }

        let now = now_timestamp();

        // 5. Lifecycle state checks
        if req.status == PairingRequestStatus::Revoked {
            return Err(DeviceAuthError::PairingRequestRevoked);
        }
        if req.status == PairingRequestStatus::Consumed {
            return Err(DeviceAuthError::PairingRequestAlreadyConsumed);
        }
        if now > req.expires_at || req.status == PairingRequestStatus::Expired {
            self.repo.update_pairing_request_status(
                conn,
                &req.id,
                PairingRequestStatus::Expired,
                &now,
            )?;
            return Err(DeviceAuthError::PairingRequestExpired);
        }
        if req.status != PairingRequestStatus::Pending {
            return Err(DeviceAuthError::ValidationError(format!(
                "Cannot approve pairing request in status '{}'",
                req.status
            )));
        }

        // 6. Check attempt limits
        if req.attempts >= req.max_attempts {
            self.repo.update_pairing_request_status(
                conn,
                &req.id,
                PairingRequestStatus::Expired,
                &now,
            )?;
            return Err(DeviceAuthError::PairingAttemptsExceeded);
        }

        // 7. Verify candidate PIN if provided
        if let Some(pin) = candidate_pin {
            let is_valid = verify_pin_hash(&req.salt, &req.id, pin, &req.pairing_pin_hash);
            if !is_valid {
                let new_attempts = req.attempts + 1;
                let is_exhausted = new_attempts >= req.max_attempts;
                let new_status = if is_exhausted {
                    Some(PairingRequestStatus::Expired)
                } else {
                    None
                };

                self.repo.update_pairing_request_attempts(
                    conn,
                    &req.id,
                    new_attempts,
                    new_status,
                    &now,
                )?;

                if is_exhausted {
                    return Err(DeviceAuthError::PairingAttemptsExceeded);
                } else {
                    return Err(DeviceAuthError::InvalidPairingPin {
                        remaining_attempts: req.max_attempts - new_attempts,
                    });
                }
            }
        }

        // 8. Explicit Approval: Transition status from PENDING to APPROVED
        let approver_user_id = admin_ctx.user_id.unwrap_or_else(|| "admin".to_string());
        self.repo.approve_pairing_request(conn, &req.id, &approver_user_id, &now)?;

        // 9. Record sanitized audit event
        let audit_details = format!(
            "{{\"approved_by\":\"{}\",\"merchant_account_id\":\"{}\"}}",
            approver_user_id, req.merchant_account_id
        );
        self.record_audit(
            conn,
            Some(&approver_user_id),
            "PAIRING_REQUEST_APPROVED",
            "pairing_requests",
            &req.id,
            &audit_details,
        )?;

        self.get_pairing_request(conn, &req.id)
    }

    /// Target device completes pairing by presenting the secret token.
    /// Atomically transitions request from APPROVED to CONSUMED, registers device ACTIVE,
    /// and grants initial local access entitlement.
    pub fn consume_pairing_request(
        &self,
        conn: &Connection,
        pairing_request_id: &str,
        pairing_token: &str,
        custom_device_id: Option<&str>,
    ) -> Result<(Device, DeviceAccessEntitlement), DeviceAuthError> {
        let req = self
            .repo
            .get_pairing_request_by_id(conn, pairing_request_id)?
            .ok_or_else(|| DeviceAuthError::PairingRequestNotFound(pairing_request_id.to_string()))?;

        let now = now_timestamp();

        // 1. Expiration check
        if now > req.expires_at || req.status == PairingRequestStatus::Expired {
            self.repo.update_pairing_request_status(
                conn,
                &req.id,
                PairingRequestStatus::Expired,
                &now,
            )?;
            return Err(DeviceAuthError::PairingRequestExpired);
        }

        // 2. Lifecycle state checks
        if req.status == PairingRequestStatus::Revoked {
            return Err(DeviceAuthError::PairingRequestRevoked);
        }
        if req.status == PairingRequestStatus::Consumed {
            return Err(DeviceAuthError::PairingRequestAlreadyConsumed);
        }
        if req.status != PairingRequestStatus::Approved {
            return Err(DeviceAuthError::PairingUnauthorized(
                "Pairing request has not been approved by an administrator".to_string(),
            ));
        }

        // 3. Verify pairing token secret using constant-time check
        let is_valid = verify_token_hash(&req.salt, &req.id, pairing_token, &req.pairing_token_hash);
        if !is_valid {
            return Err(DeviceAuthError::InvalidPairingToken);
        }

        // 4. Resolve Device ID
        let device_id = match custom_device_id {
            Some(id) if !id.trim().is_empty() => id.trim().to_string(),
            _ => crate::identity::models::generate_device_id(),
        };

        // 5. Register Device under Merchant Account (status = ACTIVE)
        // Must be inserted before updating consumed_device_id to satisfy FOREIGN KEY constraint
        let device = self.identity_service.register_device(
            conn,
            req.approved_by_user_id.as_deref(),
            &req.merchant_account_id,
            req.target_device_type,
            &req.target_device_name,
            Some(&device_id),
        )?;

        // 6. ATOMIC CONSUMPTION: Ensures exactly ONE successful consumption under concurrent attempts
        let consumed = self.repo.consume_pairing_request_atomically(
            conn,
            &req.id,
            &device.id,
            &now,
        )?;

        if !consumed {
            // Concurrency race lost: roll back device registration
            let _ = conn.execute("DELETE FROM devices WHERE id = ?1", rusqlite::params![device.id]);
            return Err(DeviceAuthError::PairingRequestAlreadyConsumed);
        }

        // 7. Grant Local Device Access Entitlement (state = ACTIVE, source = DEVICE_AUTHORIZATION)
        let ent_id = generate_entitlement_id();
        let entitlement = DeviceAccessEntitlement {
            id: ent_id,
            merchant_account_id: req.merchant_account_id.clone(),
            device_id: device.id.clone(),
            state: DeviceEntitlementState::Active,
            source: DeviceEntitlementSource::DeviceAuthorization,
            issued_at: now.clone(),
            expires_at: None,
            revoked_at: None,
            created_at: now.clone(),
            updated_at: now.clone(),
        };
        self.repo.create_entitlement(conn, &entitlement)?;

        // 8. Record audit events
        let audit_actor = req.approved_by_user_id.as_deref();
        self.record_audit(
            conn,
            audit_actor,
            "PAIRING_REQUEST_CONSUMED",
            "pairing_requests",
            &req.id,
            &format!("{{\"device_id\":\"{}\"}}", device.id),
        )?;
        self.record_audit(
            conn,
            audit_actor,
            "DEVICE_REGISTERED",
            "devices",
            &device.id,
            &format!("{{\"merchant_account_id\":\"{}\"}}", req.merchant_account_id),
        )?;
        self.record_audit(
            conn,
            audit_actor,
            "DEVICE_ACCESS_GRANTED",
            "device_access_entitlements",
            &entitlement.id,
            &format!("{{\"device_id\":\"{}\",\"source\":\"DEVICE_AUTHORIZATION\"}}", device.id),
        )?;

        Ok((device, entitlement))
    }

    /// Explicitly revokes a pairing request before consumption.
    pub fn revoke_pairing_request(
        &self,
        conn: &Connection,
        admin_session_token: &str,
        pairing_request_id: &str,
    ) -> Result<(), DeviceAuthError> {
        let admin_ctx = self
            .auth_service
            .validate_session(conn, admin_session_token)
            .map_err(|e| DeviceAuthError::PairingUnauthorized(format!("Admin session validation failed: {}", e)))?;

        let is_owner = admin_ctx.role.as_deref() == Some("OWNER");
        let is_admin = admin_ctx
            .v1_identity
            .as_ref()
            .map(|u| u.role() == crate::auth::identity::Role::Admin)
            .unwrap_or(false);

        if !is_owner && !is_admin {
            return Err(DeviceAuthError::PairingUnauthorized(
                "Unauthorized: Only an account Owner or Administrator can revoke pairing requests".to_string(),
            ));
        }

        let req = self
            .repo
            .get_pairing_request_by_id(conn, pairing_request_id)?
            .ok_or_else(|| DeviceAuthError::PairingRequestNotFound(pairing_request_id.to_string()))?;

        if req.merchant_account_id != admin_ctx.merchant_account_id {
            return Err(DeviceAuthError::DeviceAccountMismatch);
        }

        let now = now_timestamp();
        self.repo.update_pairing_request_status(
            conn,
            &req.id,
            PairingRequestStatus::Revoked,
            &now,
        )?;

        self.record_audit(
            conn,
            admin_ctx.user_id.as_deref(),
            "PAIRING_REQUEST_REVOKED",
            "pairing_requests",
            &req.id,
            "{\"reason\":\"ADMINISTRATIVE_REVOCATION\"}",
        )?;

        Ok(())
    }

    // ============================================================================================
    // 2. DEVICE AUTHORIZATION & REVOCATION
    // ============================================================================================

    /// Revokes an existing device, terminates all active sessions for that device,
    /// revokes local access entitlements, and logs audit events. Non-destructive.
    pub fn revoke_device(
        &self,
        conn: &Connection,
        admin_session_token: &str,
        device_id: &str,
    ) -> Result<(), DeviceAuthError> {
        // 1. Authoritative admin verification
        let admin_ctx = self
            .auth_service
            .validate_session(conn, admin_session_token)
            .map_err(|e| DeviceAuthError::PairingUnauthorized(format!("Admin session validation failed: {}", e)))?;

        let is_owner = admin_ctx.role.as_deref() == Some("OWNER");
        let is_admin = admin_ctx
            .v1_identity
            .as_ref()
            .map(|u| u.role() == crate::auth::identity::Role::Admin)
            .unwrap_or(false);

        if !is_owner && !is_admin {
            return Err(DeviceAuthError::PairingUnauthorized(
                "Unauthorized: Only an account Owner or Administrator can revoke devices".to_string(),
            ));
        }

        // 2. Fetch device
        let device = self
            .identity_service
            .get_device(conn, device_id)?;

        // 3. Enforce Account ownership
        if device.merchant_account_id != admin_ctx.merchant_account_id {
            return Err(DeviceAuthError::DeviceAccountMismatch);
        }

        let now = now_timestamp();

        // 4. Update Device status to REVOKED
        self.repo.revoke_device(conn, device_id)?;

        // 5. Invalidate all active auth sessions belonging to this device
        let _revoked_sessions = self.repo.revoke_sessions_for_device(conn, device_id)?;

        // 6. Revoke all active local access entitlements for this device
        let _revoked_entitlements = self.repo.revoke_entitlements_for_device(conn, device_id, &now)?;

        // 7. Record audit events
        self.record_audit(
            conn,
            admin_ctx.user_id.as_deref(),
            "DEVICE_REVOKED",
            "devices",
            device_id,
            &format!("{{\"revoked_by\":\"{}\"}}", admin_ctx.user_id.as_deref().unwrap_or("admin")),
        )?;

        self.record_audit(
            conn,
            admin_ctx.user_id.as_deref(),
            "DEVICE_ACCESS_REVOKED",
            "device_access_entitlements",
            device_id,
            "{\"reason\":\"DEVICE_REVOKED\"}",
        )?;

        Ok(())
    }

    /// Owner-authorized device replacement workflow.
    /// Safely replaces an old/damaged/retired terminal with a newly registered physical installation:
    /// 1. Authoritative verification of account Owner or Administrator.
    /// 2. Verifies old device belongs to the authenticated merchant account.
    /// 3. Safely revokes old device (status='REVOKED', revokes active sessions & entitlements).
    /// 4. Releases/inactivates any active license activations for old device to free seat limits.
    /// 5. Registers replacement device under the merchant account (status='ACTIVE').
    /// 6. Grants active local device access entitlement for replacement device.
    /// 7. Records audit trail: DEVICE_REPLACED.
    /// 8. Guarantees zero loss/modification of products, sales, customers, or backups.
    pub fn replace_device(
        &self,
        conn: &Connection,
        admin_session_token: &str,
        old_device_id: &str,
        new_device_name: &str,
        new_device_type: DeviceType,
        custom_new_device_id: Option<&str>,
    ) -> Result<(Device, DeviceAccessEntitlement), DeviceAuthError> {
        // 1. Authoritative admin/owner verification
        let admin_ctx = self
            .auth_service
            .validate_session(conn, admin_session_token)
            .map_err(|e| DeviceAuthError::PairingUnauthorized(format!("Admin session validation failed: {}", e)))?;

        let is_owner = admin_ctx.role.as_deref() == Some("OWNER");
        let is_admin = admin_ctx
            .v1_identity
            .as_ref()
            .map(|u| u.role() == crate::auth::identity::Role::Admin)
            .unwrap_or(false);

        if !is_owner && !is_admin {
            return Err(DeviceAuthError::PairingUnauthorized(
                "Unauthorized: Only an account Owner or Administrator can replace devices".to_string(),
            ));
        }

        // 2. Fetch and verify old device
        let old_device = self
            .identity_service
            .get_device(conn, old_device_id)?;

        if old_device.merchant_account_id != admin_ctx.merchant_account_id {
            return Err(DeviceAuthError::DeviceAccountMismatch);
        }

        // 3. Resolve and validate replacement device identity
        let new_dev_id = match custom_new_device_id {
            Some(id) if !id.trim().is_empty() => id.trim().to_string(),
            _ => crate::identity::models::generate_device_id(),
        };

        if new_dev_id == old_device_id {
            return Err(DeviceAuthError::PairingUnauthorized(
                "Replacement device ID must be distinct from the retired device ID".to_string(),
            ));
        }

        // Prohibit reviving an already revoked device ID
        if let Ok(existing_new) = self.identity_service.get_device(conn, &new_dev_id) {
            if existing_new.status == DeviceStatus::Revoked {
                return Err(DeviceAuthError::PairingUnauthorized(
                    format!("Device ID '{}' was previously revoked and cannot be reused as a replacement", new_dev_id)
                ));
            }
        }

        let now = now_timestamp();

        // 4. Revoke the old device and its sessions/entitlements
        self.repo.revoke_device(conn, old_device_id)?;
        let _ = self.repo.revoke_sessions_for_device(conn, old_device_id)?;
        let _ = self.repo.revoke_entitlements_for_device(conn, old_device_id, &now)?;

        // Free license activation seat occupied by old device (if table exists)
        let _ = conn.execute(
            "UPDATE license_activations SET status = 'REVOKED', updated_at = ?1
             WHERE device_id = ?2 AND merchant_account_id = ?3 AND status = 'ACTIVE'",
            rusqlite::params![now, old_device_id, admin_ctx.merchant_account_id],
        );

        // 5. Register the replacement device under the merchant account
        let new_device = self.identity_service.register_device(
            conn,
            admin_ctx.user_id.as_deref(),
            &admin_ctx.merchant_account_id,
            new_device_type,
            new_device_name,
            Some(&new_dev_id),
        )?;

        // 6. Grant local device access entitlement for the replacement device
        let ent_id = generate_entitlement_id();
        let entitlement = DeviceAccessEntitlement {
            id: ent_id,
            merchant_account_id: admin_ctx.merchant_account_id.clone(),
            device_id: new_device.id.clone(),
            state: DeviceEntitlementState::Active,
            source: DeviceEntitlementSource::DeviceAuthorization,
            issued_at: now.clone(),
            expires_at: None,
            revoked_at: None,
            created_at: now.clone(),
            updated_at: now.clone(),
        };
        self.repo.create_entitlement(conn, &entitlement)?;

        // 7. Audit records
        self.record_audit(
            conn,
            admin_ctx.user_id.as_deref(),
            "DEVICE_REPLACED",
            "devices",
            &new_device.id,
            &format!(
                "{{\"old_device_id\":\"{}\",\"new_device_id\":\"{}\",\"authorized_by\":\"{}\"}}",
                old_device_id, new_device.id, admin_ctx.user_id.as_deref().unwrap_or("admin")
            ),
        )?;

        Ok((new_device, entitlement))
    }

    // ============================================================================================
    // 3. LOCAL ACCESS ENTITLEMENT BOUNDARY
    // ============================================================================================

    /// Answers: "Does this device currently have permission to access Merchant OS for this Merchant Account?"
    /// Strictly verifies Device Status = ACTIVE and Entitlement State = ACTIVE.
    pub fn check_device_entitlement(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        device_id: &str,
    ) -> Result<DeviceAccessEntitlement, DeviceAuthError> {
        // 1. Device authorization check: Device must exist and be ACTIVE
        let device = self
            .identity_service
            .get_device(conn, device_id)?;

        if device.merchant_account_id != merchant_account_id {
            return Err(DeviceAuthError::DeviceAccountMismatch);
        }

        // CRITICAL: Entitlement CANNOT bypass device authorization
        if device.status == DeviceStatus::Revoked {
            return Err(DeviceAuthError::DeviceRevoked(device_id.to_string()));
        }

        // 2. Fetch entitlement
        let ent = self
            .repo
            .get_entitlement_by_account_and_device(conn, merchant_account_id, device_id)?
            .ok_or_else(|| DeviceAuthError::EntitlementNotFound(device_id.to_string()))?;

        let now = now_timestamp();

        // 3. Entitlement status checks
        if ent.state == DeviceEntitlementState::Revoked {
            return Err(DeviceAuthError::EntitlementRevoked(device_id.to_string()));
        }

        if let Some(ref exp) = ent.expires_at {
            if now > *exp || ent.state == DeviceEntitlementState::Expired {
                self.repo.update_entitlement_state(
                    conn,
                    &ent.id,
                    DeviceEntitlementState::Expired,
                    None,
                    &now,
                )?;
                return Err(DeviceAuthError::EntitlementExpired(device_id.to_string()));
            }
        }

        if ent.state != DeviceEntitlementState::Active {
            return Err(DeviceAuthError::EntitlementRevoked(device_id.to_string()));
        }

        Ok(ent)
    }

    /// Lists all devices under a Merchant Account with their entitlement states for administrative management.
    pub fn list_merchant_devices(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
    ) -> Result<Vec<DeviceWithEntitlementDto>, DeviceAuthError> {
        self.repo.list_devices_with_entitlements_for_account(conn, merchant_account_id)
    }
}
