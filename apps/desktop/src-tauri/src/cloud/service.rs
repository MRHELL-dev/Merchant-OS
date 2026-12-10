use crate::cloud::crypto;
use crate::cloud::error::CloudError;
use crate::cloud::models::*;
use crate::cloud::repository::CloudRepository;
use rusqlite::Connection;

#[derive(Default, Clone)]
pub struct CloudService {
    repo: CloudRepository,
}

impl CloudService {
    pub fn new() -> Self {
        Self {
            repo: CloudRepository::new(),
        }
    }

    pub fn with_repo(repo: CloudRepository) -> Self {
        Self { repo }
    }

    // ============================================================================================
    // 1. PROVISIONING & IDENTITY MANAGEMENT
    // ============================================================================================

    pub fn create_merchant_account(
        &self,
        conn: &Connection,
        id: &str,
        name: Option<&str>,
        status: CloudMerchantAccountStatus,
    ) -> Result<CloudMerchantAccount, CloudError> {
        let now = crypto::now_iso();
        let account = CloudMerchantAccount {
            id: id.to_string(),
            name: name.map(|s| s.to_string()),
            status,
            created_at: now.clone(),
            updated_at: now,
        };
        self.repo.create_merchant_account(conn, &account)?;
        Ok(account)
    }

    pub fn create_business(
        &self,
        conn: &Connection,
        id: &str,
        merchant_account_id: &str,
        name: &str,
        status: CloudBusinessStatus,
    ) -> Result<CloudBusiness, CloudError> {
        // Enforce account existence
        let acct = self
            .repo
            .get_merchant_account_by_id(conn, merchant_account_id)?
            .ok_or_else(|| {
                CloudError::NotFound(format!(
                    "Merchant account {} not found",
                    merchant_account_id
                ))
            })?;
        if acct.status != CloudMerchantAccountStatus::Active {
            return Err(CloudError::AccountInactive(format!(
                "Merchant account {} is not active",
                merchant_account_id
            )));
        }

        let now = crypto::now_iso();
        let business = CloudBusiness {
            id: id.to_string(),
            merchant_account_id: merchant_account_id.to_string(),
            name: name.to_string(),
            status,
            created_at: now.clone(),
            updated_at: now,
        };
        self.repo.create_business(conn, &business)?;
        Ok(business)
    }

    pub fn create_business_user(
        &self,
        conn: &Connection,
        id: &str,
        merchant_account_id: &str,
        business_id: &str,
        user_id: &str,
        role: CloudUserRole,
        status: CloudBusinessUserStatus,
    ) -> Result<CloudBusinessUser, CloudError> {
        // Enforce business existence and isolation
        let biz = self
            .repo
            .get_business_by_id(conn, business_id)?
            .ok_or_else(|| CloudError::NotFound(format!("Business {} not found", business_id)))?;
        if biz.merchant_account_id != merchant_account_id {
            return Err(CloudError::Forbidden(
                "Business does not belong to specified merchant account".to_string(),
            ));
        }

        let now = crypto::now_iso();
        let user = CloudBusinessUser {
            id: id.to_string(),
            merchant_account_id: merchant_account_id.to_string(),
            business_id: business_id.to_string(),
            user_id: user_id.to_string(),
            role,
            status,
            created_at: now.clone(),
            updated_at: now,
            password_hash: None,
            failed_auth_attempts: 0,
            locked_until: None,
        };
        self.repo.create_business_user(conn, &user)?;
        Ok(user)
    }

    pub fn create_business_user_with_password(
        &self,
        conn: &Connection,
        id: &str,
        merchant_account_id: &str,
        business_id: &str,
        user_id: &str,
        role: CloudUserRole,
        status: CloudBusinessUserStatus,
        password: &str,
    ) -> Result<CloudBusinessUser, CloudError> {
        let trimmed_pwd = password.trim();
        if trimmed_pwd.len() < 6 {
            return Err(CloudError::BadRequest(
                "Password must be at least 6 characters long".to_string(),
            ));
        }
        let pwd_hash = crate::auth::password::hash_password(trimmed_pwd).map_err(|e| {
            CloudError::BadRequest(format!("Password hashing error: {}", e))
        })?;

        let biz = self
            .repo
            .get_business_by_id(conn, business_id)?
            .ok_or_else(|| CloudError::NotFound(format!("Business {} not found", business_id)))?;
        if biz.merchant_account_id != merchant_account_id {
            return Err(CloudError::Forbidden(
                "Business does not belong to specified merchant account".to_string(),
            ));
        }

        let now = crypto::now_iso();
        let user = CloudBusinessUser {
            id: id.to_string(),
            merchant_account_id: merchant_account_id.to_string(),
            business_id: business_id.to_string(),
            user_id: user_id.to_string(),
            role,
            status,
            created_at: now.clone(),
            updated_at: now,
            password_hash: Some(pwd_hash),
            failed_auth_attempts: 0,
            locked_until: None,
        };
        self.repo.create_business_user(conn, &user)?;
        Ok(user)
    }

    pub fn create_device_with_key_and_role(
        &self,
        conn: &Connection,
        id: &str,
        merchant_account_id: &str,
        device_type: CloudDeviceType,
        device_name: &str,
        status: CloudDeviceStatus,
        public_key: Option<&str>,
        device_role: Option<CloudUserRole>,
    ) -> Result<CloudDevice, CloudError> {
        let acct = self
            .repo
            .get_merchant_account_by_id(conn, merchant_account_id)?
            .ok_or_else(|| {
                CloudError::NotFound(format!(
                    "Merchant account {} not found",
                    merchant_account_id
                ))
            })?;
        if acct.status != CloudMerchantAccountStatus::Active {
            return Err(CloudError::AccountInactive(format!(
                "Merchant account {} is not active",
                merchant_account_id
            )));
        }

        let now = crypto::now_iso();
        let device = CloudDevice {
            id: id.to_string(),
            merchant_account_id: merchant_account_id.to_string(),
            device_type,
            device_name: device_name.to_string(),
            status,
            last_authenticated_at: None,
            last_seen_at: None,
            created_at: now.clone(),
            updated_at: now,
            public_key: public_key.map(|pk| pk.to_string()),
            device_role,
        };
        self.repo.create_device(conn, &device)?;
        Ok(device)
    }

    pub fn create_device_with_key(
        &self,
        conn: &Connection,
        id: &str,
        merchant_account_id: &str,
        device_type: CloudDeviceType,
        device_name: &str,
        status: CloudDeviceStatus,
        public_key: Option<&str>,
    ) -> Result<CloudDevice, CloudError> {
        self.create_device_with_key_and_role(
            conn,
            id,
            merchant_account_id,
            device_type,
            device_name,
            status,
            public_key,
            None,
        )
    }

    pub fn create_device(
        &self,
        conn: &Connection,
        id: &str,
        merchant_account_id: &str,
        device_type: CloudDeviceType,
        device_name: &str,
        status: CloudDeviceStatus,
    ) -> Result<CloudDevice, CloudError> {
        self.create_device_with_key(
            conn,
            id,
            merchant_account_id,
            device_type,
            device_name,
            status,
            None,
        )
    }

    pub fn set_subscription(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        plan_code: &str,
        status: CloudSubscriptionStatus,
        duration_days: Option<u64>,
    ) -> Result<CloudSubscription, CloudError> {
        let now = crypto::now_iso();
        let expires_at = duration_days.map(|d| crypto::expires_at_iso(d * 86400));
        let sub = CloudSubscription {
            id: format!("csub_{}", merchant_account_id),
            merchant_account_id: merchant_account_id.to_string(),
            plan_code: plan_code.to_string(),
            status,
            started_at: now.clone(),
            expires_at,
            created_at: now.clone(),
            updated_at: now,
        };
        self.repo.create_or_update_subscription(conn, &sub)?;
        Ok(sub)
    }

    // ============================================================================================
    // 2. AUTHENTICATION & SESSION MANAGEMENT
    // ============================================================================================

    /// ID-only authentication has been permanently eliminated in Stage 2.3B.4.
    /// Rejects all legacy ID-only session requests with safe unauthorized error and records audit log.
    pub fn authenticate_session(
        &self,
        conn: &Connection,
        input: CreateCloudSessionInput,
        client_ip: Option<&str>,
    ) -> Result<CloudSessionAuthResponse, CloudError> {
        let merchant_id = input.merchant_account_id.trim();
        let user_id = input.user_id.trim();
        let device_id = input.device_id.trim();

        self.record_audit(
            conn,
            merchant_id,
            Some(user_id),
            Some(device_id),
            "AUTH_LEGACY_REJECTED",
            "SESSION",
            None,
            Some("ID-only authentication has been eliminated"),
            client_ip,
        );

        Err(CloudError::Unauthorized(
            "ID-only authentication has been eliminated. Authenticate using Ed25519 challenge-response via /api/v1/auth/challenge and /api/v1/auth/verify-challenge.".to_string(),
        ))
    }

    /// Revokes an active session token.
    pub fn logout(
        &self,
        conn: &Connection,
        token: &str,
        client_ip: Option<&str>,
    ) -> Result<CloudLogoutResponse, CloudError> {
        let token_hash = crypto::hash_cloud_token(token);
        let session = match self.repo.get_session_by_token_hash(conn, &token_hash)? {
            Some(s) => s,
            None => {
                return Err(CloudError::Unauthorized(
                    "Invalid session token".to_string(),
                ))
            }
        };

        let now = crypto::now_iso();
        self.repo.revoke_session(conn, &session.id, &now, &now)?;

        self.record_audit(
            conn,
            &session.merchant_account_id,
            None,
            Some(&session.device_id),
            "LOGOUT",
            "SESSION",
            Some(&session.id),
            Some("Cloud session successfully logged out"),
            client_ip,
        );

        Ok(CloudLogoutResponse {
            success: true,
            revoked_at: now,
        })
    }

    /// Server-side validation of short-lived bearer token.
    /// Resolves merchant account, business, user, and device, strictly enforcing
    /// active states and account boundaries.
    pub fn validate_session(
        &self,
        conn: &Connection,
        token: &str,
    ) -> Result<CloudSessionContext, CloudError> {
        if token.trim().is_empty() {
            return Err(CloudError::Unauthorized(
                "Missing authorization token".to_string(),
            ));
        }

        let token_hash = crypto::hash_cloud_token(token);
        let session = match self.repo.get_session_by_token_hash(conn, &token_hash)? {
            Some(s) => s,
            None => {
                return Err(CloudError::Unauthorized(
                    "Invalid or non-existent session token".to_string(),
                ))
            }
        };

        if session.status == CloudSessionStatus::Revoked {
            return Err(CloudError::TokenRevoked(
                "Session token has been revoked".to_string(),
            ));
        }

        if session.status == CloudSessionStatus::Expired || crypto::is_expired(&session.expires_at)
        {
            let now = crypto::now_iso();
            let _ = self.repo.update_session_status(
                conn,
                &session.id,
                CloudSessionStatus::Expired,
                &now,
            );
            return Err(CloudError::TokenExpired(
                "Session token has expired".to_string(),
            ));
        }

        // Resolve Merchant Account
        let merchant_account = match self
            .repo
            .get_merchant_account_by_id(conn, &session.merchant_account_id)?
        {
            Some(a) => a,
            None => {
                return Err(CloudError::Unauthorized(
                    "Associated merchant account not found".to_string(),
                ))
            }
        };
        if merchant_account.status != CloudMerchantAccountStatus::Active {
            return Err(CloudError::AccountInactive(
                "Associated merchant account is not active".to_string(),
            ));
        }

        // Resolve Business
        let business = match self.repo.get_business_by_id(conn, &session.business_id)? {
            Some(b) => b,
            None => {
                return Err(CloudError::Unauthorized(
                    "Associated business not found".to_string(),
                ))
            }
        };
        if business.merchant_account_id != session.merchant_account_id {
            return Err(CloudError::Forbidden(
                "Account isolation violation: Business mismatch".to_string(),
            ));
        }
        if business.status != CloudBusinessStatus::Active {
            return Err(CloudError::BusinessInactive(
                "Associated business is inactive".to_string(),
            ));
        }

        // Resolve Business User
        let business_user = match self
            .repo
            .get_business_user_by_id(conn, &session.business_user_id)?
        {
            Some(u) => u,
            None => {
                return Err(CloudError::Unauthorized(
                    "Associated business user not found".to_string(),
                ))
            }
        };
        if business_user.merchant_account_id != session.merchant_account_id {
            return Err(CloudError::Forbidden(
                "Account isolation violation: User mismatch".to_string(),
            ));
        }
        if business_user.status != CloudBusinessUserStatus::Active {
            return Err(CloudError::UserInactive(
                "Associated business user is disabled".to_string(),
            ));
        }

        // Resolve Device
        let device = match self.repo.get_device_by_id(conn, &session.device_id)? {
            Some(d) => d,
            None => {
                return Err(CloudError::Unauthorized(
                    "Associated device not found".to_string(),
                ))
            }
        };
        if device.merchant_account_id != session.merchant_account_id {
            return Err(CloudError::Forbidden(
                "Account isolation violation: Device mismatch".to_string(),
            ));
        }
        if device.status != CloudDeviceStatus::Active {
            return Err(CloudError::DeviceRevoked(
                "Associated device is revoked".to_string(),
            ));
        }

        // Update presence
        let now = crypto::now_iso();
        let _ = self
            .repo
            .update_device_last_seen(conn, &device.id, None, &now, &now);

        Ok(CloudSessionContext {
            session,
            merchant_account,
            business,
            business_user,
            device,
        })
    }

    // ============================================================================================
    // 3. ACCOUNT BOUNDARY & ISOLATION OPERATIONS
    // ============================================================================================

    pub fn get_me(
        &self,
        _conn: &Connection,
        ctx: &CloudSessionContext,
    ) -> Result<CloudMeResponse, CloudError> {
        Ok(CloudMeResponse {
            merchant_account: ctx.merchant_account.clone(),
            business: ctx.business.clone(),
            business_user: ctx.business_user.clone(),
            device: ctx.device.clone(),
            role: ctx.session.role,
        })
    }

    pub fn get_account_overview(
        &self,
        conn: &Connection,
        ctx: &CloudSessionContext,
    ) -> Result<CloudAccountOverviewDto, CloudError> {
        let businesses = self
            .repo
            .get_businesses_by_merchant(conn, &ctx.merchant_account.id)?;
        let devices = self
            .repo
            .get_devices_by_merchant(conn, &ctx.merchant_account.id)?;
        let users = self
            .repo
            .get_business_users_by_merchant(conn, &ctx.merchant_account.id)?;

        Ok(CloudAccountOverviewDto {
            merchant_account: ctx.merchant_account.clone(),
            businesses_count: businesses.len(),
            devices_count: devices.len(),
            users_count: users.len(),
        })
    }

    pub fn get_businesses(
        &self,
        conn: &Connection,
        ctx: &CloudSessionContext,
    ) -> Result<Vec<CloudBusiness>, CloudError> {
        self.repo
            .get_businesses_by_merchant(conn, &ctx.merchant_account.id)
    }

    /// OWNER role only. Employees are strictly forbidden from viewing user rosters across the account.
    pub fn get_business_users(
        &self,
        conn: &Connection,
        ctx: &CloudSessionContext,
    ) -> Result<Vec<CloudBusinessUser>, CloudError> {
        if !ctx.session.role.is_owner() {
            self.record_audit(
                conn,
                &ctx.merchant_account.id,
                Some(&ctx.business_user.user_id),
                Some(&ctx.device.id),
                "AUTHORIZATION_DENIED",
                "BUSINESS_USER",
                None,
                Some("Employee attempted to list account users"),
                None,
            );
            return Err(CloudError::Forbidden(
                "Only OWNER role is authorized to view account users".to_string(),
            ));
        }

        self.repo
            .get_business_users_by_merchant(conn, &ctx.merchant_account.id)
    }

    pub fn get_devices(
        &self,
        conn: &Connection,
        ctx: &CloudSessionContext,
    ) -> Result<Vec<CloudDevice>, CloudError> {
        self.repo
            .get_devices_by_merchant(conn, &ctx.merchant_account.id)
    }

    pub fn get_subscription(
        &self,
        conn: &Connection,
        ctx: &CloudSessionContext,
    ) -> Result<Option<CloudSubscription>, CloudError> {
        self.repo
            .get_subscription_by_merchant(conn, &ctx.merchant_account.id)
    }

    // ============================================================================================
    // 4. AUDIT LOGGING HELPER
    // ============================================================================================

    #[allow(clippy::too_many_arguments)]
    pub fn record_audit(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        actor_user_id: Option<&str>,
        device_id: Option<&str>,
        action: &str,
        entity_type: &str,
        entity_id: Option<&str>,
        details: Option<&str>,
        ip_address: Option<&str>,
    ) {
        let log = CloudAuditLog {
            id: crypto::generate_entity_id("caud"),
            merchant_account_id: merchant_account_id.to_string(),
            actor_user_id: actor_user_id.map(|s| s.to_string()),
            device_id: device_id.map(|s| s.to_string()),
            action: action.to_string(),
            entity_type: entity_type.to_string(),
            entity_id: entity_id.map(|s| s.to_string()),
            details: details.map(|s| s.to_string()),
            ip_address: ip_address.map(|s| s.to_string()),
            created_at: crypto::now_iso(),
        };
        let _ = self.repo.insert_audit_log(conn, &log);
    }

    // ============================================================================================
    // 5. INITIAL OWNER BOOTSTRAP CLAIM
    // ============================================================================================

    /// Claims an initial device bootstrap authorization, binding the target merchant account,
    /// primary business, owner identity, and enrolling the caller's Ed25519 public key.
    /// Atomically consumes the challenge and records the audit log in a single transaction.
    pub fn claim_bootstrap_device_enrollment(
        &self,
        conn: &Connection,
        input: ClaimBootstrapInput,
        client_ip: Option<&str>,
    ) -> Result<ClaimBootstrapResponse, CloudError> {
        let token = input.token.trim();
        if token.is_empty() {
            return Err(CloudError::BadRequest(
                "Bootstrap token cannot be empty".to_string(),
            ));
        }

        // Validate token format: must start with tok_boot_ and contain exactly 64 lowercase hex chars
        if !token.starts_with("tok_boot_") || token.len() != 73 {
            return Err(CloudError::Unauthorized(
                "Invalid, expired, or consumed bootstrap token".to_string(),
            ));
        }
        let token_hex = &token["tok_boot_".len()..];
        if !token_hex
            .chars()
            .all(|c| c.is_ascii_digit() || (c >= 'a' && c <= 'f'))
        {
            return Err(CloudError::Unauthorized(
                "Invalid, expired, or consumed bootstrap token".to_string(),
            ));
        }

        let merchant_account_id = match &input.merchant_account_id {
            Some(id) if !id.trim().is_empty() => id.trim(),
            _ => {
                return Err(CloudError::BadRequest(
                    "merchant_account_id is required for bootstrap authorization claim".to_string(),
                ));
            }
        };

        crypto::validate_identifier("merchant_account_id", merchant_account_id, 64)
            .map_err(|e| CloudError::BadRequest(e.to_string()))?;

        let device_name = input.device_name.trim();
        if device_name.is_empty() {
            return Err(CloudError::BadRequest(
                "Device name cannot be empty".to_string(),
            ));
        }
        if device_name.len() > 128 {
            return Err(CloudError::BadRequest(
                "Device name cannot exceed 128 characters".to_string(),
            ));
        }

        let public_key = input.public_key.trim();
        crypto::parse_verifying_key_hex(public_key)
            .map_err(|e| CloudError::BadRequest(format!("Invalid public key: {}", e)))?;

        let now = crypto::now_iso();
        self.repo.claim_bootstrap_device_enrollment_atomic(
            conn,
            token,
            merchant_account_id,
            device_name,
            input.device_type,
            public_key,
            &now,
            client_ip,
        )
    }

    // ============================================================================================
    // 6. SECONDARY DEVICE PAIRING FLOW (STAGE 2.3B)
    // ============================================================================================

    /// Generates a pending pairing challenge with a random 6-digit PIN and pairing token.
    pub fn request_device_pairing(
        &self,
        conn: &Connection,
        input: CloudPairingRequestInput,
        _client_ip: Option<&str>,
    ) -> Result<CloudPairingRequestResponse, CloudError> {
        let merchant_account_id = input.merchant_account_id.trim();
        crypto::validate_identifier("merchant_account_id", merchant_account_id, 64)
            .map_err(|e| CloudError::BadRequest(e.to_string()))?;

        let acct = self
            .repo
            .get_merchant_account_by_id(conn, merchant_account_id)?
            .ok_or_else(|| {
                CloudError::NotFound(format!(
                    "Merchant account '{}' not found",
                    merchant_account_id
                ))
            })?;
        if acct.status != CloudMerchantAccountStatus::Active {
            return Err(CloudError::AccountInactive(format!(
                "Merchant account '{}' is not active",
                merchant_account_id
            )));
        }

        let device_name = input.device_name.trim();
        if device_name.is_empty() {
            return Err(CloudError::BadRequest(
                "Device name cannot be empty".to_string(),
            ));
        }
        if device_name.len() > 128 {
            return Err(CloudError::BadRequest(
                "Device name cannot exceed 128 characters".to_string(),
            ));
        }

        let device_type = input.device_type.unwrap_or(CloudDeviceType::Desktop);
        let challenge_id = crypto::generate_entity_id("cpair");
        let pin = crypto::generate_pairing_pin();
        let token = crypto::generate_pairing_token();
        let salt = crypto::generate_salt();

        let pin_hash = crypto::hash_pairing_pin(&salt, &challenge_id, &pin);
        let token_hash = crypto::hash_pairing_token(&salt, &challenge_id, &token);
        let now = crypto::now_iso();
        let expires_at = crypto::expires_at_iso(900); // 15 minutes

        let challenge = CloudPairingChallenge {
            id: challenge_id.clone(),
            merchant_account_id: merchant_account_id.to_string(),
            pairing_pin_hash: pin_hash,
            pairing_token_hash: token_hash,
            salt,
            target_device_name: device_name.to_string(),
            target_device_type: device_type,
            status: CloudPairingChallengeStatus::Pending,
            attempts: 0,
            max_attempts: 5,
            expires_at: expires_at.clone(),
            approved_by_user_id: None,
            approved_at: None,
            consumed_device_id: None,
            consumed_at: None,
            created_at: now.clone(),
            updated_at: now,
        };

        self.repo.create_pairing_challenge(conn, &challenge)?;

        Ok(CloudPairingRequestResponse {
            pairing_challenge_id: challenge_id,
            pairing_pin: pin,
            pairing_token: token,
            expires_at,
        })
    }

    /// Approves a pending pairing challenge by verifying the PIN against the caller's merchant account.
    pub fn approve_device_pairing(
        &self,
        conn: &Connection,
        ctx: &CloudSessionContext,
        input: CloudPairingApproveInput,
        client_ip: Option<&str>,
    ) -> Result<CloudPairingApproveResponse, CloudError> {
        let challenge_id = input.pairing_challenge_id.trim();
        let pin = input.pairing_pin.trim();

        if challenge_id.is_empty() {
            return Err(CloudError::BadRequest(
                "Pairing challenge ID cannot be empty".to_string(),
            ));
        }
        if pin.is_empty() {
            return Err(CloudError::BadRequest(
                "Pairing PIN cannot be empty".to_string(),
            ));
        }

        // 1. Role enforcement (FIX 1): Only OWNER role is authorized to approve device pairing
        if !ctx.session.role.is_owner() {
            self.record_audit(
                conn,
                &ctx.merchant_account.id,
                Some(&ctx.business_user.user_id),
                Some(&ctx.device.id),
                "AUTHORIZATION_DENIED",
                "PAIRING_CHALLENGE",
                Some(challenge_id),
                Some("Non-owner attempted to approve device pairing"),
                client_ip,
            );
            return Err(CloudError::Forbidden(
                "Only OWNER role is authorized to approve device pairing".to_string(),
            ));
        }

        let challenge = self
            .repo
            .get_pairing_challenge_by_id(conn, challenge_id)?
            .ok_or_else(|| {
                CloudError::NotFound(format!("Pairing challenge '{}' not found", challenge_id))
            })?;

        // 2. Cross-account isolation check
        if challenge.merchant_account_id != ctx.merchant_account.id {
            return Err(CloudError::Forbidden(
                "Cannot approve pairing challenge from different merchant account".to_string(),
            ));
        }

        // Must be in PENDING status
        if challenge.status != CloudPairingChallengeStatus::Pending {
            return Err(CloudError::BadRequest(format!(
                "Pairing challenge cannot be approved in '{}' status",
                challenge.status.as_str()
            )));
        }

        // Check expiry
        if crypto::is_expired(&challenge.expires_at) {
            let now = crypto::now_iso();
            let _ = self.repo.update_pairing_challenge_status(
                conn,
                challenge_id,
                CloudPairingChallengeStatus::Expired,
                None,
                &now,
            );
            return Err(CloudError::BadRequest(
                "Pairing challenge has expired".to_string(),
            ));
        }

        let now = crypto::now_iso();
        let expected_pin_hash = crypto::hash_pairing_pin(&challenge.salt, challenge_id, pin);

        if challenge.pairing_pin_hash != expected_pin_hash {
            let new_attempts = challenge.attempts + 1;
            if new_attempts >= challenge.max_attempts {
                let _ = self.repo.update_pairing_challenge_attempts(
                    conn,
                    challenge_id,
                    new_attempts,
                    Some(CloudPairingChallengeStatus::Expired),
                    &now,
                );
                return Err(CloudError::Unauthorized(
                    "Invalid pairing PIN. Maximum attempts exceeded, challenge locked out"
                        .to_string(),
                ));
            } else {
                let _ = self.repo.update_pairing_challenge_attempts(
                    conn,
                    challenge_id,
                    new_attempts,
                    None,
                    &now,
                );
                return Err(CloudError::Unauthorized(format!(
                    "Invalid pairing PIN. {} attempts remaining",
                    challenge.max_attempts - new_attempts
                )));
            }
        }

        // PIN matches! Approve the challenge
        self.repo.update_pairing_challenge_status(
            conn,
            challenge_id,
            CloudPairingChallengeStatus::Approved,
            Some(&ctx.business_user.user_id),
            &now,
        )?;

        self.record_audit(
            conn,
            &ctx.merchant_account.id,
            Some(&ctx.business_user.user_id),
            Some(&ctx.device.id),
            "DEVICE_PAIRING_APPROVED",
            "PAIRING_CHALLENGE",
            Some(challenge_id),
            Some(&format!(
                "Approved pairing for '{}'",
                challenge.target_device_name
            )),
            client_ip,
        );

        Ok(CloudPairingApproveResponse {
            success: true,
            pairing_challenge_id: challenge_id.to_string(),
            status: CloudPairingChallengeStatus::Approved,
            approved_at: now,
        })
    }

    /// Claims an approved pairing challenge by presenting the pairing token and device public key.
    /// Transactionally validates challenge, checks public key uniqueness, registers device,
    /// consumes challenge, and writes audit record in a single database transaction (FIX 2 & FIX 3).
    pub fn claim_device_pairing(
        &self,
        conn: &Connection,
        input: CloudPairingClaimInput,
        client_ip: Option<&str>,
    ) -> Result<CloudPairingClaimResponse, CloudError> {
        let challenge_id = input.pairing_challenge_id.trim();
        let token = input.pairing_token.trim();
        let public_key = input.public_key.trim();

        if challenge_id.is_empty() || token.is_empty() || public_key.is_empty() {
            return Err(CloudError::BadRequest(
                "Pairing challenge ID, token, and public key are required".to_string(),
            ));
        }

        let now = crypto::now_iso();
        self.repo.claim_device_pairing_atomic(
            conn,
            challenge_id,
            token,
            public_key,
            &now,
            client_ip,
        )
    }

    /// Revokes an enrolled device for the merchant account (FIX 4).
    /// Requires OWNER role. Atomically revokes device, revokes active sessions,
    /// expires pending auth challenges, and writes audit log.
    pub fn revoke_device(
        &self,
        conn: &Connection,
        ctx: &CloudSessionContext,
        input: CloudRevokeDeviceInput,
        client_ip: Option<&str>,
    ) -> Result<CloudRevokeDeviceResponse, CloudError> {
        let device_id = input.device_id.trim();
        if device_id.is_empty() {
            return Err(CloudError::BadRequest(
                "Device ID cannot be empty".to_string(),
            ));
        }

        // 1. Role enforcement: Only OWNER is authorized to revoke devices
        if !ctx.session.role.is_owner() {
            self.record_audit(
                conn,
                &ctx.merchant_account.id,
                Some(&ctx.business_user.user_id),
                Some(&ctx.device.id),
                "AUTHORIZATION_DENIED",
                "DEVICE",
                Some(device_id),
                Some("Non-owner attempted to revoke device"),
                client_ip,
            );
            return Err(CloudError::Forbidden(
                "Only OWNER role is authorized to revoke devices".to_string(),
            ));
        }

        // 2. Fetch device and verify merchant account isolation
        let device = self
            .repo
            .get_device_by_id(conn, device_id)?
            .ok_or_else(|| CloudError::NotFound(format!("Device '{}' not found", device_id)))?;

        if device.merchant_account_id != ctx.merchant_account.id {
            return Err(CloudError::Forbidden(
                "Cannot revoke device belonging to different merchant account".to_string(),
            ));
        }

        let now = crypto::now_iso();
        self.repo.revoke_device_transactional(
            conn,
            &ctx.merchant_account.id,
            device_id,
            &ctx.business_user.user_id,
            input.reason.as_deref(),
            &now,
        )?;

        Ok(CloudRevokeDeviceResponse {
            success: true,
            device_id: device_id.to_string(),
            revoked_at: now,
        })
    }

    // ============================================================================================
    // 7. CRYPTOGRAPHIC CHALLENGE-RESPONSE AUTHENTICATION (STAGE 2.3C)
    // ============================================================================================

    /// Generates a fresh random challenge nonce for an active device enrolled with an Ed25519 public key,
    /// bound strictly to the requested business user.
    pub fn request_auth_challenge(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        device_id: &str,
        user_id: &str,
    ) -> Result<CloudAuthChallengeResponse, CloudError> {
        let m = merchant_account_id.trim();
        let d = device_id.trim();
        let u = user_id.trim();

        if u.is_empty() {
            return Err(CloudError::BadRequest("user_id is required".to_string()));
        }

        crypto::validate_identifier("merchant_account_id", m, 64)
            .map_err(|e| CloudError::BadRequest(e.to_string()))?;
        crypto::validate_identifier("device_id", d, 64)
            .map_err(|e| CloudError::BadRequest(e.to_string()))?;
        crypto::validate_identifier("user_id", u, 64)
            .map_err(|e| CloudError::BadRequest(e.to_string()))?;

        // 1. Resolve and validate merchant account
        let merchant = self
            .repo
            .get_merchant_account_by_id(conn, m)?
            .ok_or_else(|| CloudError::NotFound(format!("Merchant account '{}' not found", m)))?;

        if merchant.status != CloudMerchantAccountStatus::Active {
            return Err(CloudError::AccountInactive(format!(
                "Merchant account '{}' is not active",
                m
            )));
        }

        // 2. Resolve and validate business user and their active business
        let users = self.repo.get_business_users_by_merchant(conn, m)?;
        let user = users
            .into_iter()
            .find(|usr| usr.id == u || usr.user_id == u)
            .ok_or_else(|| {
                CloudError::NotFound(format!("Business user '{}' not found in merchant account", u))
            })?;

        if user.status != CloudBusinessUserStatus::Active {
            return Err(CloudError::UserInactive(
                "Business user is disabled or inactive".to_string(),
            ));
        }

        let businesses = self.repo.get_businesses_by_merchant(conn, m)?;
        let business = businesses
            .into_iter()
            .find(|b| b.id == user.business_id)
            .ok_or_else(|| {
                CloudError::NotFound(format!("Business '{}' not found", user.business_id))
            })?;

        if business.status != CloudBusinessStatus::Active {
            return Err(CloudError::BusinessInactive(
                "User's business is not active".to_string(),
            ));
        }

        // 3. Resolve and validate device
        let device = self
            .repo
            .get_device_by_id(conn, d)?
            .ok_or_else(|| CloudError::NotFound(format!("Device '{}' not found", d)))?;

        if device.merchant_account_id != m {
            return Err(CloudError::Forbidden(
                "Device does not belong to specified merchant account".to_string(),
            ));
        }

        if device.status != CloudDeviceStatus::Active {
            return Err(CloudError::DeviceRevoked(
                "Device is revoked or inactive".to_string(),
            ));
        }

        if device
            .public_key
            .as_ref()
            .map(|pk| pk.trim().is_empty())
            .unwrap_or(true)
        {
            return Err(CloudError::BadRequest(
                "Device has no enrolled public key. Complete enrollment or pairing first.".to_string(),
            ));
        }

        // Fail-closed device authorization: A device may obtain an Owner challenge ONLY if its persisted device_role is explicitly Owner.
        // device_role = EMPLOYEE must never obtain an OWNER session.
        // device_role = NULL must never obtain an OWNER session.
        if user.role == CloudUserRole::Owner && device.device_role != Some(CloudUserRole::Owner) {
            return Err(CloudError::Forbidden(
                "Only devices explicitly authorized as Owner can obtain an owner session".to_string(),
            ));
        }

        let nonce = crypto::generate_auth_challenge_nonce();
        let expires_at = crypto::expires_at_iso(300); // 5 minutes
        let now = crypto::now_iso();
        let challenge_id = crypto::generate_entity_id("cach");

        let challenge = CloudAuthChallenge {
            id: challenge_id,
            challenge: nonce.clone(),
            merchant_account_id: m.to_string(),
            device_id: d.to_string(),
            user_id: user.id, // Bind strictly to canonical business user id
            status: CloudAuthChallengeStatus::Pending,
            expires_at: expires_at.clone(),
            consumed_at: None,
            created_at: now,
        };

        self.repo.create_auth_challenge(conn, &challenge)?;

        Ok(CloudAuthChallengeResponse {
            challenge: nonce,
            expires_at,
        })
    }

    /// Authenticates a device by verifying its Ed25519 signature over the canonical challenge payload.
    /// On success, issues a full cloud session and bearer token atomically.
    pub fn authenticate_with_challenge(
        &self,
        conn: &Connection,
        input: CloudVerifyChallengeInput,
        client_ip: Option<&str>,
    ) -> Result<CloudSessionAuthResponse, CloudError> {
        let m = input.merchant_account_id.trim();
        let d = input.device_id.trim();
        let u = input.user_id.trim();
        let challenge_nonce = input.challenge.trim();
        let timestamp = input.timestamp.trim();
        let signature = input.signature.trim();

        if m.is_empty() || d.is_empty() || u.is_empty() || challenge_nonce.is_empty() || signature.is_empty() || timestamp.is_empty() {
            return Err(CloudError::BadRequest(
                "Missing required authentication parameters".to_string(),
            ));
        }

        // 1. Lookup challenge
        let challenge = self
            .repo
            .get_auth_challenge(conn, challenge_nonce)?
            .ok_or_else(|| {
                CloudError::Unauthorized("Invalid or expired authentication challenge".to_string())
            })?;

        if challenge.merchant_account_id != m || challenge.device_id != d {
            return Err(CloudError::Unauthorized(
                "Challenge binding mismatch".to_string(),
            ));
        }

        // Verify challenge user binding: challenge must be bound to the specified user
        if challenge.user_id != u {
            let users = self.repo.get_business_users_by_merchant(conn, m)?;
            let matched = users.into_iter().any(|usr| {
                (usr.id == u || usr.user_id == u) && (usr.id == challenge.user_id || usr.user_id == challenge.user_id)
            });
            if !matched {
                return Err(CloudError::Unauthorized(
                    "Challenge user binding mismatch".to_string(),
                ));
            }
        }

        if challenge.status != CloudAuthChallengeStatus::Pending {
            return Err(CloudError::Unauthorized(
                "Authentication challenge has already been consumed".to_string(),
            ));
        }

        if crypto::is_expired(&challenge.expires_at) {
            return Err(CloudError::Unauthorized(
                "Authentication challenge has expired".to_string(),
            ));
        }

        // 2. Fetch device and verify public key enrolled in database (never trust client)
        let mut device = self
            .repo
            .get_device_by_id(conn, d)?
            .ok_or_else(|| CloudError::NotFound(format!("Device '{}' not found", d)))?;

        if device.merchant_account_id != m {
            return Err(CloudError::Forbidden("Device does not belong to specified merchant account".to_string()));
        }

        if device.status != CloudDeviceStatus::Active {
            return Err(CloudError::DeviceRevoked("Device is revoked or inactive".to_string()));
        }

        let public_key = match &device.public_key {
            Some(pk) if !pk.trim().is_empty() => pk.trim(),
            _ => {
                return Err(CloudError::Forbidden(
                    "Device has no registered public key".to_string(),
                ))
            }
        };

        // 3. Verify signature over canonical payload including user identity
        let canonical_payload =
            crypto::build_canonical_device_auth_payload(m, d, u, challenge_nonce, timestamp).map_err(
                |e| CloudError::BadRequest(format!("Malformed challenge payload: {}", e)),
            )?;

        crypto::verify_device_auth_signature(public_key, &canonical_payload, signature).map_err(
            |_| {
                CloudError::Unauthorized(
                    "Cryptographic challenge signature verification failed".to_string(),
                )
            },
        )?;

        // 4. Atomically validate authorization, consume the challenge, create session, update presence, and audit log
        let now = crypto::now_iso();
        let (raw_token, session, business_user) = self.repo.authenticate_with_challenge_atomic(
            conn,
            m,
            d,
            challenge_nonce,
            u,
            input.password.as_deref(),
            client_ip,
            &now,
        )?;

        device.last_authenticated_at = Some(now.clone());
        device.last_seen_at = Some(now.clone());
        device.updated_at = now;

        Ok(CloudSessionAuthResponse {
            token: raw_token,
            session,
            user: business_user,
            device,
        })
    }

    /// Performs cryptographic Ed25519 challenge-response without password.
    /// Strictly fails closed with Unauthorized error because all cloud sessions require human user authentication.
    pub fn authenticate_device_cryptographically(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        device_id: &str,
        signing_key: &ed25519_dalek::SigningKey,
        user_id: &str,
    ) -> Result<CloudSessionAuthResponse, CloudError> {
        let u = user_id.trim();
        if u.is_empty() {
            return Err(CloudError::BadRequest("user_id is required".to_string()));
        }
        let challenge_resp = self.request_auth_challenge(conn, merchant_account_id, device_id, u)?;
        let now = crypto::now_iso();
        let canonical_payload = crypto::build_canonical_device_auth_payload(
            merchant_account_id,
            device_id,
            u,
            &challenge_resp.challenge,
            &now,
        )
        .map_err(|e| CloudError::BadRequest(e.to_string()))?;

        use ed25519_dalek::Signer;
        let sig = signing_key.sign(canonical_payload.as_bytes());
        let sig_hex = hex::encode(sig.to_bytes());

        self.authenticate_with_challenge(
            conn,
            CloudVerifyChallengeInput {
                merchant_account_id: merchant_account_id.to_string(),
                device_id: device_id.to_string(),
                challenge: challenge_resp.challenge,
                timestamp: now,
                signature: sig_hex,
                user_id: u.to_string(),
                password: None,
            },
            None,
        )
    }

    /// Performs the complete cryptographic Ed25519 challenge-response plus human-user password verification.
    pub fn authenticate_operator_cryptographically(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        device_id: &str,
        signing_key: &ed25519_dalek::SigningKey,
        user_id: &str,
        password: &str,
    ) -> Result<CloudSessionAuthResponse, CloudError> {
        let u = user_id.trim();
        if u.is_empty() {
            return Err(CloudError::BadRequest("user_id is required".to_string()));
        }
        let challenge_resp = self.request_auth_challenge(conn, merchant_account_id, device_id, u)?;
        let now = crypto::now_iso();
        let canonical_payload = crypto::build_canonical_device_auth_payload(
            merchant_account_id,
            device_id,
            u,
            &challenge_resp.challenge,
            &now,
        )
        .map_err(|e| CloudError::BadRequest(e.to_string()))?;

        use ed25519_dalek::Signer;
        let sig = signing_key.sign(canonical_payload.as_bytes());
        let sig_hex = hex::encode(sig.to_bytes());

        self.authenticate_with_challenge(
            conn,
            CloudVerifyChallengeInput {
                merchant_account_id: merchant_account_id.to_string(),
                device_id: device_id.to_string(),
                challenge: challenge_resp.challenge,
                timestamp: now,
                signature: sig_hex,
                user_id: u.to_string(),
                password: Some(password.to_string()),
            },
            None,
        )
    }

    /// Enrolls a business user's cloud credential for the first time.
    /// Restricted to authenticated OWNER sessions within the same merchant account.
    /// Cannot be used to overwrite existing credentials or self-enroll for owner accounts.
    pub fn enroll_user_credential(
        &self,
        conn: &Connection,
        ctx: &CloudSessionContext,
        target_user_id: &str,
        password: &str,
    ) -> Result<EnrollUserCredentialResponse, CloudError> {
        if ctx.session.role != CloudUserRole::Owner {
            return Err(CloudError::Forbidden(
                "Only merchant owner can enroll credentials for business users".to_string(),
            ));
        }

        let trimmed_pwd = password.trim();
        if trimmed_pwd.len() < 8 {
            return Err(CloudError::BadRequest(
                "Password must be at least 8 characters".to_string(),
            ));
        }

        let user = self
            .repo
            .get_business_user_by_merchant_and_user_id(conn, &ctx.merchant_account.id, target_user_id)?
            .or_else(|| self.repo.get_business_user_by_id(conn, target_user_id).ok().flatten())
            .ok_or_else(|| {
                CloudError::NotFound(format!(
                    "Target user '{}' not found in merchant account",
                    target_user_id
                ))
            })?;

        if user.merchant_account_id != ctx.merchant_account.id {
            return Err(CloudError::Forbidden(
                "Cannot enroll credential for user outside merchant account".to_string(),
            ));
        }

        // Requirement 2: Prevent owner self-enrollment bypass
        if target_user_id == ctx.business_user.id
            || target_user_id == ctx.business_user.user_id
            || user.id == ctx.business_user.id
            || user.user_id == ctx.business_user.user_id
            || user.role == CloudUserRole::Owner
        {
            return Err(CloudError::Forbidden(
                "Merchant owners cannot enroll credentials for their own account; use /api/v1/account/password with current password verification.".to_string(),
            ));
        }

        // Preliminary fast check before computationally expensive hashing
        if let Some(existing) = &user.password_hash {
            if !existing.trim().is_empty() {
                return Err(CloudError::Conflict(
                    "User already has an enrolled cloud credential. First-time enrollment cannot overwrite existing credentials.".to_string(),
                ));
            }
        }

        let hash = crate::auth::password::hash_password(trimmed_pwd)
            .map_err(|e| CloudError::Internal(format!("Password hashing failed: {}", e)))?;
        let now = crypto::now_iso();

        // Requirement 3: Atomic database transaction wrapping credential update and audit log.
        conn.execute("BEGIN IMMEDIATE", [])
            .map_err(|e| CloudError::DatabaseError(format!("Failed to begin transaction: {}", e)))?;

        let tx_result = (|| -> Result<(), CloudError> {
            // Re-read current authoritative state from DB inside transaction write lock
            let current_user = self
                .repo
                .get_business_user_by_id(conn, &user.id)?
                .ok_or_else(|| {
                    CloudError::NotFound(format!(
                        "Target user '{}' no longer exists",
                        user.user_id
                    ))
                })?;

            if let Some(existing) = &current_user.password_hash {
                if !existing.trim().is_empty() {
                    return Err(CloudError::Conflict(
                        "User already has an enrolled cloud credential. First-time enrollment cannot overwrite existing credentials.".to_string(),
                    ));
                }
            }

            // Conditional update enforcing NULL/empty at the database engine level
            let affected = self
                .repo
                .enroll_user_password_hash_if_empty(conn, &user.id, &hash, &now)?;

            if affected != 1 {
                return Err(CloudError::Conflict(
                    "User already has an enrolled cloud credential. First-time enrollment cannot overwrite existing credentials.".to_string(),
                ));
            }

            let audit_log = CloudAuditLog {
                id: crypto::generate_entity_id("caud"),
                merchant_account_id: ctx.merchant_account.id.clone(),
                actor_user_id: Some(ctx.business_user.user_id.clone()),
                device_id: Some(ctx.device.id.clone()),
                action: "CREDENTIAL_ENROLLED".to_string(),
                entity_type: "BUSINESS_USER".to_string(),
                entity_id: Some(user.id.clone()),
                details: Some("Enrolled new cloud credential for business user".to_string()),
                ip_address: None,
                created_at: now.clone(),
            };

            self.repo.insert_audit_log(conn, &audit_log)?;

            Ok(())
        })();

        match tx_result {
            Ok(()) => {
                if let Err(e) = conn.execute("COMMIT", []) {
                    let _ = conn.execute("ROLLBACK", []);
                    return Err(CloudError::DatabaseError(format!("Failed to commit transaction: {}", e)));
                }
            }
            Err(err) => {
                let _ = conn.execute("ROLLBACK", []);
                return Err(err);
            }
        }

        Ok(EnrollUserCredentialResponse {
            success: true,
            user_id: user.user_id,
            enrolled_at: now,
        })
    }

    /// Allows an authenticated user to change their own password.
    pub fn change_user_password(
        &self,
        conn: &Connection,
        ctx: &CloudSessionContext,
        current_password: &str,
        new_password: &str,
    ) -> Result<ChangeUserPasswordResponse, CloudError> {
        let user = self
            .repo
            .get_business_user_by_id(conn, &ctx.business_user.id)?
            .ok_or_else(|| CloudError::NotFound("User not found".to_string()))?;

        if user.merchant_account_id != ctx.merchant_account.id {
            return Err(CloudError::Forbidden("Merchant mismatch".to_string()));
        }

        let existing_hash = user.password_hash.as_deref().ok_or_else(|| {
            CloudError::BadRequest("No current password set; please enroll a credential first".to_string())
        })?;

        let is_valid = crate::auth::password::verify_password(current_password.trim(), existing_hash)
            .map_err(|e| CloudError::Internal(format!("Password verification failed: {}", e)))?;
        if !is_valid {
            return Err(CloudError::Unauthorized("Current password is incorrect".to_string()));
        }

        let trimmed_new = new_password.trim();
        if trimmed_new.len() < 8 {
            return Err(CloudError::BadRequest(
                "New password must be at least 8 characters".to_string(),
            ));
        }

        let new_hash = crate::auth::password::hash_password(trimmed_new)
            .map_err(|e| CloudError::Internal(format!("Password hashing failed: {}", e)))?;
        let now = crypto::now_iso();
        self.repo.update_user_password_hash(conn, &user.id, &new_hash, &now)?;

        self.record_audit(
            conn,
            &ctx.merchant_account.id,
            Some(&ctx.business_user.user_id),
            Some(&ctx.device.id),
            "PASSWORD_CHANGED",
            "BUSINESS_USER",
            Some(&user.id),
            Some("User changed cloud password"),
            None,
        );

        Ok(ChangeUserPasswordResponse {
            success: true,
            user_id: user.user_id,
            updated_at: now,
        })
    }

    /// Internal test fixture helper for creating active test sessions without HTTP bypass.
    pub fn create_test_session(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        business_id: &str,
        business_user_id: &str,
        device_id: &str,
        role: CloudUserRole,
    ) -> Result<CloudSessionAuthResponse, CloudError> {
        self.repo.create_test_session(
            conn,
            merchant_account_id,
            business_id,
            business_user_id,
            device_id,
            role,
        )
    }
}
