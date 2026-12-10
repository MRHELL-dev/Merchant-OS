use crate::auth::password::{hash_password, verify_password};
use crate::cloud::crypto;
use crate::cloud::models::*;
use crate::cloud::repository::CloudRepository;
use crate::control_center::error::ControlCenterError;
use crate::control_center::models::*;
use crate::control_center::repository::ControlCenterRepository;
use argon2::password_hash::rand_core::RngCore;
use rusqlite::Connection;

#[derive(Default, Clone)]
pub struct ControlCenterService {
    repo: ControlCenterRepository,
    cloud_repo: CloudRepository,
    expected_setup_secret: Option<String>,
}

impl ControlCenterService {
    pub fn new() -> Self {
        Self {
            repo: ControlCenterRepository::new(),
            cloud_repo: CloudRepository::new(),
            expected_setup_secret: None,
        }
    }

    pub fn with_repo(repo: ControlCenterRepository) -> Self {
        Self {
            repo,
            cloud_repo: CloudRepository::new(),
            expected_setup_secret: None,
        }
    }

    pub fn with_expected_setup_secret(mut self, secret: &str) -> Self {
        self.expected_setup_secret = Some(secret.to_string());
        self
    }

    pub fn repo(&self) -> &ControlCenterRepository {
        &self.repo
    }

    /// Executes `f` inside an atomic SQLite `BEGIN IMMEDIATE` write transaction on `conn`.
    ///
    /// In SQLite WAL mode across independent connections, `BEGIN IMMEDIATE` acquires the
    /// RESERVED write lock before any reads (honoring `busy_timeout`), ensuring every
    /// eligibility check and subsequent mutation observes the latest committed state serially.
    /// If `conn` is already inside an outer transaction, uses an atomic `SAVEPOINT`.
    /// An RAII guard guarantees rollback on error or panic.
    fn with_immediate_tx<T, F>(conn: &Connection, f: F) -> Result<T, ControlCenterError>
    where
        F: FnOnce() -> Result<T, ControlCenterError>,
    {
        struct TxGuard<'a> {
            conn: &'a Connection,
            savepoint: Option<String>,
            committed: bool,
        }

        impl<'a> Drop for TxGuard<'a> {
            fn drop(&mut self) {
                if !self.committed {
                    if let Some(ref sp) = self.savepoint {
                        let _ = self.conn.execute_batch(&format!(
                            "ROLLBACK TO SAVEPOINT {sp}; RELEASE SAVEPOINT {sp};"
                        ));
                    } else {
                        let _ = self.conn.execute_batch("ROLLBACK;");
                    }
                }
            }
        }

        let savepoint = if conn.is_autocommit() {
            conn.execute_batch("BEGIN IMMEDIATE;")?;
            None
        } else {
            let sp = format!(
                "sp_cc_{}",
                crypto::generate_entity_id("tx").replace('-', "_")
            );
            conn.execute_batch(&format!("SAVEPOINT {sp};"))?;
            Some(sp)
        };

        let mut guard = TxGuard {
            conn,
            savepoint,
            committed: false,
        };

        let result = f()?;

        if let Some(ref sp) = guard.savepoint {
            conn.execute_batch(&format!("RELEASE SAVEPOINT {sp};"))?;
        } else {
            conn.execute_batch("COMMIT;")?;
        }
        guard.committed = true;

        Ok(result)
    }

    // ============================================================================================
    // 1. PLATFORM ADMIN ONBOARDING & SETUP
    // ============================================================================================

    /// Validates username format and constraints for a platform administrator.
    pub fn validate_platform_admin_username(username: &str) -> Result<String, ControlCenterError> {
        let trimmed = username.trim();
        if trimmed.is_empty() {
            return Err(ControlCenterError::BadRequest(
                "Username cannot be empty".to_string(),
            ));
        }

        if trimmed.len() < 3 {
            return Err(ControlCenterError::BadRequest(
                "Username must be at least 3 characters long".to_string(),
            ));
        }

        if trimmed.len() > 64 {
            return Err(ControlCenterError::BadRequest(
                "Username cannot exceed 64 characters".to_string(),
            ));
        }

        if trimmed.chars().any(|c| c.is_whitespace()) {
            return Err(ControlCenterError::BadRequest(
                "Username cannot contain whitespace".to_string(),
            ));
        }

        if !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.' || c == '@')
        {
            return Err(ControlCenterError::BadRequest(
                "Username contains invalid characters; only letters, digits, and '_', '-', '.', '@' are permitted".to_string(),
            ));
        }

        if !trimmed.chars().any(|c| c.is_ascii_alphanumeric()) {
            return Err(ControlCenterError::BadRequest(
                "Username must contain at least one alphanumeric character".to_string(),
            ));
        }

        Ok(trimmed.to_lowercase())
    }

    /// Validates a business or merchant display name.
    pub fn validate_name(name: &str, field_name: &str) -> Result<String, ControlCenterError> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(ControlCenterError::BadRequest(format!(
                "{} cannot be empty",
                field_name
            )));
        }
        if trimmed.len() < 2 {
            return Err(ControlCenterError::BadRequest(format!(
                "{} must be at least 2 characters long",
                field_name
            )));
        }
        if trimmed.len() > 128 {
            return Err(ControlCenterError::BadRequest(format!(
                "{} cannot exceed 128 characters",
                field_name
            )));
        }
        Ok(trimmed.to_string())
    }

    /// Validates an alphanumeric identifier string with specific permitted special characters.
    pub fn validate_identifier(
        id: &str,
        field_name: &str,
        allowed_special: &[char],
    ) -> Result<String, ControlCenterError> {
        let trimmed = id.trim();
        if trimmed.is_empty() {
            return Err(ControlCenterError::BadRequest(format!(
                "{} cannot be empty when specified",
                field_name
            )));
        }
        if trimmed.len() < 3 {
            return Err(ControlCenterError::BadRequest(format!(
                "{} must be at least 3 characters long",
                field_name
            )));
        }
        if trimmed.len() > 64 {
            return Err(ControlCenterError::BadRequest(format!(
                "{} cannot exceed 64 characters",
                field_name
            )));
        }
        if trimmed.chars().any(|c| c.is_whitespace()) {
            return Err(ControlCenterError::BadRequest(format!(
                "{} cannot contain whitespace",
                field_name
            )));
        }
        if !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || allowed_special.contains(&c))
        {
            return Err(ControlCenterError::BadRequest(format!(
                "{} contains invalid characters; only letters, digits, and {:?} are permitted",
                field_name, allowed_special
            )));
        }
        Ok(trimmed.to_string())
    }

    /// Enforces a strong password complexity policy for platform administrators.
    pub fn validate_platform_admin_password(
        password: &str,
        normalized_username: &str,
    ) -> Result<(), ControlCenterError> {
        if password.len() < 14 {
            return Err(ControlCenterError::BadRequest(
                "Password must be at least 14 characters long".to_string(),
            ));
        }

        if password.len() > 128 {
            return Err(ControlCenterError::BadRequest(
                "Password cannot exceed 128 characters".to_string(),
            ));
        }

        if password.chars().any(|c| c.is_whitespace()) {
            return Err(ControlCenterError::BadRequest(
                "Password cannot contain whitespace characters".to_string(),
            ));
        }

        if !password.chars().any(|c| c.is_ascii_uppercase()) {
            return Err(ControlCenterError::BadRequest(
                "Password must contain at least one uppercase letter (A-Z)".to_string(),
            ));
        }

        if !password.chars().any(|c| c.is_ascii_lowercase()) {
            return Err(ControlCenterError::BadRequest(
                "Password must contain at least one lowercase letter (a-z)".to_string(),
            ));
        }

        if !password.chars().any(|c| c.is_ascii_digit()) {
            return Err(ControlCenterError::BadRequest(
                "Password must contain at least one numeric digit (0-9)".to_string(),
            ));
        }

        if !password.chars().any(|c| !c.is_ascii_alphanumeric()) {
            return Err(ControlCenterError::BadRequest(
                "Password must contain at least one special character or symbol".to_string(),
            ));
        }

        if password.to_lowercase() == normalized_username.to_lowercase() {
            return Err(ControlCenterError::BadRequest(
                "Password cannot be the same as username".to_string(),
            ));
        }

        Ok(())
    }

    /// Masks a phone or mobile number for privacy preservation (e.g., +91******3210 or ******3210).
    pub fn mask_phone_number(phone: &str) -> String {
        let clean = phone.trim();
        if clean.len() <= 4 {
            return clean.to_string();
        }
        let prefix_len = if clean.starts_with('+') { 3 } else { 2 };
        let suffix_len = 4.min(clean.len().saturating_sub(prefix_len));
        let middle_len = clean.len().saturating_sub(prefix_len + suffix_len);
        let stars = "*".repeat(middle_len.max(4));
        format!(
            "{}{}{}",
            &clean[..prefix_len],
            stars,
            &clean[clean.len() - suffix_len..]
        )
    }

    /// Checks whether at least one platform administrator exists.
    pub fn has_platform_admin(&self, conn: &Connection) -> Result<bool, ControlCenterError> {
        let count = self.repo.count_platform_admins(conn)?;
        Ok(count > 0)
    }

    /// Creates a platform administrator with cryptographically secure Argon2id password hash.
    pub fn create_platform_admin(
        &self,
        conn: &Connection,
        id: &str,
        username: &str,
        password: &str,
        full_name: &str,
        role: PlatformAdminRole,
    ) -> Result<PlatformAdmin, ControlCenterError> {
        let trimmed_username = Self::validate_platform_admin_username(username)?;

        if let Some(_) = self
            .repo
            .get_platform_admin_by_username(conn, &trimmed_username)?
        {
            return Err(ControlCenterError::BadRequest(format!(
                "Platform admin with username {} already exists",
                trimmed_username
            )));
        }

        let pwd_hash = hash_password(password).map_err(|e| {
            ControlCenterError::BadRequest(format!("Password validation failed: {}", e))
        })?;

        let now = crypto::now_iso();
        let admin = PlatformAdmin {
            id: id.to_string(),
            username: trimmed_username,
            password_hash: pwd_hash,
            full_name: full_name.to_string(),
            role,
            status: PlatformAdminStatus::Active,
            created_at: now.clone(),
            updated_at: now,
        };

        self.repo.create_platform_admin(conn, &admin)?;
        Ok(admin)
    }

    /// Explicit, controlled bootstrap operation for the initial root platform administrator.
    ///
    /// Security Boundaries & Invariants:
    /// - Strictly refuses if ANY platform administrator already exists in the system.
    /// - Validates username format and enforces a strong password complexity policy.
    /// - Hashes password using cryptographically secure Argon2id with unique salt.
    /// - Plaintext credentials or secrets are never logged or stored.
    /// - Records an authoritative audit trail entry for the bootstrap event.
    /// - Executes check-and-insert atomically inside an SQLite IMMEDIATE transaction to eliminate TOCTOU races.
    pub fn bootstrap_platform_admin(
        &self,
        conn: &mut Connection,
        username: &str,
        password: &str,
        full_name: &str,
        setup_secret: &str,
    ) -> Result<BootstrapPlatformAdminOutcome, ControlCenterError> {
        // 1. Setup secret validation
        let trimmed_secret = setup_secret.trim();
        if trimmed_secret.is_empty() {
            return Err(ControlCenterError::BadRequest(
                "Setup secret is required for initial platform administrator provisioning".to_string(),
            ));
        }

        if trimmed_secret.len() < 32 {
            return Err(ControlCenterError::BadRequest(
                "Setup secret must be at least 32 characters long".to_string(),
            ));
        }

        // Environment-variable setup-secret acceptance is strictly prohibited
        if std::env::var("MERCHANT_OS_BOOTSTRAP_SETUP_KEY").is_ok() {
            return Err(ControlCenterError::BadRequest(
                "Supplying setup secret via MERCHANT_OS_BOOTSTRAP_SETUP_KEY environment variable is prohibited for security. Provide setup secret via secure stdin or interactive prompt.".to_string(),
            ));
        }

        // Validate secret against configured expected key if configured
        if let Some(ref exp) = self.expected_setup_secret {
            if !crypto::constant_time_compare(trimmed_secret, exp.trim()) {
                return Err(ControlCenterError::Unauthorized(
                    "Invalid setup secret provided for administrator bootstrap".to_string(),
                ));
            }
        }

        // Verify that this secret has not already been consumed
        let secret_hash = crypto::hash_cloud_token(trimmed_secret);
        let secret_meta_key = format!("bootstrap_consumed_secret_{}", secret_hash);
        let consumed_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM system_metadata WHERE key = ?1",
                rusqlite::params![secret_meta_key],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if consumed_count > 0 {
            return Err(ControlCenterError::BadRequest(
                "Setup secret has already been used and cannot be reused".to_string(),
            ));
        }

        // 2. Fast pre-check: refuse immediately if ANY platform administrator already exists
        let existing_count = self.repo.count_platform_admins(conn)?;
        if existing_count > 0 {
            return Err(ControlCenterError::Conflict(
                "Platform administrator already exists; bootstrap is only permitted for initial setup".to_string(),
            ));
        }

        // 3. Validate username format before opening transaction
        let normalized_username = Self::validate_platform_admin_username(username)?;

        // 4. Enforce strong password complexity policy before opening transaction (min 14 chars)
        Self::validate_platform_admin_password(password, &normalized_username)?;

        // 5. Resolve full name
        let trimmed_name = full_name.trim();
        let resolved_name = if trimmed_name.is_empty() {
            "Platform Administrator"
        } else {
            trimmed_name
        };

        // 6. Generate secure Argon2id password hash (computed prior to holding the transaction write lock)
        let pwd_hash = hash_password(password).map_err(|e| {
            ControlCenterError::BadRequest(format!("Password validation failed: {}", e))
        })?;

        // 7. Generate 10 cryptographically secure one-time emergency recovery codes
        let recovery_codes = crypto::generate_recovery_codes_batch(10);
        let code_hashes: Vec<String> = recovery_codes
            .iter()
            .map(|code| crypto::hash_recovery_code(code))
            .collect();

        let id = crypto::generate_entity_id("padmin");
        let now = crypto::now_iso();
        let admin = PlatformAdmin {
            id: id.clone(),
            username: normalized_username,
            password_hash: pwd_hash,
            full_name: resolved_name.to_string(),
            role: PlatformAdminRole::PlatformAdmin,
            status: PlatformAdminStatus::Active,
            created_at: now.clone(),
            updated_at: now.clone(),
        };

        // 8. Acquire SQLite IMMEDIATE transaction lock to serialize concurrent bootstrap processes
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;

        // Authoritative in-transaction check under exclusive write lock
        let in_tx_count = self.repo.count_platform_admins(&tx)?;
        if in_tx_count > 0 {
            return Err(ControlCenterError::Conflict(
                "Platform administrator already exists; bootstrap is only permitted for initial setup".to_string(),
            ));
        }

        // In-transaction check for consumed secret
        let in_tx_consumed: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM system_metadata WHERE key = ?1",
                rusqlite::params![secret_meta_key],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if in_tx_consumed > 0 {
            return Err(ControlCenterError::BadRequest(
                "Setup secret has already been used and cannot be reused".to_string(),
            ));
        }

        self.repo.create_platform_admin(&tx, &admin)?;
        self.repo
            .insert_recovery_codes(&tx, &admin.id, &code_hashes)?;

        // Mark setup secret permanently consumed
        tx.execute(
            "INSERT INTO system_metadata (key, value, updated_at) VALUES (?1, 'CONSUMED', ?2)",
            rusqlite::params![secret_meta_key, now],
        )?;

        self.record_audit(
            &tx,
            "PLATFORM",
            Some(&admin.id),
            "ADMIN_BOOTSTRAP",
            "PLATFORM_ADMIN",
            Some(&admin.id),
            Some("Initial root platform administrator bootstrapped successfully via server CLI"),
            None,
        );

        self.record_audit(
            &tx,
            "PLATFORM",
            Some(&admin.id),
            "RECOVERY_CODES_GENERATED",
            "PLATFORM_ADMIN_RECOVERY_CODES",
            Some(&admin.id),
            Some("10 cryptographically secure one-time emergency recovery codes generated"),
            None,
        );

        tx.commit()?;

        Ok(BootstrapPlatformAdminOutcome {
            admin,
            recovery_codes,
        })
    }

    /// Verifies and consumes a single-use emergency recovery code for an administrator.
    /// Returns true if valid and consumed, false if invalid or already consumed.
    pub fn verify_and_consume_recovery_code(
        &self,
        conn: &Connection,
        admin_id: &str,
        recovery_code: &str,
    ) -> Result<bool, ControlCenterError> {
        let code_hash = crypto::hash_recovery_code(recovery_code);
        if let Some(code_record_id) = self.repo.consume_recovery_code(conn, admin_id, &code_hash)? {
            self.record_audit(
                conn,
                "PLATFORM",
                Some(admin_id),
                "RECOVERY_CODE_CONSUMED",
                "PLATFORM_ADMIN_RECOVERY_CODES",
                Some(&code_record_id), // Non-secret primary key ID; NEVER the hash or plaintext code
                Some("Emergency one-time recovery code successfully consumed"),
                None,
            );
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Controlled helper to ensure root administrator; delegates to bootstrap_platform_admin
    /// and refuses if an administrator already exists.
    pub fn ensure_default_platform_admin(
        &self,
        conn: &mut Connection,
        username: &str,
        password: &str,
        full_name: &str,
    ) -> Result<PlatformAdmin, ControlCenterError> {
        let existing_count = self.repo.count_platform_admins(conn)?;
        if existing_count > 0 {
            if let Some(existing) = self.repo.get_platform_admin_by_username(conn, username)? {
                return Ok(existing);
            }
            return Err(ControlCenterError::Conflict(
                "Platform administrator already exists; bootstrap is only permitted for initial setup".to_string(),
            ));
        }

        let default_secret = "test_setup_secret_32_characters_long_platform_operator!";
        match self.bootstrap_platform_admin(conn, username, password, full_name, default_secret) {
            Ok(outcome) => Ok(outcome.admin),
            Err(ControlCenterError::Conflict(_)) => {
                let normalized = Self::validate_platform_admin_username(username)?;
                if let Some(existing) = self
                    .repo
                    .get_platform_admin_by_username(conn, &normalized)?
                {
                    Ok(existing)
                } else {
                    Err(ControlCenterError::Conflict(
                        "Platform administrator already exists; bootstrap is only permitted for initial setup".to_string(),
                    ))
                }
            }
            Err(e) => Err(e),
        }
    }

    // ============================================================================================
    // 2. AUTHENTICATION & SESSION MANAGEMENT
    // ============================================================================================

    /// Counts server-side registered active MFA factors for an administrator:
    /// returns `(passkey_count, has_confirmed_totp)`.
    pub fn count_active_mfa_factors(
        &self,
        conn: &Connection,
        admin_id: &str,
    ) -> Result<(usize, bool), ControlCenterError> {
        let passkeys = self.repo.list_active_passkeys_by_admin_id(conn, admin_id)?;
        let totp = self.repo.get_totp_by_admin_id(conn, admin_id)?;
        let has_confirmed_totp = matches!(totp, Some(t) if t.is_confirmed && !t.is_revoked);
        Ok((passkeys.len(), has_confirmed_totp))
    }

    /// Sole authoritative helper for issuing a full 12-hour platform administrator session.
    /// Must ONLY be called after mandatory MFA verification or confirmed MFA re-enrollment.
    fn issue_admin_session(
        &self,
        conn: &Connection,
        admin: PlatformAdmin,
        audit_action: &str,
        audit_details: &str,
        client_ip: Option<&str>,
    ) -> Result<PlatformAdminLoginResponse, ControlCenterError> {
        let token = format!(
            "tok_admin_{}",
            hex::encode({
                let mut b = [0u8; 32];
                argon2::password_hash::rand_core::OsRng.fill_bytes(&mut b);
                b
            })
        );
        let token_hash = crypto::hash_cloud_token(&token);
        let now = crypto::now_iso();
        let expires_at = crypto::expires_at_iso(43200); // 12 hours
        let session_id = crypto::generate_entity_id("pasess");

        let session = PlatformAdminSession {
            id: session_id,
            admin_id: admin.id.clone(),
            session_token_hash: token_hash,
            role: admin.role,
            status: PlatformAdminSessionStatus::Active,
            expires_at,
            revoked_at: None,
            created_at: now.clone(),
            updated_at: now,
        };

        self.repo.create_admin_session(conn, &session)?;

        self.record_audit(
            conn,
            "PLATFORM",
            Some(&admin.id),
            audit_action,
            "PLATFORM_SESSION",
            Some(&session.id),
            Some(audit_details),
            client_ip,
        );

        Ok(PlatformAdminLoginResponse {
            token,
            admin,
            session,
        })
    }

    /// Validates a password-authenticated `PRE_AUTH_LOGIN` challenge token without consuming it.
    /// Returns `(challenge, token_hash, active_admin)`.
    fn validate_preauth_challenge(
        &self,
        conn: &Connection,
        preauth_token: &str,
    ) -> Result<(PlatformAdminAuthChallenge, String, PlatformAdmin), ControlCenterError> {
        let trimmed = preauth_token.trim();
        if !trimmed.starts_with("tok_preauth_") {
            return Err(ControlCenterError::Unauthorized(
                "Invalid pre-authentication challenge".to_string(),
            ));
        }

        let token_hash = crypto::hash_cloud_token(trimmed);
        let challenge = match self.repo.get_auth_challenge_by_token(conn, &token_hash)? {
            Some(c) => c,
            None => {
                return Err(ControlCenterError::Unauthorized(
                    "Invalid pre-authentication challenge".to_string(),
                ))
            }
        };

        if challenge.challenge_type != "PRE_AUTH_LOGIN"
            || challenge.is_used
            || crypto::is_expired(&challenge.expires_at)
        {
            return Err(ControlCenterError::Unauthorized(
                "Expired or invalid pre-authentication challenge".to_string(),
            ));
        }

        let admin_id = challenge
            .admin_id
            .as_deref()
            .ok_or_else(|| {
                ControlCenterError::Unauthorized("Invalid pre-authentication context".to_string())
            })?;

        let admin = match self.repo.get_platform_admin_by_id(conn, admin_id)? {
            Some(a) => a,
            None => {
                return Err(ControlCenterError::Unauthorized(
                    "Administrator not found".to_string(),
                ))
            }
        };

        if admin.status != PlatformAdminStatus::Active {
            return Err(ControlCenterError::AdminSuspended(
                "Administrator account is suspended".to_string(),
            ));
        }

        Ok((challenge, token_hash, admin))
    }

    /// Validates a restricted recovery MFA re-enrollment token (`tok_recov_mfa_*`) without consuming it.
    /// Returns `(challenge, token_hash, active_admin)`.
    fn validate_recovery_mfa_challenge(
        &self,
        conn: &Connection,
        token: &str,
    ) -> Result<(PlatformAdminRecoveryMfaChallenge, String, PlatformAdmin), ControlCenterError> {
        let trimmed = token.trim();
        if !trimmed.starts_with("tok_recov_mfa_") {
            return Err(ControlCenterError::Unauthorized(
                "Invalid recovery MFA enrollment token".to_string(),
            ));
        }

        let token_hash = crypto::hash_cloud_token(trimmed);
        let challenge = match self
            .repo
            .get_recovery_mfa_challenge_by_token_hash(conn, &token_hash)?
        {
            Some(c) => c,
            None => {
                return Err(ControlCenterError::Unauthorized(
                    "Invalid recovery MFA enrollment token".to_string(),
                ))
            }
        };

        if challenge.is_used || crypto::is_expired(&challenge.expires_at) {
            return Err(ControlCenterError::Unauthorized(
                "Expired or already used recovery MFA enrollment token".to_string(),
            ));
        }

        let admin = match self.repo.get_platform_admin_by_id(conn, &challenge.admin_id)? {
            Some(a) => a,
            None => {
                return Err(ControlCenterError::Unauthorized(
                    "Administrator account not found".to_string(),
                ))
            }
        };

        if admin.status != PlatformAdminStatus::Active {
            return Err(ControlCenterError::AdminSuspended(
                "Administrator account is suspended".to_string(),
            ));
        }

        Ok((challenge, token_hash, admin))
    }

    /// Stage A — Password verification for platform administrator authentication.
    ///
    /// Security invariant (C2.1.2):
    /// - NEVER creates a full administrator session or issues a `tok_admin_*` token.
    /// - Rejects login if initial out-of-band MFA enrollment has not yet been confirmed.
    /// - On valid password + confirmed MFA factors, creates a short-lived (5-minute),
    ///   single-use, identity-bound `PRE_AUTH_LOGIN` challenge (stored hashed at rest).
    pub fn login(
        &self,
        conn: &Connection,
        input: PlatformAdminLoginInput,
        client_ip: Option<&str>,
    ) -> Result<PlatformAdminPreAuthResponse, ControlCenterError> {
        let rl_key = format!("login:ip:{}", client_ip.unwrap_or("unknown"));
        self.check_rate_limit(conn, &rl_key)?;

        let username = input.username.trim().to_lowercase();
        let admin = match self.repo.get_platform_admin_by_username(conn, &username)? {
            Some(a) => a,
            None => {
                self.record_auth_failure(conn, &rl_key)?;
                self.record_audit(
                    conn,
                    "PLATFORM",
                    None,
                    "ADMIN_AUTH_FAILURE",
                    "PLATFORM_ADMIN",
                    None,
                    Some("Platform admin username not found"),
                    client_ip,
                );
                return Err(ControlCenterError::Unauthorized(
                    "Invalid platform credentials".to_string(),
                ));
            }
        };

        if admin.status != PlatformAdminStatus::Active {
            self.record_auth_failure(conn, &rl_key)?;
            self.record_audit(
                conn,
                "PLATFORM",
                Some(&admin.id),
                "ADMIN_AUTH_FAILURE",
                "PLATFORM_ADMIN",
                Some(&admin.id),
                Some("Platform admin account is suspended"),
                client_ip,
            );
            return Err(ControlCenterError::AdminSuspended(
                "Platform administrator account is suspended".to_string(),
            ));
        }

        let is_valid = verify_password(&input.password, &admin.password_hash).map_err(|e| {
            ControlCenterError::Internal(format!("Password verification failed: {}", e))
        })?;

        if !is_valid {
            self.record_auth_failure(conn, &rl_key)?;
            self.record_audit(
                conn,
                "PLATFORM",
                Some(&admin.id),
                "ADMIN_AUTH_FAILURE",
                "PLATFORM_ADMIN",
                Some(&admin.id),
                Some("Invalid password attempt"),
                client_ip,
            );
            return Err(ControlCenterError::Unauthorized(
                "Invalid platform credentials".to_string(),
            ));
        }

        // Determine registered & confirmed MFA factors server-side (never trust client).
        let (passkey_count, has_confirmed_totp) = self.count_active_mfa_factors(conn, &admin.id)?;
        let mut allowed_methods = Vec::new();
        if passkey_count > 0 {
            allowed_methods.push("webauthn".to_string());
        }
        if has_confirmed_totp {
            allowed_methods.push("totp".to_string());
        }

        if allowed_methods.is_empty() {
            self.record_audit(
                conn,
                "PLATFORM",
                Some(&admin.id),
                "ADMIN_AUTH_BLOCKED_NO_MFA",
                "PLATFORM_ADMIN",
                Some(&admin.id),
                Some("Administrator login blocked: initial out-of-band MFA enrollment is not confirmed"),
                client_ip,
            );
            return Err(ControlCenterError::Forbidden(
                "Mandatory MFA enrollment is required before administrator login. Complete initial TOTP enrollment via server CLI."
                    .to_string(),
            ));
        }

        // Rate limit reset on successful Stage A password verification
        self.reset_rate_limit(conn, &rl_key)?;

        // Generate short-lived, single-use, identity-bound PRE_AUTH_LOGIN challenge (5-minute TTL)
        let preauth_token = format!(
            "tok_preauth_{}",
            hex::encode({
                let mut b = [0u8; 32];
                argon2::password_hash::rand_core::OsRng.fill_bytes(&mut b);
                b
            })
        );
        let preauth_hash = crypto::hash_cloud_token(&preauth_token);
        let now = crypto::now_iso();
        let ttl_secs: u64 = 300;
        let expires_at = crypto::expires_at_iso(ttl_secs);

        let challenge = PlatformAdminAuthChallenge {
            id: crypto::generate_entity_id("pachall"),
            admin_id: Some(admin.id.clone()),
            challenge_token: preauth_hash,
            challenge_type: "PRE_AUTH_LOGIN".to_string(),
            rp_id: "merchantos.local".to_string(),
            origin: "https://admin.merchantos.local".to_string(),
            expires_at,
            is_used: false,
            created_at: now,
        };

        self.repo.create_auth_challenge(conn, &challenge)?;

        self.record_audit(
            conn,
            "PLATFORM",
            Some(&admin.id),
            "ADMIN_PREAUTH_ISSUED",
            "PLATFORM_AUTH_CHALLENGE",
            Some(&challenge.id),
            Some("Stage A password verified; restricted MFA pre-authentication challenge issued"),
            client_ip,
        );

        Ok(PlatformAdminPreAuthResponse {
            auth_status: "MFA_REQUIRED".to_string(),
            preauth_token,
            expires_in_seconds: ttl_secs,
            allowed_methods,
        })
    }

    /// Out-of-band CLI Step 1: Generates an initial TOTP secret for an administrator who has
    /// zero active MFA factors. Refuses if any MFA factor is already confirmed/registered.
    pub fn initiate_cli_initial_totp_enrollment(
        &self,
        conn: &Connection,
        username: &str,
        password: &str,
        issuer: &str,
    ) -> Result<TotpEnrollResponse, ControlCenterError> {
        let normalized = username.trim().to_lowercase();
        let admin = match self.repo.get_platform_admin_by_username(conn, &normalized)? {
            Some(a) => a,
            None => {
                return Err(ControlCenterError::Unauthorized(
                    "Invalid platform administrator credentials".to_string(),
                ))
            }
        };

        if admin.status != PlatformAdminStatus::Active {
            return Err(ControlCenterError::AdminSuspended(
                "Platform administrator account is suspended".to_string(),
            ));
        }

        let is_valid = verify_password(password, &admin.password_hash).map_err(|e| {
            ControlCenterError::Internal(format!("Password verification failed: {}", e))
        })?;
        if !is_valid {
            return Err(ControlCenterError::Unauthorized(
                "Invalid platform administrator credentials".to_string(),
            ));
        }

        let (totp, enroll_res) = self.build_pending_totp_enrollment(&admin, issuer)?;

        Self::with_immediate_tx(conn, || {
            let (passkey_count, has_confirmed_totp) =
                self.count_active_mfa_factors(conn, &admin.id)?;
            if passkey_count > 0 || has_confirmed_totp {
                return Err(ControlCenterError::Conflict(
                    "Initial MFA enrollment is already complete for this administrator".to_string(),
                ));
            }

            let written = self.repo.upsert_totp_if_no_active_mfa(conn, &totp)?;
            if !written {
                return Err(ControlCenterError::Conflict(
                    "Initial MFA enrollment is already complete for this administrator".to_string(),
                ));
            }

            self.record_audit(
                conn,
                "PLATFORM",
                Some(&admin.id),
                "ADMIN_CLI_TOTP_ENROLL_INITIATED",
                "PLATFORM_TOTP",
                Some(&admin.id),
                Some("Out-of-band CLI initial TOTP enrollment initiated (awaiting OTP confirmation)"),
                None,
            );
            Ok(())
        })?;

        Ok(enroll_res)
    }

    /// Out-of-band CLI Step 2: Confirms the pending initial TOTP enrollment with a valid 6-digit OTP.
    /// Until this succeeds, `is_confirmed` remains 0 and network login remains blocked.
    pub fn confirm_cli_initial_totp_enrollment(
        &self,
        conn: &Connection,
        username: &str,
        code: &str,
    ) -> Result<(), ControlCenterError> {
        let normalized = username.trim().to_lowercase();
        let rl_key = format!("cli_totp:{}", normalized);
        self.check_rate_limit(conn, &rl_key)?;

        let admin = match self.repo.get_platform_admin_by_username(conn, &normalized)? {
            Some(a) => a,
            None => {
                self.record_auth_failure(conn, &rl_key)?;
                return Err(ControlCenterError::Unauthorized(
                    "Administrator not found".to_string(),
                ));
            }
        };

        if admin.status != PlatformAdminStatus::Active {
            return Err(ControlCenterError::AdminSuspended(
                "Platform administrator account is suspended".to_string(),
            ));
        }

        let (passkey_count, has_confirmed_totp) = self.count_active_mfa_factors(conn, &admin.id)?;
        if passkey_count > 0 || has_confirmed_totp {
            return Err(ControlCenterError::Conflict(
                "Initial MFA enrollment is already complete for this administrator".to_string(),
            ));
        }

        match self.verify_and_confirm_totp(conn, &admin.id, code, None) {
            Ok(()) => {
                self.reset_rate_limit(conn, &rl_key)?;
                self.record_audit(
                    conn,
                    "PLATFORM",
                    Some(&admin.id),
                    "ADMIN_CLI_INITIAL_TOTP_CONFIRMED",
                    "PLATFORM_TOTP",
                    Some(&admin.id),
                    Some("Initial out-of-band CLI TOTP MFA enrollment confirmed"),
                    None,
                );
                Ok(())
            }
            Err(e) => {
                self.record_auth_failure(conn, &rl_key)?;
                Err(e)
            }
        }
    }

    /// Revokes an active platform admin session.
    pub fn logout(
        &self,
        conn: &Connection,
        token: &str,
        client_ip: Option<&str>,
    ) -> Result<(), ControlCenterError> {
        let token_hash = crypto::hash_cloud_token(token);
        let session = match self
            .repo
            .get_admin_session_by_token_hash(conn, &token_hash)?
        {
            Some(s) => s,
            None => {
                return Err(ControlCenterError::Unauthorized(
                    "Invalid platform admin session token".to_string(),
                ))
            }
        };

        let now = crypto::now_iso();
        self.repo
            .revoke_admin_session(conn, &session.id, &session.admin_id, &now, &now)?;

        self.record_audit(
            conn,
            "PLATFORM",
            Some(&session.admin_id),
            "ADMIN_LOGOUT",
            "PLATFORM_SESSION",
            Some(&session.id),
            Some("Platform admin session logged out"),
            client_ip,
        );

        Ok(())
    }

    /// Server-side validation of short-lived platform administrator bearer token.
    /// Strictly rejects merchant/employee tokens, pre-authentication tokens, and recovery tokens.
    pub fn validate_session(
        &self,
        conn: &Connection,
        token: &str,
    ) -> Result<PlatformAdminSessionContext, ControlCenterError> {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            return Err(ControlCenterError::Unauthorized(
                "Missing authorization token".to_string(),
            ));
        }

        // Pre-authentication and recovery tokens MUST NEVER access protected admin endpoints
        if trimmed.starts_with("tok_preauth_")
            || trimmed.starts_with("tok_recov_")
            || trimmed.starts_with("tok_recov_mfa_")
        {
            return Err(ControlCenterError::Forbidden(
                "Pre-authentication and recovery tokens cannot access protected administrative endpoints"
                    .to_string(),
            ));
        }

        // Must NOT be a merchant token (neither cloud merchant token nor local merchant/employee session token)
        if trimmed.starts_with("tok_cloud_")
            || trimmed.starts_with("tok_session_")
            || (trimmed.starts_with("tok_") && !trimmed.starts_with("tok_admin_"))
        {
            return Err(ControlCenterError::Forbidden(
                "Merchant sessions are strictly prohibited from accessing Control Center API"
                    .to_string(),
            ));
        }

        let token_hash = crypto::hash_cloud_token(trimmed);
        let session = match self
            .repo
            .get_admin_session_by_token_hash(conn, &token_hash)?
        {
            Some(s) => s,
            None => {
                return Err(ControlCenterError::Unauthorized(
                    "Invalid platform admin token".to_string(),
                ))
            }
        };

        if session.status == PlatformAdminSessionStatus::Revoked {
            return Err(ControlCenterError::TokenRevoked(
                "Platform admin session has been revoked".to_string(),
            ));
        }

        if session.status == PlatformAdminSessionStatus::Expired
            || crypto::is_expired(&session.expires_at)
        {
            let now = crypto::now_iso();
            let _ = self
                .repo
                .revoke_admin_session(conn, &session.id, &session.admin_id, &now, &now);
            return Err(ControlCenterError::TokenExpired(
                "Platform admin session has expired".to_string(),
            ));
        }

        let admin = match self
            .repo
            .get_platform_admin_by_id(conn, &session.admin_id)?
        {
            Some(a) => a,
            None => {
                return Err(ControlCenterError::Unauthorized(
                    "Platform admin record not found".to_string(),
                ))
            }
        };

        if admin.status != PlatformAdminStatus::Active {
            return Err(ControlCenterError::AdminSuspended(
                "Platform admin account is suspended".to_string(),
            ));
        }

        Ok(PlatformAdminSessionContext { admin, session })
    }

    // ============================================================================================
    // 2B. ADVANCED AUTHENTICATION (WEBAUTHN, TOTP, RECOVERY, RATE LIMITING)
    // ============================================================================================

    fn check_rate_limit(&self, conn: &Connection, key: &str) -> Result<(), ControlCenterError> {
        crate::control_center::rate_limit::RateLimiter::check_rate_limit(conn, key)
    }

    fn record_auth_failure(&self, conn: &Connection, key: &str) -> Result<(), ControlCenterError> {
        let _ = crate::control_center::rate_limit::RateLimiter::record_failure(conn, key, 5, 900, 900)?;
        Ok(())
    }

    fn reset_rate_limit(&self, conn: &Connection, key: &str) -> Result<(), ControlCenterError> {
        crate::control_center::rate_limit::RateLimiter::reset_rate_limit(conn, key)
    }

    /// Generates a WebAuthn registration challenge for the authenticated administrator.
    pub fn generate_webauthn_register_challenge(
        &self,
        conn: &Connection,
        admin_id: &str,
        rp_id: &str,
        origin: &str,
    ) -> Result<WebauthnRegisterChallengeResponse, ControlCenterError> {
        let admin = match self.repo.get_platform_admin_by_id(conn, admin_id)? {
            Some(a) => a,
            None => {
                return Err(ControlCenterError::Unauthorized(
                    "Administrator not found".to_string(),
                ))
            }
        };

        let challenge_token = crate::control_center::webauthn::generate_webauthn_challenge();
        let challenge_id = crypto::generate_entity_id("pachall");
        let now = crypto::now_iso();
        let expires_at = crypto::expires_at_iso(300); // 5 minutes

        let challenge = PlatformAdminAuthChallenge {
            id: challenge_id,
            admin_id: Some(admin.id.clone()),
            challenge_token: challenge_token.clone(),
            challenge_type: "WEBAUTHN_REG".to_string(),
            rp_id: rp_id.to_string(),
            origin: origin.to_string(),
            expires_at,
            is_used: false,
            created_at: now,
        };

        self.repo.create_auth_challenge(conn, &challenge)?;

        Ok(WebauthnRegisterChallengeResponse {
            challenge: challenge_token,
            rp: WebauthnRelyingParty {
                name: "Merchant OS Platform".to_string(),
                id: rp_id.to_string(),
            },
            user: WebauthnUser {
                id: admin.id,
                name: admin.username,
                display_name: admin.full_name,
            },
            pub_key_cred_params: vec![
                PubKeyCredParam {
                    r#type: "public-key".to_string(),
                    alg: -7, // ES256
                },
                PubKeyCredParam {
                    r#type: "public-key".to_string(),
                    alg: -8, // EdDSA
                },
            ],
            timeout: 60000,
        })
    }

    /// Pure cryptographic & format validation of a WebAuthn registration response payload
    /// (`clientDataJSON`, origin-RP consistency, CBOR `attestationObject`, and credential ID).
    fn validate_webauthn_register_payload(
        input: &WebauthnRegisterVerifyInput,
        rp_id: &str,
        allowed_origins: &[String],
    ) -> Result<crate::control_center::webauthn::VerifiedAttestation, ControlCenterError> {
        let client_data = crate::control_center::webauthn::verify_client_data(
            input.client_data_json.as_bytes(),
            "webauthn.create",
            &input.challenge,
            allowed_origins,
        )?;
        if !crate::control_center::webauthn::is_origin_consistent_with_rp_id(
            &client_data.origin,
            rp_id,
        ) {
            return Err(ControlCenterError::BadRequest(
                "WebAuthn registration origin is not consistent with configured RP ID".to_string(),
            ));
        }

        // Strictly require attestation_object; legacy public-key fallback is removed
        let att_raw_str = match &input.attestation_object {
            Some(s) if !s.trim().is_empty() => s.trim(),
            _ => {
                return Err(ControlCenterError::BadRequest(
                    "Missing required attestationObject in WebAuthn registration response"
                        .to_string(),
                ));
            }
        };

        use base64::Engine;
        let att_bytes = if let Ok(b) = hex::decode(att_raw_str) {
            b
        } else if let Ok(b) = crate::control_center::webauthn::base64_url_decode(att_raw_str) {
            b
        } else if let Ok(b) = base64::engine::general_purpose::STANDARD.decode(att_raw_str) {
            b
        } else {
            return Err(ControlCenterError::BadRequest(
                "Invalid attestationObject encoding: expected Hex or Base64/Base64URL".to_string(),
            ));
        };

        let verified = crate::control_center::webauthn::verify_attestation_object(&att_bytes, rp_id)
            .map_err(|e| {
                ControlCenterError::BadRequest(format!("Attestation verification failed: {}", e))
            })?;

        // If input.credential_id is specified, verify it matches the attested credential ID
        if !input.credential_id.trim().is_empty() {
            let clean_input_id = input.credential_id.trim().trim_end_matches('=');
            let clean_verified_id = verified.credential_id.trim_end_matches('=');
            if clean_input_id != clean_verified_id
                && !clean_input_id.eq_ignore_ascii_case(&verified.credential_id)
            {
                let input_bytes = hex::decode(clean_input_id).or_else(|_| {
                    crate::control_center::webauthn::base64_url_decode(clean_input_id)
                });
                let cred_bytes =
                    crate::control_center::webauthn::base64_url_decode(&verified.credential_id);
                if input_bytes.is_err()
                    || cred_bytes.is_err()
                    || input_bytes.unwrap() != cred_bytes.unwrap()
                {
                    return Err(ControlCenterError::BadRequest(
                        "Attestation credential ID does not match request credential ID"
                            .to_string(),
                    ));
                }
            }
        }

        Ok(verified)
    }

    /// Validates and atomically consumes a `WEBAUTHN_REG` challenge inside an active
    /// `BEGIN IMMEDIATE` transaction. Never ignores the boolean return of challenge consumption.
    fn validate_and_consume_webauthn_reg_challenge_in_tx(
        &self,
        conn: &Connection,
        admin_id: &str,
        challenge_token: &str,
        rp_id: &str,
    ) -> Result<(), ControlCenterError> {
        let challenge = match self.repo.get_auth_challenge_by_token(conn, challenge_token)? {
            Some(c) => c,
            None => {
                return Err(ControlCenterError::BadRequest(
                    "Invalid or non-existent registration challenge".to_string(),
                ))
            }
        };

        if challenge.challenge_type != "WEBAUTHN_REG" {
            return Err(ControlCenterError::BadRequest(
                "Mismatched challenge type for passkey registration".to_string(),
            ));
        }

        if challenge.admin_id.as_deref() != Some(admin_id) {
            return Err(ControlCenterError::Unauthorized(
                "Challenge was issued to a different administrator".to_string(),
            ));
        }

        if !challenge.rp_id.eq_ignore_ascii_case(rp_id.trim()) {
            return Err(ControlCenterError::BadRequest(
                "Registration challenge RP ID does not match server WebAuthn RP ID".to_string(),
            ));
        }

        if challenge.is_used {
            return Err(ControlCenterError::BadRequest(
                "Registration challenge has already been used".to_string(),
            ));
        }

        if crypto::is_expired(&challenge.expires_at) {
            return Err(ControlCenterError::BadRequest(
                "Registration challenge has expired".to_string(),
            ));
        }

        // Atomically consume single-use challenge strictly scoped to type + admin_id (AUD-H2)
        let consumed = self.repo.consume_auth_challenge_scoped(
            conn,
            challenge_token,
            "WEBAUTHN_REG",
            admin_id,
        )?;
        if !consumed {
            return Err(ControlCenterError::BadRequest(
                "Registration challenge has already been used".to_string(),
            ));
        }

        Ok(())
    }

    /// Inserts a verified passkey and audit entry inside an active `BEGIN IMMEDIATE` transaction.
    fn insert_verified_passkey_in_tx(
        &self,
        conn: &Connection,
        admin_id: &str,
        verified: crate::control_center::webauthn::VerifiedAttestation,
        device_name: String,
        client_ip: Option<&str>,
    ) -> Result<PlatformAdminPasskey, ControlCenterError> {
        let credential_id = verified.credential_id;

        if self
            .repo
            .get_passkey_by_credential_id(conn, &credential_id)?
            .is_some()
        {
            return Err(ControlCenterError::Conflict(
                "Passkey credential ID is already registered".to_string(),
            ));
        }

        let existing_passkeys = self.repo.list_active_passkeys_by_admin_id(conn, admin_id)?;
        if existing_passkeys.len() >= 10 {
            return Err(ControlCenterError::BadRequest(
                "Maximum passkeys limit (10) reached for administrator".to_string(),
            ));
        }

        let passkey_id = crypto::generate_entity_id("passkey");
        let now = crypto::now_iso();
        let passkey = PlatformAdminPasskey {
            id: passkey_id,
            admin_id: admin_id.to_string(),
            credential_id,
            public_key: verified.public_key_hex,
            algorithm: verified.algorithm,
            sign_count: verified.sign_count,
            device_name,
            is_revoked: false,
            revoked_at: None,
            created_at: now,
            last_used_at: None,
        };

        self.repo.create_passkey(conn, &passkey)?;

        self.record_audit(
            conn,
            "PLATFORM",
            Some(admin_id),
            "ADMIN_PASSKEY_REGISTERED",
            "PLATFORM_PASSKEY",
            Some(&passkey.id),
            Some("New WebAuthn passkey registered"),
            client_ip,
        );

        Ok(passkey)
    }

    /// Verifies WebAuthn registration response and registers the passkey atomically (AUD-H2).
    pub fn verify_webauthn_register(
        &self,
        conn: &Connection,
        admin_id: &str,
        input: WebauthnRegisterVerifyInput,
        rp_id: &str,
        allowed_origins: &[String],
        client_ip: Option<&str>,
    ) -> Result<PlatformAdminPasskey, ControlCenterError> {
        enum RegTxOutcome {
            Registered(PlatformAdminPasskey),
            BurnedChallengeErr(ControlCenterError),
        }

        let outcome = Self::with_immediate_tx(conn, || {
            self.validate_and_consume_webauthn_reg_challenge_in_tx(
                conn,
                admin_id,
                &input.challenge,
                rp_id,
            )?;

            // On tampered/invalid clientDataJSON or attestationObject, explicitly commit the
            // single-use challenge burn (with zero passkey inserted) to prevent oracle replay
            // against the same WEBAUTHN_REG challenge.
            let verified =
                match Self::validate_webauthn_register_payload(&input, rp_id, allowed_origins) {
                    Ok(v) => v,
                    Err(e) => return Ok(RegTxOutcome::BurnedChallengeErr(e)),
                };

            // If credential duplicate/limit check or SQLite insert fails, returning Err(...)
            // rolls back BOTH challenge consumption and credential write atomically.
            let passkey = self.insert_verified_passkey_in_tx(
                conn,
                admin_id,
                verified,
                input.device_name,
                client_ip,
            )?;

            Ok(RegTxOutcome::Registered(passkey))
        })?;

        match outcome {
            RegTxOutcome::Registered(passkey) => Ok(passkey),
            RegTxOutcome::BurnedChallengeErr(err) => Err(err),
        }
    }

    /// Stage B (WebAuthn) Step 1: Generates a WebAuthn authentication challenge bound to a valid
    /// password-authenticated `PRE_AUTH_LOGIN` challenge. Standalone passwordless login is prohibited.
    pub fn generate_webauthn_login_challenge(
        &self,
        conn: &Connection,
        preauth_token: &str,
        rp_id: &str,
        origin: &str,
        client_ip: Option<&str>,
    ) -> Result<WebauthnLoginChallengeResponse, ControlCenterError> {
        let rl_key = format!("webauthn:{}", client_ip.unwrap_or("unknown"));
        self.check_rate_limit(conn, &rl_key)?;

        let (_preauth_challenge, _preauth_hash, admin) =
            match self.validate_preauth_challenge(conn, preauth_token) {
                Ok(v) => v,
                Err(e) => {
                    if !matches!(e, ControlCenterError::AdminSuspended(_)) {
                        self.record_auth_failure(conn, &rl_key)?;
                    }
                    return Err(e);
                }
            };

        let passkeys = self.repo.list_active_passkeys_by_admin_id(conn, &admin.id)?;
        if passkeys.is_empty() {
            return Err(ControlCenterError::BadRequest(
                "No WebAuthn passkeys are registered for this administrator".to_string(),
            ));
        }

        let allow_credentials: Vec<WebauthnAllowCredential> = passkeys
            .into_iter()
            .map(|p| WebauthnAllowCredential {
                id: p.credential_id,
                r#type: "public-key".to_string(),
            })
            .collect();

        let challenge_token = crate::control_center::webauthn::generate_webauthn_challenge();
        let challenge_id = crypto::generate_entity_id("pachall");
        let now = crypto::now_iso();
        let expires_at = crypto::expires_at_iso(300); // 5 minutes

        let challenge = PlatformAdminAuthChallenge {
            id: challenge_id,
            admin_id: Some(admin.id),
            challenge_token: challenge_token.clone(),
            challenge_type: "WEBAUTHN_AUTH".to_string(),
            rp_id: rp_id.to_string(),
            origin: origin.to_string(),
            expires_at,
            is_used: false,
            created_at: now,
        };

        self.repo.create_auth_challenge(conn, &challenge)?;

        Ok(WebauthnLoginChallengeResponse {
            challenge: challenge_token,
            rp_id: rp_id.to_string(),
            allow_credentials,
            timeout: 60000,
        })
    }

    /// Stage B (WebAuthn) Step 2: Verifies password-authenticated pre-auth challenge,
    /// WebAuthn challenge ownership, passkey ownership, assertion signature, and clone counter,
    /// then atomically consumes challenges and issues a full 12-hour administrator session.
    ///
    /// Standalone passwordless WebAuthn login (missing or invalid `preauth_token`) is strictly rejected.
    pub fn verify_webauthn_login(
        &self,
        conn: &Connection,
        input: WebauthnLoginVerifyInput,
        rp_id: &str,
        allowed_origins: &[String],
        client_ip: Option<&str>,
    ) -> Result<PlatformAdminLoginResponse, ControlCenterError> {
        let rl_key = format!("webauthn:{}", client_ip.unwrap_or("unknown"));
        self.check_rate_limit(conn, &rl_key)?;

        // 1. Strictly require valid password-authenticated pre-authentication token (Decision 3)
        let preauth_raw = match input.preauth_token.as_deref() {
            Some(t) if !t.trim().is_empty() => t.trim(),
            _ => {
                self.record_auth_failure(conn, &rl_key)?;
                return Err(ControlCenterError::Unauthorized(
                    "Password verification and a valid pre-authentication token are required before WebAuthn authentication"
                        .to_string(),
                ));
            }
        };

        let (_preauth_challenge, preauth_hash, admin) =
            match self.validate_preauth_challenge(conn, preauth_raw) {
                Ok(v) => v,
                Err(e) => {
                    if !matches!(e, ControlCenterError::AdminSuspended(_)) {
                        self.record_auth_failure(conn, &rl_key)?;
                    }
                    return Err(e);
                }
            };

        // 2. Validate WebAuthn challenge existence, type, state, expiry, and administrator binding
        let challenge = match self
            .repo
            .get_auth_challenge_by_token(conn, &input.challenge)?
        {
            Some(c) => c,
            None => {
                self.record_auth_failure(conn, &rl_key)?;
                return Err(ControlCenterError::Unauthorized(
                    "Invalid authentication challenge".to_string(),
                ));
            }
        };

        if challenge.challenge_type != "WEBAUTHN_AUTH" {
            self.record_auth_failure(conn, &rl_key)?;
            return Err(ControlCenterError::BadRequest(
                "Mismatched challenge type for WebAuthn login".to_string(),
            ));
        }

        if challenge.is_used {
            self.record_auth_failure(conn, &rl_key)?;
            return Err(ControlCenterError::Unauthorized(
                "Authentication challenge has already been used".to_string(),
            ));
        }

        if crypto::is_expired(&challenge.expires_at) {
            self.record_auth_failure(conn, &rl_key)?;
            return Err(ControlCenterError::Unauthorized(
                "Authentication challenge has expired".to_string(),
            ));
        }

        // Challenge MUST belong to the exact password-authenticated administrator
        if challenge.admin_id.as_deref() != Some(admin.id.as_str()) {
            self.record_auth_failure(conn, &rl_key)?;
            return Err(ControlCenterError::Unauthorized(
                "Authentication challenge does not belong to the authenticated administrator"
                    .to_string(),
            ));
        }

        if !challenge.rp_id.eq_ignore_ascii_case(rp_id.trim()) {
            self.record_auth_failure(conn, &rl_key)?;
            return Err(ControlCenterError::Unauthorized(
                "Authentication challenge RP ID does not match server WebAuthn RP ID".to_string(),
            ));
        }

        // Consume single-use WebAuthn challenge atomically before cryptographic assertion check
        let wa_consumed = self.repo.consume_auth_challenge(conn, &input.challenge)?;
        if !wa_consumed {
            self.record_auth_failure(conn, &rl_key)?;
            return Err(ControlCenterError::Unauthorized(
                "Authentication challenge has already been used".to_string(),
            ));
        }

        // 3. Find passkey by credential ID and strictly verify ownership against pre-auth admin
        let passkey = match self
            .repo
            .get_passkey_by_credential_id(conn, &input.credential_id)?
        {
            Some(p) => p,
            None => {
                self.record_auth_failure(conn, &rl_key)?;
                return Err(ControlCenterError::Unauthorized(
                    "Passkey credential not found".to_string(),
                ));
            }
        };

        if passkey.is_revoked {
            self.record_auth_failure(conn, &rl_key)?;
            return Err(ControlCenterError::Unauthorized(
                "Passkey credential has been revoked".to_string(),
            ));
        }

        if passkey.admin_id != admin.id {
            self.record_auth_failure(conn, &rl_key)?;
            return Err(ControlCenterError::Unauthorized(
                "Passkey credential does not belong to the authenticated administrator".to_string(),
            ));
        }

        // 4. Decode clientDataJSON (accepts raw UTF-8 JSON or Base64URL-encoded JSON bytes)
        let client_data_owned: Vec<u8> = if input.client_data_json.trim_start().starts_with('{') {
            input.client_data_json.as_bytes().to_vec()
        } else if let Ok(decoded) =
            crate::control_center::webauthn::base64_url_decode(&input.client_data_json)
        {
            decoded
        } else {
            input.client_data_json.as_bytes().to_vec()
        };

        let client_data = match crate::control_center::webauthn::verify_client_data(
            &client_data_owned,
            "webauthn.get",
            &input.challenge,
            allowed_origins,
        ) {
            Ok(cd) => cd,
            Err(e) => {
                self.record_auth_failure(conn, &rl_key)?;
                return Err(ControlCenterError::Unauthorized(format!(
                    "Passkey verification failed: {}",
                    e
                )));
            }
        };

        if !crate::control_center::webauthn::is_origin_consistent_with_rp_id(
            &client_data.origin,
            rp_id,
        ) {
            self.record_auth_failure(conn, &rl_key)?;
            return Err(ControlCenterError::Unauthorized(
                "Passkey verification failed: WebAuthn origin is not consistent with configured RP ID"
                    .to_string(),
            ));
        }

        // 5. Decode authenticatorData, signature, and public key
        let auth_data_bytes = if let Ok(b) = hex::decode(&input.authenticator_data) {
            b
        } else if let Ok(b) =
            crate::control_center::webauthn::base64_url_decode(&input.authenticator_data)
        {
            b
        } else {
            self.record_auth_failure(conn, &rl_key)?;
            return Err(ControlCenterError::BadRequest(
                "Invalid authenticatorData encoding".to_string(),
            ));
        };

        let signature_bytes = if let Ok(b) = hex::decode(&input.signature) {
            b
        } else if let Ok(b) = crate::control_center::webauthn::base64_url_decode(&input.signature) {
            b
        } else {
            self.record_auth_failure(conn, &rl_key)?;
            return Err(ControlCenterError::BadRequest(
                "Invalid signature encoding".to_string(),
            ));
        };

        let public_key_bytes = if let Ok(b) = hex::decode(&passkey.public_key) {
            b
        } else if let Ok(b) =
            crate::control_center::webauthn::base64_url_decode(&passkey.public_key)
        {
            b
        } else {
            passkey.public_key.as_bytes().to_vec()
        };

        // 6. Cryptographic signature and authenticator data verification (RP ID + counter clone check)
        let new_sign_count = match crate::control_center::webauthn::verify_assertion_signature(
            &public_key_bytes,
            &passkey.algorithm,
            &auth_data_bytes,
            &client_data_owned,
            &signature_bytes,
            passkey.sign_count,
            rp_id,
        ) {
            Ok(count) => count,
            Err(e) => {
                if e.contains("cloned") || e.contains("sign_count") {
                    self.record_audit(
                        conn,
                        "PLATFORM",
                        Some(&admin.id),
                        "ADMIN_PASSKEY_CLONE_DETECTED",
                        "PLATFORM_PASSKEY",
                        Some(&passkey.id),
                        Some("Cloned authenticator detected: signature counter did not advance"),
                        client_ip,
                    );
                }
                self.record_auth_failure(conn, &rl_key)?;
                return Err(ControlCenterError::Unauthorized(format!(
                    "Passkey verification failed: {}",
                    e
                )));
            }
        };

        // 7 & 8. Atomically consume PRE_AUTH_LOGIN, advance monotonic sign_count (AUD-H4),
        // reset rate limit, and issue session inside a single BEGIN IMMEDIATE transaction (AUD-H2).
        let mut clone_conflict = false;
        let tx_res = Self::with_immediate_tx(conn, || {
            let preauth_consumed = self.repo.consume_auth_challenge(conn, &preauth_hash)?;
            if !preauth_consumed {
                return Err(ControlCenterError::Unauthorized(
                    "Pre-authentication challenge has already been consumed".to_string(),
                ));
            }

            let now = crypto::now_iso();
            let counter_updated = self.repo.update_passkey_sign_count(
                conn,
                &passkey.id,
                new_sign_count,
                &now,
            )?;
            if !counter_updated {
                clone_conflict = true;
                return Err(ControlCenterError::Unauthorized(
                    "Passkey verification failed: possible cloned authenticator detected (sign_count conflict)"
                        .to_string(),
                ));
            }

            self.reset_rate_limit(conn, &rl_key)?;

            self.issue_admin_session(
                conn,
                admin.clone(),
                "ADMIN_PASSKEY_LOGIN_SUCCESS",
                "Administrator authenticated successfully via password + WebAuthn passkey MFA",
                client_ip,
            )
        });

        match tx_res {
            Ok(resp) => Ok(resp),
            Err(e) => {
                if clone_conflict {
                    self.record_audit(
                        conn,
                        "PLATFORM",
                        Some(&admin.id),
                        "ADMIN_PASSKEY_CLONE_DETECTED",
                        "PLATFORM_PASSKEY",
                        Some(&passkey.id),
                        Some("Signature counter update rejected: concurrent advance or regression detected"),
                        client_ip,
                    );
                }
                self.record_auth_failure(conn, &rl_key)?;
                Err(e)
            }
        }
    }

    fn build_pending_totp_enrollment(
        &self,
        admin: &PlatformAdmin,
        issuer: &str,
    ) -> Result<(PlatformAdminTotp, TotpEnrollResponse), ControlCenterError> {
        let secret_base32 = crate::control_center::totp::generate_totp_secret();
        let master_key = crate::control_center::totp::resolve_totp_encryption_key()
            .map_err(ControlCenterError::Internal)?;
        let encrypted_secret = crate::control_center::totp::encrypt_totp_secret_at_rest(
            &secret_base32,
            &master_key,
        )
        .map_err(ControlCenterError::Internal)?;

        let now = crypto::now_iso();
        let totp_id = crypto::generate_entity_id("totp");
        let totp = PlatformAdminTotp {
            id: totp_id,
            admin_id: admin.id.clone(),
            secret_encrypted: encrypted_secret,
            algorithm: "SHA1".to_string(),
            digits: 6,
            period: 30,
            is_confirmed: false,
            last_used_timestep: 0,
            is_revoked: false,
            revoked_at: None,
            created_at: now.clone(),
            updated_at: now,
        };

        let otpauth_url = crate::control_center::totp::format_otpauth_url(
            &admin.username,
            &secret_base32,
            issuer,
        );

        Ok((
            totp,
            TotpEnrollResponse {
                secret: secret_base32,
                otpauth_url,
            },
        ))
    }

    /// Enrolls a new TOTP secret for an authenticated platform administrator atomically (AUD-H2).
    /// Guards against silently un-confirming the administrator's sole active MFA factor via both
    /// a `BEGIN IMMEDIATE` write transaction and a conditional SQL upsert predicate.
    pub fn enroll_totp(
        &self,
        conn: &Connection,
        admin_id: &str,
        issuer: &str,
    ) -> Result<TotpEnrollResponse, ControlCenterError> {
        // Look up admin & generate encrypted secret prior to acquiring write lock
        let admin = match self.repo.get_platform_admin_by_id(conn, admin_id)? {
            Some(a) => a,
            None => {
                return Err(ControlCenterError::Unauthorized(
                    "Administrator not found".to_string(),
                ))
            }
        };
        let (totp, enroll_res) = self.build_pending_totp_enrollment(&admin, issuer)?;

        Self::with_immediate_tx(conn, || {
            if self.repo.get_platform_admin_by_id(conn, admin_id)?.is_none() {
                return Err(ControlCenterError::Unauthorized(
                    "Administrator not found".to_string(),
                ));
            }

            let (passkey_count, has_confirmed_totp) =
                self.count_active_mfa_factors(conn, admin_id)?;
            if has_confirmed_totp && passkey_count == 0 {
                return Err(ControlCenterError::BadRequest(
                    "Cannot overwrite your sole confirmed TOTP authenticator; register a passkey first before rotating TOTP"
                        .to_string(),
                ));
            }

            let written = self.repo.upsert_totp_preserving_mfa(conn, &totp)?;
            if !written {
                return Err(ControlCenterError::BadRequest(
                    "Cannot overwrite your sole confirmed TOTP authenticator; register a passkey first before rotating TOTP"
                        .to_string(),
                ));
            }

            Ok(())
        })?;

        Ok(enroll_res)
    }

    /// Confirms and activates enrolled TOTP configuration by verifying the first code atomically (AUD-H2).
    pub fn verify_and_confirm_totp(
        &self,
        conn: &Connection,
        admin_id: &str,
        code: &str,
        client_ip: Option<&str>,
    ) -> Result<(), ControlCenterError> {
        let master_key = crate::control_center::totp::resolve_totp_encryption_key()
            .map_err(ControlCenterError::Internal)?;

        Self::with_immediate_tx(conn, || {
            let totp = match self.repo.get_totp_by_admin_id(conn, admin_id)? {
                Some(t) => t,
                None => {
                    return Err(ControlCenterError::BadRequest(
                        "No pending TOTP enrollment found for administrator".to_string(),
                    ))
                }
            };

            if totp.is_revoked {
                return Err(ControlCenterError::BadRequest(
                    "Revoked TOTP credential cannot be reactivated; enroll a new TOTP secret first"
                        .to_string(),
                ));
            }

            if totp.is_confirmed {
                return Err(ControlCenterError::BadRequest(
                    "TOTP enrollment is already confirmed; enroll a new TOTP secret to rotate it"
                        .to_string(),
                ));
            }

            let secret_base32 = crate::control_center::totp::decrypt_totp_secret_at_rest(
                &totp.secret_encrypted,
                &master_key,
            )
            .map_err(ControlCenterError::Internal)?;

            let now_secs = crate::control_center::totp::now_epoch_secs();
            let (is_valid, timestep) = crate::control_center::totp::verify_totp_code(
                &secret_base32,
                code,
                now_secs,
                totp.last_used_timestep,
                1,
            )
            .map_err(ControlCenterError::BadRequest)?;

            if !is_valid {
                return Err(ControlCenterError::BadRequest(
                    "Invalid TOTP confirmation code".to_string(),
                ));
            }

            let now = crypto::now_iso();
            let confirmed = self.repo.confirm_totp_and_advance_timestep(
                conn,
                admin_id,
                &totp.secret_encrypted,
                timestep,
                true,
                &now,
            )?;
            if !confirmed {
                return Err(ControlCenterError::BadRequest(
                    "Invalid or already used TOTP confirmation code".to_string(),
                ));
            }

            self.record_audit(
                conn,
                "PLATFORM",
                Some(admin_id),
                "ADMIN_TOTP_ENROLLED",
                "PLATFORM_TOTP",
                Some(&totp.id),
                Some("TOTP two-factor authentication successfully confirmed and activated"),
                client_ip,
            );

            Ok(())
        })
    }

    /// Stage B (TOTP): Completes two-stage authentication using a valid password-authenticated
    /// `PRE_AUTH_LOGIN` challenge token and a valid non-replayed RFC 6238 TOTP code.
    ///
    /// Executes pre-auth validation, OTP verification, single-use challenge consumption,
    /// conditional monotonic timestep update, and session creation atomically inside a
    /// `BEGIN IMMEDIATE` transaction (AUD-H2).
    pub fn totp_login(
        &self,
        conn: &Connection,
        input: TotpLoginInput,
        client_ip: Option<&str>,
    ) -> Result<PlatformAdminLoginResponse, ControlCenterError> {
        let rl_key = format!("totp:{}", client_ip.unwrap_or("unknown"));
        self.check_rate_limit(conn, &rl_key)?;

        let preauth_raw = match input.preauth_token.as_deref() {
            Some(t) if !t.trim().is_empty() => t.trim(),
            _ => {
                self.record_auth_failure(conn, &rl_key)?;
                return Err(ControlCenterError::Unauthorized(
                    "Valid password-authenticated pre-authentication token is required for TOTP verification"
                        .to_string(),
                ));
            }
        };

        let master_key = crate::control_center::totp::resolve_totp_encryption_key()
            .map_err(ControlCenterError::Internal)?;

        let mut failed_totp_audit: Option<(String, String)> = None;

        let tx_res = Self::with_immediate_tx(conn, || {
            let (_challenge, preauth_hash, admin) =
                self.validate_preauth_challenge(conn, preauth_raw)?;

            let totp = match self.repo.get_totp_by_admin_id(conn, &admin.id)? {
                Some(t) if t.is_confirmed && !t.is_revoked => t,
                _ => {
                    return Err(ControlCenterError::Unauthorized(
                        "TOTP two-factor authentication is not configured for this account"
                            .to_string(),
                    ));
                }
            };

            let secret_base32 = crate::control_center::totp::decrypt_totp_secret_at_rest(
                &totp.secret_encrypted,
                &master_key,
            )
            .map_err(ControlCenterError::Internal)?;

            let now_secs = crate::control_center::totp::now_epoch_secs();
            let (is_valid, timestep) = crate::control_center::totp::verify_totp_code(
                &secret_base32,
                &input.code,
                now_secs,
                totp.last_used_timestep,
                1,
            )
            .map_err(ControlCenterError::BadRequest)?;

            if !is_valid {
                failed_totp_audit = Some((admin.id.clone(), totp.id.clone()));
                return Err(ControlCenterError::Unauthorized(
                    "Invalid or expired TOTP code".to_string(),
                ));
            }

            // Atomically consume single-use pre-authentication challenge BEFORE issuing session
            let preauth_consumed = self.repo.consume_auth_challenge(conn, &preauth_hash)?;
            if !preauth_consumed {
                return Err(ControlCenterError::Unauthorized(
                    "Pre-authentication challenge has already been consumed".to_string(),
                ));
            }

            // Atomically advance last_used_timestep with strict monotonicity (`last_used_timestep < ?1`)
            let now = crypto::now_iso();
            let timestep_updated = self.repo.update_totp_last_used_timestep(
                conn,
                &admin.id,
                timestep,
                &now,
            )?;
            if !timestep_updated {
                failed_totp_audit = Some((admin.id.clone(), totp.id.clone()));
                return Err(ControlCenterError::Unauthorized(
                    "Invalid or expired TOTP code".to_string(),
                ));
            }

            self.reset_rate_limit(conn, &rl_key)?;

            self.issue_admin_session(
                conn,
                admin,
                "ADMIN_TOTP_LOGIN_SUCCESS",
                "Administrator authenticated successfully via password + TOTP MFA",
                client_ip,
            )
        });

        match tx_res {
            Ok(resp) => Ok(resp),
            Err(e) => {
                if !matches!(
                    e,
                    ControlCenterError::AdminSuspended(_) | ControlCenterError::BadRequest(_)
                ) {
                    self.record_auth_failure(conn, &rl_key)?;
                }
                if let Some((audit_admin_id, audit_totp_id)) = failed_totp_audit {
                    self.record_audit(
                        conn,
                        "PLATFORM",
                        Some(&audit_admin_id),
                        "ADMIN_TOTP_AUTH_FAILURE",
                        "PLATFORM_TOTP",
                        Some(&audit_totp_id),
                        Some("Invalid or replayed TOTP verification code"),
                        client_ip,
                    );
                }
                Err(e)
            }
        }
    }

    /// Verifies emergency recovery code and issues a restricted recovery token (15-min TTL).
    pub fn initiate_recovery(
        &self,
        conn: &Connection,
        input: RecoveryVerifyInput,
        client_ip: Option<&str>,
    ) -> Result<RecoveryVerifyResponse, ControlCenterError> {
        let username = input.username.trim().to_lowercase();
        let rl_key = format!("recovery:{}", username);
        self.check_rate_limit(conn, &rl_key)?;

        let admin = match self.repo.get_platform_admin_by_username(conn, &username)? {
            Some(a) => a,
            None => {
                self.record_auth_failure(conn, &rl_key)?;
                return Err(ControlCenterError::Unauthorized(
                    "Invalid emergency recovery code".to_string(),
                ));
            }
        };

        if admin.status != PlatformAdminStatus::Active {
            return Err(ControlCenterError::AdminSuspended(
                "Administrator account is suspended".to_string(),
            ));
        }

        let code_hash = crypto::hash_recovery_code(&input.recovery_code);

        // Generate restricted Step 1 recovery token (256-bit OsRng) and store ONLY its SHA-256 hash at rest (AUD-H3)
        let recovery_token = format!(
            "tok_recov_{}",
            hex::encode({
                let mut b = [0u8; 32];
                argon2::password_hash::rand_core::OsRng.fill_bytes(&mut b);
                b
            })
        );
        let recovery_token_hash = crypto::hash_cloud_token(&recovery_token);
        let now = crypto::now_iso();
        let expires_at = crypto::expires_at_iso(900); // 15 minutes TTL

        let challenge = PlatformAdminAuthChallenge {
            id: crypto::generate_entity_id("pachall"),
            admin_id: Some(admin.id.clone()),
            challenge_token: recovery_token_hash,
            challenge_type: "RECOVERY".to_string(),
            rp_id: "merchantos.local".to_string(),
            origin: "https://admin.merchantos.local".to_string(),
            expires_at,
            is_used: false,
            created_at: now,
        };

        let tx_res = Self::with_immediate_tx(conn, || {
            let consumed_id = match self.repo.consume_recovery_code(conn, &admin.id, &code_hash)? {
                Some(id) => id,
                None => {
                    return Err(ControlCenterError::Unauthorized(
                        "Invalid emergency recovery code".to_string(),
                    ));
                }
            };

            self.repo.create_auth_challenge(conn, &challenge)?;

            self.record_audit(
                conn,
                "PLATFORM",
                Some(&admin.id),
                "ADMIN_RECOVERY_CODE_CONSUMED",
                "PLATFORM_RECOVERY",
                Some(&consumed_id),
                Some("Emergency recovery code consumed successfully; recovery session issued"),
                client_ip,
            );

            Ok(())
        });

        match tx_res {
            Ok(()) => {
                self.reset_rate_limit(conn, &rl_key)?;
                Ok(RecoveryVerifyResponse {
                    recovery_token,
                    message: "Recovery code verified. Please set a new password to restore access."
                        .to_string(),
                })
            }
            Err(e) => {
                self.record_auth_failure(conn, &rl_key)?;
                self.record_audit(
                    conn,
                    "PLATFORM",
                    Some(&admin.id),
                    "ADMIN_RECOVERY_FAILURE",
                    "PLATFORM_RECOVERY",
                    None,
                    Some("Invalid or duplicate recovery code attempt"),
                    client_ip,
                );
                Err(e)
            }
        }
    }

    /// Step 2 of Emergency Recovery (Decision 4):
    /// Resets password, invalidates ALL existing sessions, and transitions into a restricted
    /// recovery state requiring establishment and confirmation of a new MFA factor.
    ///
    /// Security invariant (C2.1.2):
    /// - NEVER immediately issues a full administrator session or `tok_admin_*` token.
    /// - Returns a restricted, short-lived (15-min), single-use `tok_recov_mfa_*` token stored
    ///   ONLY as SHA-256 hash in `platform_admin_recovery_mfa_challenges`.
    pub fn complete_recovery(
        &self,
        conn: &Connection,
        recovery_token: &str,
        new_password: &str,
        client_ip: Option<&str>,
    ) -> Result<RecoveryCompleteResponse, ControlCenterError> {
        let rl_key = format!("recovery_complete:{}", client_ip.unwrap_or("unknown"));
        self.check_rate_limit(conn, &rl_key)?;

        // Step 1 recovery token MUST be prefixed with `tok_recov_` (not `tok_recov_mfa_`)
        // and is looked up & consumed strictly by its SHA-256 hash (AUD-H3).
        let trimmed_token = recovery_token.trim();
        if !trimmed_token.starts_with("tok_recov_") || trimmed_token.starts_with("tok_recov_mfa_") {
            self.record_auth_failure(conn, &rl_key)?;
            return Err(ControlCenterError::Unauthorized(
                "Invalid recovery token".to_string(),
            ));
        }

        let recovery_token_hash = crypto::hash_cloud_token(trimmed_token);
        let challenge = match self
            .repo
            .get_auth_challenge_by_token(conn, &recovery_token_hash)?
        {
            Some(c) => c,
            None => {
                self.record_auth_failure(conn, &rl_key)?;
                return Err(ControlCenterError::Unauthorized(
                    "Invalid recovery token".to_string(),
                ));
            }
        };

        if challenge.challenge_type != "RECOVERY"
            || challenge.is_used
            || crypto::is_expired(&challenge.expires_at)
        {
            self.record_auth_failure(conn, &rl_key)?;
            return Err(ControlCenterError::Unauthorized(
                "Expired or already used recovery token".to_string(),
            ));
        }

        let admin_id = challenge.admin_id.ok_or_else(|| {
            ControlCenterError::Unauthorized("Invalid recovery context".to_string())
        })?;

        let admin = match self.repo.get_platform_admin_by_id(conn, &admin_id)? {
            Some(a) => a,
            None => {
                return Err(ControlCenterError::Unauthorized(
                    "Administrator account not found".to_string(),
                ))
            }
        };

        if admin.status != PlatformAdminStatus::Active {
            return Err(ControlCenterError::AdminSuspended(
                "Administrator account is suspended".to_string(),
            ));
        }

        // Enforce password complexity
        Self::validate_platform_admin_password(new_password, &admin.username)?;

        // Hash new password
        let new_hash = hash_password(new_password)
            .map_err(|e| ControlCenterError::BadRequest(e.to_string()))?;

        let recovery_mfa_token = format!(
            "tok_recov_mfa_{}",
            hex::encode({
                let mut b = [0u8; 32];
                argon2::password_hash::rand_core::OsRng.fill_bytes(&mut b);
                b
            })
        );
        let token_hash = crypto::hash_cloud_token(&recovery_mfa_token);
        let ttl_secs: u64 = 900; // 15 minutes
        let now = crypto::now_iso();
        let expires_at = crypto::expires_at_iso(ttl_secs);

        let recov_mfa_challenge = PlatformAdminRecoveryMfaChallenge {
            id: crypto::generate_entity_id("parmfa"),
            admin_id: admin.id.clone(),
            challenge_token_hash: token_hash,
            expires_at,
            is_used: false,
            used_at: None,
            created_at: now.clone(),
        };

        let tx_res = Self::with_immediate_tx(conn, || {
            // 1. Atomically consume recovery token by its SHA-256 hash
            let consumed = self
                .repo
                .consume_auth_challenge(conn, &recovery_token_hash)?;
            if !consumed {
                return Err(ControlCenterError::Unauthorized(
                    "Recovery token has already been used".to_string(),
                ));
            }

            // 2. Update password hash
            self.repo.update_admin_password_hash(conn, &admin.id, &new_hash)?;

            // 3. Revoke all existing active sessions
            self.repo.revoke_all_sessions_for_admin(conn, &admin.id)?;

            // 4. Invalidate ALL outstanding auth challenges (PRE_AUTH_LOGIN, WEBAUTHN_AUTH, WEBAUTHN_REG, RECOVERY) (AUD-M1-A)
            self.repo.invalidate_auth_challenges_for_admin(conn, &admin.id)?;

            // 5. Revoke all existing passkeys (AUD-M1-A)
            self.repo.revoke_all_passkeys_for_admin(conn, &admin.id, &now)?;

            // 6. Revoke existing TOTP (AUD-M1-A)
            self.repo.revoke_totp_for_admin(conn, &admin.id, &now)?;

            // 7. Delete any stale pending TOTP row (AUD-M1-B)
            self.repo.delete_pending_totp_by_admin_id(conn, &admin.id)?;

            // 8. Invalidate any prior pending recovery MFA tokens
            let _ = self
                .repo
                .invalidate_recovery_mfa_challenges_for_admin(conn, &admin.id, &now)?;

            // 9. Issue restricted recovery MFA re-enrollment challenge (15-min TTL, hash-only at rest)
            self.repo
                .create_recovery_mfa_challenge(conn, &recov_mfa_challenge)?;

            self.record_audit(
                conn,
                "PLATFORM",
                Some(&admin.id),
                "ADMIN_PASSWORD_RESET_VIA_RECOVERY",
                "PLATFORM_ADMIN",
                Some(&admin.id),
                Some("Password reset completed via recovery; all previous sessions and auth challenges invalidated; existing MFA factors revoked; restricted MFA re-enrollment required before session issuance"),
                client_ip,
            );

            Ok(())
        });

        match tx_res {
            Ok(()) => {
                self.reset_rate_limit(conn, &rl_key)?;
                Ok(RecoveryCompleteResponse {
                    auth_status: "MFA_ENROLLMENT_REQUIRED".to_string(),
                    recovery_mfa_token,
                    expires_in_seconds: ttl_secs,
                    allowed_enrollment_methods: vec!["totp".to_string(), "webauthn".to_string()],
                    message: "Password reset complete. Enroll and confirm a new MFA factor to establish an administrator session."
                        .to_string(),
                })
            }
            Err(e) => {
                if !matches!(e, ControlCenterError::AdminSuspended(_)) {
                    self.record_auth_failure(conn, &rl_key)?;
                }
                Err(e)
            }
        }
    }

    /// Restricted Recovery MFA Step A (TOTP): Generates and stores a new unconfirmed encrypted TOTP secret
    /// atomically under a `BEGIN IMMEDIATE` transaction so a consumed recovery token can never race
    /// and clobber a newly confirmed factor (AUD-H2).
    pub fn enroll_totp_via_recovery(
        &self,
        conn: &Connection,
        recovery_mfa_token: &str,
        issuer: &str,
        client_ip: Option<&str>,
    ) -> Result<TotpEnrollResponse, ControlCenterError> {
        let rl_key = format!("recovery_mfa:{}", client_ip.unwrap_or("unknown"));
        self.check_rate_limit(conn, &rl_key)?;

        let tx_res = Self::with_immediate_tx(conn, || {
            let (challenge, token_hash, admin) =
                self.validate_recovery_mfa_challenge(conn, recovery_mfa_token)?;

            let secret_base32 = crate::control_center::totp::generate_totp_secret();
            let master_key = crate::control_center::totp::resolve_totp_encryption_key()
                .map_err(ControlCenterError::Internal)?;
            let encrypted_secret = crate::control_center::totp::encrypt_totp_secret_at_rest(
                &secret_base32,
                &master_key,
            )
            .map_err(ControlCenterError::Internal)?;

            let now = crypto::now_iso();
            let pending_id = crypto::generate_entity_id("ptotp");
            let pending = PlatformAdminPendingTotp {
                id: pending_id,
                admin_id: admin.id.clone(),
                recovery_mfa_token_hash: Some(token_hash),
                secret_encrypted: encrypted_secret,
                algorithm: "SHA1".to_string(),
                digits: 6,
                period: 30,
                created_at: now,
                expires_at: challenge.expires_at,
            };

            self.repo.upsert_pending_totp(conn, &pending)?;

            let otpauth_url = crate::control_center::totp::format_otpauth_url(
                &admin.username,
                &secret_base32,
                issuer,
            );

            self.record_audit(
                conn,
                "PLATFORM",
                Some(&admin.id),
                "ADMIN_RECOVERY_TOTP_ENROLL_STARTED",
                "PLATFORM_TOTP",
                Some(&admin.id),
                Some("Recovery TOTP re-enrollment initiated (stored in isolated pending table)"),
                client_ip,
            );

            Ok(TotpEnrollResponse {
                secret: secret_base32,
                otpauth_url,
            })
        });

        match tx_res {
            Ok(res) => Ok(res),
            Err(e) => {
                if !matches!(e, ControlCenterError::AdminSuspended(_)) {
                    self.record_auth_failure(conn, &rl_key)?;
                }
                Err(e)
            }
        }
    }

    /// Restricted Recovery MFA Step B (TOTP): Verifies the 6-digit OTP against the newly enrolled
    /// encrypted TOTP secret, atomically consumes the restricted recovery MFA token, activates TOTP
    /// with monotonic timestep enforcement, and ONLY THEN issues a full 12-hour administrator session
    /// inside a single `BEGIN IMMEDIATE` transaction (AUD-H2).
    pub fn confirm_totp_via_recovery(
        &self,
        conn: &Connection,
        recovery_mfa_token: &str,
        code: &str,
        client_ip: Option<&str>,
    ) -> Result<PlatformAdminLoginResponse, ControlCenterError> {
        let rl_key = format!("recovery_mfa:{}", client_ip.unwrap_or("unknown"));
        self.check_rate_limit(conn, &rl_key)?;

        let master_key = crate::control_center::totp::resolve_totp_encryption_key()
            .map_err(ControlCenterError::Internal)?;

        let tx_res = Self::with_immediate_tx(conn, || {
            let (_challenge, token_hash, admin) =
                self.validate_recovery_mfa_challenge(conn, recovery_mfa_token)?;

            let pending = match self.repo.get_pending_totp_by_admin_id(conn, &admin.id)? {
                Some(p) => p,
                None => {
                    return Err(ControlCenterError::BadRequest(
                        "No pending recovery TOTP enrollment found; initiate recovery TOTP enrollment first"
                            .to_string(),
                    ));
                }
            };

            if crypto::is_expired(&pending.expires_at) {
                return Err(ControlCenterError::Unauthorized(
                    "Pending recovery TOTP enrollment has expired".to_string(),
                ));
            }

            if pending.recovery_mfa_token_hash.as_deref() != Some(&token_hash) {
                return Err(ControlCenterError::Unauthorized(
                    "Pending recovery TOTP enrollment does not match the active recovery session".to_string(),
                ));
            }

            let secret_base32 = crate::control_center::totp::decrypt_totp_secret_at_rest(
                &pending.secret_encrypted,
                &master_key,
            )
            .map_err(ControlCenterError::Internal)?;

            let now_secs = crate::control_center::totp::now_epoch_secs();
            let (is_valid, timestep) = crate::control_center::totp::verify_totp_code(
                &secret_base32,
                code,
                now_secs,
                0,
                1,
            )
            .map_err(ControlCenterError::BadRequest)?;

            if !is_valid {
                return Err(ControlCenterError::Unauthorized(
                    "Invalid TOTP confirmation code".to_string(),
                ));
            }

            let now = crypto::now_iso();
            let consumed = self
                .repo
                .consume_recovery_mfa_challenge(conn, &token_hash, &now)?;
            if !consumed {
                return Err(ControlCenterError::Unauthorized(
                    "Recovery MFA enrollment token has already been used".to_string(),
                ));
            }

            let totp_id = crypto::generate_entity_id("totp");
            let activated = self.repo.activate_pending_totp(
                conn,
                &totp_id,
                &admin.id,
                &pending.secret_encrypted,
                &pending.algorithm,
                pending.digits,
                pending.period,
                timestep,
                &now,
            )?;
            if !activated {
                return Err(ControlCenterError::Internal(
                    "Failed to activate pending recovery TOTP credential".to_string(),
                ));
            }

            self.repo.delete_pending_totp_by_admin_id(conn, &admin.id)?;

            self.reset_rate_limit(conn, &rl_key)?;

            self.issue_admin_session(
                conn,
                admin,
                "ADMIN_RECOVERY_MFA_CONFIRMED",
                "Administrator session issued after confirmed recovery TOTP re-enrollment",
                client_ip,
            )
        });

        match tx_res {
            Ok(resp) => Ok(resp),
            Err(e) => {
                if !matches!(e, ControlCenterError::AdminSuspended(_)) {
                    self.record_auth_failure(conn, &rl_key)?;
                }
                Err(e)
            }
        }
    }

    /// Restricted Recovery MFA Step A (WebAuthn): Generates a WebAuthn registration challenge
    /// strictly bound to the recovery MFA token's administrator identity.
    pub fn generate_webauthn_register_challenge_via_recovery(
        &self,
        conn: &Connection,
        recovery_mfa_token: &str,
        rp_id: &str,
        origin: &str,
        client_ip: Option<&str>,
    ) -> Result<WebauthnRegisterChallengeResponse, ControlCenterError> {
        let rl_key = format!("recovery_mfa:{}", client_ip.unwrap_or("unknown"));
        self.check_rate_limit(conn, &rl_key)?;

        let (_challenge, _token_hash, admin) =
            match self.validate_recovery_mfa_challenge(conn, recovery_mfa_token) {
                Ok(v) => v,
                Err(e) => {
                    if !matches!(e, ControlCenterError::AdminSuspended(_)) {
                        self.record_auth_failure(conn, &rl_key)?;
                    }
                    return Err(e);
                }
            };

        self.generate_webauthn_register_challenge(conn, &admin.id, rp_id, origin)
    }

    /// Restricted Recovery MFA Step B (WebAuthn): Atomically validates and consumes the recovery
    /// MFA token and WebAuthn registration challenge, verifies attestation, inserts the new
    /// passkey, and issues a full session inside a SINGLE `BEGIN IMMEDIATE` transaction (AUD-H2).
    ///
    /// If any step fails (including recovery challenge consumption, attestation, duplicate
    /// credential, or session insertion), the entire transaction rolls back — leaving zero
    /// orphaned passkeys, zero partially consumed recovery tokens, and zero sessions.
    pub fn verify_webauthn_register_via_recovery(
        &self,
        conn: &Connection,
        input: RecoveryWebauthnRegisterVerifyInput,
        rp_id: &str,
        allowed_origins: &[String],
        client_ip: Option<&str>,
    ) -> Result<PlatformAdminLoginResponse, ControlCenterError> {
        let rl_key = format!("recovery_mfa:{}", client_ip.unwrap_or("unknown"));
        self.check_rate_limit(conn, &rl_key)?;

        let reg_input = WebauthnRegisterVerifyInput {
            challenge: input.challenge,
            credential_id: input.credential_id,
            client_data_json: input.client_data_json,
            attestation_object: input.attestation_object,
            public_key: input.public_key,
            algorithm: input.algorithm,
            device_name: input.device_name,
        };

        let tx_res = Self::with_immediate_tx(conn, || {
            // 1. Validate recovery MFA challenge under write lock
            let (_challenge, token_hash, admin) =
                self.validate_recovery_mfa_challenge(conn, &input.recovery_mfa_token)?;

            // 2. Atomically consume recovery MFA challenge BEFORE persisting any passkey
            let now = crypto::now_iso();
            let recov_consumed = self
                .repo
                .consume_recovery_mfa_challenge(conn, &token_hash, &now)?;
            if !recov_consumed {
                return Err(ControlCenterError::Unauthorized(
                    "Recovery MFA enrollment token has already been used".to_string(),
                ));
            }

            // 3. Validate and atomically consume scoped WEBAUTHN_REG challenge
            self.validate_and_consume_webauthn_reg_challenge_in_tx(
                conn,
                &admin.id,
                &reg_input.challenge,
                rp_id,
            )?;

            // 4. Verify clientDataJSON, origin-RP consistency, and CBOR attestationObject
            let verified =
                Self::validate_webauthn_register_payload(&reg_input, rp_id, allowed_origins)?;

            // 5. Insert verified passkey inside the same atomic transaction
            self.insert_verified_passkey_in_tx(
                conn,
                &admin.id,
                verified,
                reg_input.device_name,
                client_ip,
            )?;

            // 5b. Clean up any superseded pending recovery TOTP enrollment (AUD-M1 cleanup)
            self.repo.delete_pending_totp_by_admin_id(conn, &admin.id)?;

            // 6. Reset rate limit and issue full session atomically
            self.reset_rate_limit(conn, &rl_key)?;

            self.issue_admin_session(
                conn,
                admin,
                "ADMIN_RECOVERY_MFA_CONFIRMED",
                "Administrator session issued after confirmed recovery WebAuthn passkey enrollment",
                client_ip,
            )
        });

        match tx_res {
            Ok(resp) => Ok(resp),
            Err(e) => {
                if !matches!(e, ControlCenterError::AdminSuspended(_)) {
                    self.record_auth_failure(conn, &rl_key)?;
                }
                Err(e)
            }
        }
    }

    /// Lists registered authenticators (passkeys, TOTP, and remaining recovery codes) for the administrator.
    pub fn list_authenticators(
        &self,
        conn: &Connection,
        admin_id: &str,
    ) -> Result<PlatformAdminAuthenticatorsResponse, ControlCenterError> {
        let passkeys = self.repo.list_active_passkeys_by_admin_id(conn, admin_id)?;
        let passkey_dtos: Vec<PlatformAdminAuthenticatorDto> = passkeys
            .into_iter()
            .map(|p| PlatformAdminAuthenticatorDto {
                id: p.id,
                auth_type: "passkey".to_string(),
                name: p.device_name,
                algorithm: Some(p.algorithm),
                created_at: p.created_at,
                last_used_at: p.last_used_at,
            })
            .collect();

        let totp = self.repo.get_totp_by_admin_id(conn, admin_id)?;
        let (totp_enabled, totp_confirmed, totp_updated_at) = match totp {
            Some(t) if !t.is_revoked => (true, t.is_confirmed, Some(t.updated_at)),
            _ => (false, false, None),
        };

        let remaining_codes = self.repo.count_available_recovery_codes(conn, admin_id)?;

        Ok(PlatformAdminAuthenticatorsResponse {
            passkeys: passkey_dtos,
            totp_enabled,
            totp_confirmed,
            totp_updated_at,
            remaining_recovery_codes: remaining_codes,
        })
    }

    /// Deletes an authenticator (passkey or TOTP) atomically inside a `BEGIN IMMEDIATE` transaction
    /// with SQL-level conditional delete predicates and affected-row checks (AUD-H2).
    ///
    /// Decision 5 server-side invariant:
    /// Strictly blocks deleting the administrator's final active confirmed MFA factor, even under
    /// concurrent deletion requests across independent SQLite connections.
    pub fn delete_authenticator(
        &self,
        conn: &Connection,
        admin_id: &str,
        authenticator_id: &str,
        client_ip: Option<&str>,
    ) -> Result<(), ControlCenterError> {
        Self::with_immediate_tx(conn, || {
            let (passkey_count, has_confirmed_totp) =
                self.count_active_mfa_factors(conn, admin_id)?;

            if authenticator_id == "totp" {
                let existing_totp = self.repo.get_totp_by_admin_id(conn, admin_id)?;
                if existing_totp.is_none() {
                    return Err(ControlCenterError::NotFound(
                        "TOTP authenticator not found".to_string(),
                    ));
                }
                if has_confirmed_totp && passkey_count == 0 {
                    return Err(ControlCenterError::BadRequest(
                        "Cannot delete the final active MFA factor; register and confirm a replacement MFA factor first"
                            .to_string(),
                    ));
                }
                let deleted = self.repo.delete_totp_preserving_mfa(conn, admin_id)?;
                if !deleted {
                    return Err(ControlCenterError::BadRequest(
                        "Cannot delete the final active MFA factor; register and confirm a replacement MFA factor first"
                            .to_string(),
                    ));
                }
                self.record_audit(
                    conn,
                    "PLATFORM",
                    Some(admin_id),
                    "ADMIN_TOTP_REMOVED",
                    "PLATFORM_TOTP",
                    None,
                    Some("TOTP authenticator removed"),
                    client_ip,
                );
                return Ok(());
            }

            let passkey = match self.repo.get_passkey_by_id(conn, authenticator_id)? {
                Some(p) => p,
                None => {
                    return Err(ControlCenterError::BadRequest(
                        "Passkey authenticator not found".to_string(),
                    ))
                }
            };

            if passkey.admin_id != admin_id {
                return Err(ControlCenterError::Unauthorized(
                    "Passkey does not belong to administrator".to_string(),
                ));
            }

            let remaining_active_factors =
                passkey_count.saturating_sub(1) + if has_confirmed_totp { 1 } else { 0 };
            if remaining_active_factors == 0 {
                return Err(ControlCenterError::BadRequest(
                    "Cannot delete the final active MFA factor; register and confirm a replacement MFA factor first"
                        .to_string(),
                ));
            }

            let deleted = self
                .repo
                .delete_passkey_preserving_mfa(conn, authenticator_id, admin_id)?;
            if !deleted {
                return Err(ControlCenterError::BadRequest(
                    "Cannot delete the final active MFA factor; register and confirm a replacement MFA factor first"
                        .to_string(),
                ));
            }

            self.record_audit(
                conn,
                "PLATFORM",
                Some(admin_id),
                "ADMIN_PASSKEY_DELETED",
                "PLATFORM_PASSKEY",
                Some(authenticator_id),
                Some("Passkey authenticator deleted"),
                client_ip,
            );

            Ok(())
        })
    }

    /// Revokes a specific administrator session by its ID.
    /// Strictly verifies that the session belongs to `admin_id` and is currently ACTIVE.
    /// Executes revocation and audit logging atomically inside a `BEGIN IMMEDIATE` transaction.
    pub fn revoke_session_by_id(
        &self,
        conn: &Connection,
        admin_id: &str,
        session_id: &str,
        client_ip: Option<&str>,
    ) -> Result<(), ControlCenterError> {
        let now = crypto::now_iso();
        Self::with_immediate_tx(conn, || {
            let revoked = self
                .repo
                .revoke_admin_session(conn, session_id, admin_id, &now, &now)?;

            if !revoked {
                return Err(ControlCenterError::NotFound(
                    "Session not found".to_string(),
                ));
            }

            self.record_audit_fallible(
                conn,
                "PLATFORM",
                Some(admin_id),
                "ADMIN_SESSION_REVOKED",
                "PLATFORM_SESSION",
                Some(session_id),
                Some("Platform admin session revoked by operator"),
                client_ip,
            )?;

            Ok(())
        })
    }

    // ============================================================================================
    // 3. CONTROL CENTER DASHBOARD & METRICS
    // ============================================================================================

    pub fn get_dashboard(
        &self,
        conn: &Connection,
        _ctx: &PlatformAdminSessionContext,
    ) -> Result<ControlCenterDashboardDto, ControlCenterError> {
        self.repo.get_dashboard_metrics(conn)
    }

    // ============================================================================================
    // 4. MERCHANT DIRECTORY
    // ============================================================================================

    pub fn list_merchants(
        &self,
        conn: &Connection,
        _ctx: &PlatformAdminSessionContext,
        query: &MerchantDirectoryQueryInput,
    ) -> Result<MerchantDirectoryResponse, ControlCenterError> {
        self.repo.query_merchant_directory(conn, query)
    }

    // ============================================================================================
    // 5. MERCHANT DETAIL
    // ============================================================================================

    pub fn get_merchant_detail(
        &self,
        conn: &Connection,
        _ctx: &PlatformAdminSessionContext,
        merchant_account_id: &str,
    ) -> Result<MerchantDetailDto, ControlCenterError> {
        let detail = self
            .repo
            .get_merchant_detail(conn, merchant_account_id)?
            .ok_or_else(|| {
                ControlCenterError::NotFound(format!(
                    "Merchant account {} not found",
                    merchant_account_id
                ))
            })?;
        Ok(detail)
    }

    // ============================================================================================
    // 6. ACCOUNT STATUS MANAGEMENT (SUSPEND / REACTIVATE)
    // ============================================================================================

    pub fn update_merchant_account_status(
        &self,
        conn: &Connection,
        ctx: &PlatformAdminSessionContext,
        merchant_account_id: &str,
        input: UpdateMerchantAccountStatusInput,
        client_ip: Option<&str>,
    ) -> Result<CloudMerchantAccount, ControlCenterError> {
        // Enforce role authorization
        if !ctx.admin.role.can_modify_account_status() {
            self.record_audit(
                conn,
                merchant_account_id,
                Some(&ctx.admin.id),
                "AUTHORIZATION_DENIED",
                "MERCHANT_ACCOUNT",
                Some(merchant_account_id),
                Some("Platform support role attempted to modify account status"),
                client_ip,
            );
            return Err(ControlCenterError::Forbidden(
                "Only PLATFORM_ADMIN role is authorized to alter account status".to_string(),
            ));
        }

        let acct = self
            .cloud_repo
            .get_merchant_account_by_id(conn, merchant_account_id)?
            .ok_or_else(|| {
                ControlCenterError::NotFound(format!(
                    "Merchant account {} not found",
                    merchant_account_id
                ))
            })?;

        let new_status_str = input.status.trim().to_uppercase();
        let new_status = match new_status_str.as_str() {
            "ACTIVE" => CloudMerchantAccountStatus::Active,
            "SUSPENDED" => CloudMerchantAccountStatus::Suspended,
            "CLOSED" => CloudMerchantAccountStatus::Closed,
            _ => {
                return Err(ControlCenterError::BadRequest(format!(
                    "Invalid target status: {}",
                    input.status
                )))
            }
        };

        // Disallow casual reactivation from CLOSED state
        if acct.status == CloudMerchantAccountStatus::Closed
            && new_status != CloudMerchantAccountStatus::Closed
        {
            return Err(ControlCenterError::InvalidStateTransition(
                "Closed accounts cannot be reactivated".to_string(),
            ));
        }

        if acct.status == new_status {
            return Ok(acct);
        }

        let now = crypto::now_iso();
        self.cloud_repo.update_merchant_account_status(
            conn,
            merchant_account_id,
            new_status,
            &now,
        )?;

        let action_name = match new_status {
            CloudMerchantAccountStatus::Active => "ACCOUNT_REACTIVATED",
            CloudMerchantAccountStatus::Suspended => "ACCOUNT_SUSPENDED",
            CloudMerchantAccountStatus::Closed => "ACCOUNT_CLOSED",
        };

        let details = format!(
            "Account status changed from {} to {}. Reason: {}",
            acct.status.as_str(),
            new_status.as_str(),
            input.reason.as_deref().unwrap_or("Administrative action")
        );

        self.record_audit(
            conn,
            merchant_account_id,
            Some(&ctx.admin.id),
            action_name,
            "MERCHANT_ACCOUNT",
            Some(merchant_account_id),
            Some(&details),
            client_ip,
        );

        let updated_acct = self
            .cloud_repo
            .get_merchant_account_by_id(conn, merchant_account_id)?
            .ok_or_else(|| {
                ControlCenterError::NotFound(format!(
                    "Merchant account {} not found",
                    merchant_account_id
                ))
            })?;

        Ok(updated_acct)
    }

    // ============================================================================================
    // 6B. MERCHANT PROVISIONING
    // ============================================================================================

    /// Provisions a new merchant account, its primary business entity, and initial owner record
    /// within a single atomic SQLite transaction. Requires PLATFORM_ADMIN role.
    pub fn provision_merchant_account(
        &self,
        conn: &Connection,
        ctx: &PlatformAdminSessionContext,
        input: ProvisionMerchantAccountInput,
        client_ip: Option<&str>,
    ) -> Result<ProvisionMerchantAccountResponse, ControlCenterError> {
        // 1. Authorize caller role: PLATFORM_ADMIN required, PLATFORM_SUPPORT rejected
        if !ctx.admin.role.can_provision_merchants() {
            self.record_audit(
                conn,
                "PLATFORM",
                Some(&ctx.admin.id),
                "AUTHORIZATION_DENIED",
                "MERCHANT_ACCOUNT",
                None,
                Some("Platform support role attempted to provision a merchant account"),
                client_ip,
            );
            return Err(ControlCenterError::Forbidden(
                "Only PLATFORM_ADMIN role is authorized to provision merchant accounts".to_string(),
            ));
        }

        // 2. Validate input fields
        let merchant_name = Self::validate_name(&input.merchant_name, "Merchant name")?;
        let business_name = match &input.business_name {
            Some(b) => Self::validate_name(b, "Business name")?,
            None => merchant_name.clone(),
        };

        let merchant_id = match &input.merchant_account_id {
            Some(id) => Self::validate_identifier(id, "Merchant account ID", &['_', '-'])?,
            None => crypto::generate_entity_id("cma"),
        };

        let business_id = match &input.business_id {
            Some(id) => Self::validate_identifier(id, "Business ID", &['_', '-'])?,
            None => crypto::generate_entity_id("cbiz"),
        };

        let owner_user_id = match &input.owner_user_id {
            Some(id) => Self::validate_identifier(id, "Owner user ID", &['_', '-', '.', '@'])?,
            None => crypto::generate_entity_id("usr"),
        };

        // 3. Pre-flight existence check before locking (fast fail)
        if self
            .cloud_repo
            .get_merchant_account_by_id(conn, &merchant_id)?
            .is_some()
        {
            return Err(ControlCenterError::Conflict(format!(
                "Merchant account '{}' already exists",
                merchant_id
            )));
        }

        if self
            .cloud_repo
            .get_business_by_id(conn, &business_id)?
            .is_some()
        {
            return Err(ControlCenterError::Conflict(format!(
                "Business '{}' already exists",
                business_id
            )));
        }

        // 4. Construct entity records
        let now = crypto::now_iso();
        let merchant = CloudMerchantAccount {
            id: merchant_id.clone(),
            name: Some(merchant_name),
            status: CloudMerchantAccountStatus::Active,
            created_at: now.clone(),
            updated_at: now.clone(),
        };

        let business = CloudBusiness {
            id: business_id.clone(),
            merchant_account_id: merchant_id.clone(),
            name: business_name,
            status: CloudBusinessStatus::Active,
            created_at: now.clone(),
            updated_at: now.clone(),
        };

        let owner_bu_id = crypto::generate_entity_id("cbu");
        let owner_pwd_hash = match &input.owner_password {
            Some(pwd) if !pwd.trim().is_empty() => {
                Some(crate::auth::password::hash_password(pwd.trim()).map_err(|e| {
                    ControlCenterError::BadRequest(format!("Password validation failed: {}", e))
                })?)
            }
            _ => None,
        };

        let owner = CloudBusinessUser {
            id: owner_bu_id,
            merchant_account_id: merchant_id.clone(),
            business_id: business_id.clone(),
            user_id: owner_user_id.clone(),
            role: CloudUserRole::Owner,
            status: CloudBusinessUserStatus::Active,
            created_at: now.clone(),
            updated_at: now.clone(),
            password_hash: owner_pwd_hash,
            failed_auth_attempts: 0,
            locked_until: None,
        };

        let audit_log = CloudAuditLog {
            id: crypto::generate_entity_id("caud"),
            merchant_account_id: merchant_id.clone(),
            actor_user_id: Some(ctx.admin.id.clone()),
            device_id: None,
            action: "MERCHANT_PROVISIONED".to_string(),
            entity_type: "MERCHANT_ACCOUNT".to_string(),
            entity_id: Some(merchant_id.clone()),
            details: Some(format!(
                "Provisioned merchant account '{}' with primary business '{}' and owner '{}'",
                merchant.id, business.id, owner.user_id
            )),
            ip_address: client_ip.map(|s| s.to_string()),
            created_at: now.clone(),
        };

        let has_bootstrap_table =
            crate::db::migration::table_exists(conn, "cloud_bootstrap_challenges").unwrap_or(false);

        let (bootstrap_token, bootstrap_challenge) = if has_bootstrap_table {
            let token = crypto::generate_bootstrap_token();
            let salt = crypto::generate_salt();
            let token_hash = crypto::hash_bootstrap_token(&token, &salt);
            let challenge_id = crypto::generate_entity_id("cbtc");
            let expires_at = crypto::expires_at_iso(86400); // 24 hours default expiry

            let challenge = CloudBootstrapChallenge {
                id: challenge_id,
                merchant_account_id: merchant_id.clone(),
                business_id: business_id.clone(),
                owner_user_id: owner_user_id.clone(),
                token_hash,
                salt,
                status: CloudBootstrapChallengeStatus::Pending,
                expires_at,
                consumed_at: None,
                consumed_device_id: None,
                created_at: now.clone(),
                updated_at: now.clone(),
            };
            (Some(token), Some(challenge))
        } else {
            (None, None)
        };

        // 5. Execute atomic database transaction
        self.repo.provision_merchant_with_bootstrap_atomic(
            conn,
            &merchant,
            &business,
            &owner,
            &audit_log,
            bootstrap_challenge.as_ref(),
        )?;

        Ok(ProvisionMerchantAccountResponse {
            merchant_account: merchant,
            business,
            owner,
            bootstrap_token,
            bootstrap_challenge,
        })
    }

    /// Issues a new bootstrap authorization challenge for a merchant's owner.
    /// Strictly requires PLATFORM_ADMIN role (PLATFORM_SUPPORT is rejected).
    /// Bound to the target merchant account, primary business, and owner user ID.
    /// Automatically revokes any previously pending bootstrap challenge for this merchant.
    pub fn issue_bootstrap_authorization(
        &self,
        conn: &Connection,
        ctx: &PlatformAdminSessionContext,
        merchant_account_id: &str,
        duration_seconds: Option<u64>,
        client_ip: Option<&str>,
    ) -> Result<IssueBootstrapChallengeResponse, ControlCenterError> {
        // 1. Authorize caller role: PLATFORM_ADMIN required, PLATFORM_SUPPORT rejected
        if !ctx.admin.role.can_provision_merchants() {
            self.record_audit(
                conn,
                "PLATFORM",
                Some(&ctx.admin.id),
                "AUTHORIZATION_DENIED",
                "MERCHANT_ACCOUNT",
                Some(merchant_account_id),
                Some("Platform support role attempted to issue bootstrap authorization"),
                client_ip,
            );
            return Err(ControlCenterError::Forbidden(
                "Only PLATFORM_ADMIN role is authorized to issue bootstrap authorizations"
                    .to_string(),
            ));
        }

        // 2. Validate merchant account existence and status
        let merchant = self
            .cloud_repo
            .get_merchant_account_by_id(conn, merchant_account_id)?
            .ok_or_else(|| {
                ControlCenterError::NotFound(format!(
                    "Merchant account '{}' not found",
                    merchant_account_id
                ))
            })?;

        if merchant.status != CloudMerchantAccountStatus::Active {
            return Err(ControlCenterError::BadRequest(
                "Cannot issue bootstrap authorization for inactive merchant account".to_string(),
            ));
        }

        // 3. Find primary business
        let businesses = self
            .cloud_repo
            .get_businesses_by_merchant(conn, merchant_account_id)?;
        let business = businesses
            .into_iter()
            .find(|b| b.status == CloudBusinessStatus::Active)
            .ok_or_else(|| {
                ControlCenterError::NotFound(format!(
                    "No active primary business found for merchant '{}'",
                    merchant_account_id
                ))
            })?;

        // 4. Find owner user
        let users = self
            .cloud_repo
            .get_business_users_by_merchant(conn, merchant_account_id)?;
        let owner = users
            .into_iter()
            .find(|u| u.role.is_owner() && u.status == CloudBusinessUserStatus::Active)
            .ok_or_else(|| {
                ControlCenterError::NotFound(format!(
                    "No active owner user found for merchant '{}'",
                    merchant_account_id
                ))
            })?;

        // 5. Generate secure 256-bit token & challenge
        let token = crypto::generate_bootstrap_token();
        let salt = crypto::generate_salt();
        let token_hash = crypto::hash_bootstrap_token(&token, &salt);
        let challenge_id = crypto::generate_entity_id("cbtc");
        let now = crypto::now_iso();
        let duration = duration_seconds.unwrap_or(86400).clamp(60, 604800);
        let expires_at = crypto::expires_at_iso(duration);

        let challenge = CloudBootstrapChallenge {
            id: challenge_id,
            merchant_account_id: merchant_account_id.to_string(),
            business_id: business.id.clone(),
            owner_user_id: owner.user_id.clone(),
            token_hash,
            salt,
            status: CloudBootstrapChallengeStatus::Pending,
            expires_at,
            consumed_at: None,
            consumed_device_id: None,
            created_at: now.clone(),
            updated_at: now.clone(),
        };

        // 6. In a transaction, revoke any existing pending challenge and insert the new one
        conn.execute("BEGIN IMMEDIATE", [])?;
        let res = (|| -> Result<(), ControlCenterError> {
            conn.execute(
                "UPDATE cloud_bootstrap_challenges
                 SET status = 'REVOKED', updated_at = ?1
                 WHERE merchant_account_id = ?2 AND status = 'PENDING'",
                rusqlite::params![now, merchant_account_id],
            )?;

            self.cloud_repo
                .create_bootstrap_challenge(conn, &challenge)?;

            let audit_log = CloudAuditLog {
                id: crypto::generate_entity_id("caud"),
                merchant_account_id: merchant_account_id.to_string(),
                actor_user_id: Some(ctx.admin.id.clone()),
                device_id: None,
                action: "BOOTSTRAP_CHALLENGE_ISSUED".to_string(),
                entity_type: "BOOTSTRAP_CHALLENGE".to_string(),
                entity_id: Some(challenge.id.clone()),
                details: Some(format!(
                    "Issued bootstrap challenge for merchant '{}', business '{}', owner '{}'",
                    merchant_account_id, business.id, owner.user_id
                )),
                ip_address: client_ip.map(|s| s.to_string()),
                created_at: now,
            };
            self.cloud_repo.insert_audit_log(conn, &audit_log)?;

            Ok(())
        })();

        match res {
            Ok(()) => {
                if let Err(e) = conn.execute("COMMIT", []) {
                    let _ = conn.execute("ROLLBACK", []);
                    return Err(ControlCenterError::DatabaseError(format!(
                        "Failed to commit bootstrap challenge issuance: {}",
                        e
                    )));
                }
            }
            Err(e) => {
                let _ = conn.execute("ROLLBACK", []);
                return Err(e);
            }
        }

        Ok(IssueBootstrapChallengeResponse {
            challenge,
            bootstrap_token: token,
        })
    }

    // ============================================================================================
    // 7. PLATFORM AUDIT QUERIES
    // ============================================================================================

    /// Allows an authenticated platform administrator to enroll credentials for an unenrolled merchant user.
    /// Restricted to first-time enrollment only (target user must have NULL or empty password_hash).
    pub fn enroll_merchant_user_credential(
        &self,
        conn: &Connection,
        ctx: &PlatformAdminSessionContext,
        merchant_account_id: &str,
        user_id: &str,
        password: &str,
    ) -> Result<EnrollUserCredentialResponse, ControlCenterError> {
        let trimmed = password.trim();
        if trimmed.len() < 8 {
            return Err(ControlCenterError::BadRequest(
                "Password must be at least 8 characters".to_string(),
            ));
        }

        let _acct = self
            .cloud_repo
            .get_merchant_account_by_id(conn, merchant_account_id)?
            .ok_or_else(|| {
                ControlCenterError::NotFound(format!(
                    "Merchant account '{}' not found",
                    merchant_account_id
                ))
            })?;

        let users = self.cloud_repo.get_business_users_by_merchant(conn, merchant_account_id)?;
        let user = users
            .into_iter()
            .find(|u| u.id == user_id || u.user_id == user_id)
            .ok_or_else(|| {
                ControlCenterError::NotFound(format!(
                    "Target user '{}' not found in merchant account '{}'",
                    user_id, merchant_account_id
                ))
            })?;

        // Preliminary fast check before computationally expensive hashing
        if let Some(existing) = &user.password_hash {
            if !existing.trim().is_empty() {
                return Err(ControlCenterError::Conflict(
                    "User already has an enrolled cloud credential. First-time enrollment cannot overwrite existing credentials.".to_string(),
                ));
            }
        }

        let hash = hash_password(trimmed).map_err(|e| {
            ControlCenterError::Internal(format!("Password hashing failed: {}", e))
        })?;
        let now = crypto::now_iso();

        // Requirement 3: Atomic database transaction wrapping credential update and audit log.
        conn.execute("BEGIN IMMEDIATE", [])
            .map_err(|e| ControlCenterError::DatabaseError(format!("Failed to begin transaction: {}", e)))?;

        let tx_result = (|| -> Result<(), ControlCenterError> {
            // Re-read current authoritative state from DB inside transaction write lock
            let current_user = self
                .cloud_repo
                .get_business_user_by_id(conn, &user.id)?
                .ok_or_else(|| {
                    ControlCenterError::NotFound(format!(
                        "Target user '{}' no longer exists",
                        user.user_id
                    ))
                })?;

            if let Some(existing) = &current_user.password_hash {
                if !existing.trim().is_empty() {
                    return Err(ControlCenterError::Conflict(
                        "User already has an enrolled cloud credential. First-time enrollment cannot overwrite existing credentials.".to_string(),
                    ));
                }
            }

            // Conditional update enforcing NULL/empty at the database engine level
            let affected = self
                .cloud_repo
                .enroll_user_password_hash_if_empty(conn, &user.id, &hash, &now)?;

            if affected != 1 {
                return Err(ControlCenterError::Conflict(
                    "User already has an enrolled cloud credential. First-time enrollment cannot overwrite existing credentials.".to_string(),
                ));
            }

            let audit_log = CloudAuditLog {
                id: crypto::generate_entity_id("caud"),
                merchant_account_id: merchant_account_id.to_string(),
                actor_user_id: Some(ctx.admin.id.clone()),
                device_id: None,
                action: "ADMIN_CREDENTIAL_ENROLLED".to_string(),
                entity_type: "BUSINESS_USER".to_string(),
                entity_id: Some(user.id.clone()),
                details: Some(format!(
                    "Platform admin '{}' enrolled cloud credential for user '{}'",
                    ctx.admin.username, user.user_id
                )),
                ip_address: None,
                created_at: now.clone(),
            };

            self.cloud_repo.insert_audit_log(conn, &audit_log)?;

            Ok(())
        })();

        match tx_result {
            Ok(()) => {
                if let Err(e) = conn.execute("COMMIT", []) {
                    let _ = conn.execute("ROLLBACK", []);
                    return Err(ControlCenterError::DatabaseError(format!("Failed to commit transaction: {}", e)));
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

    pub fn list_audit_logs(
        &self,
        conn: &Connection,
        _ctx: &PlatformAdminSessionContext,
        query: &ControlCenterAuditQueryInput,
    ) -> Result<ControlCenterAuditResponse, ControlCenterError> {
        self.repo.query_audit_logs(conn, query)
    }

    // ============================================================================================
    // 8. AUDIT LOGGING HELPER
    // ============================================================================================

    #[allow(clippy::too_many_arguments)]
    fn record_audit_fallible(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        actor_user_id: Option<&str>,
        action: &str,
        entity_type: &str,
        entity_id: Option<&str>,
        details: Option<&str>,
        ip_address: Option<&str>,
    ) -> Result<(), ControlCenterError> {
        let log = CloudAuditLog {
            id: crypto::generate_entity_id("caud"),
            merchant_account_id: merchant_account_id.to_string(),
            actor_user_id: actor_user_id.map(|s| s.to_string()),
            device_id: None,
            action: action.to_string(),
            entity_type: entity_type.to_string(),
            entity_id: entity_id.map(|s| s.to_string()),
            details: details.map(|s| s.to_string()),
            ip_address: ip_address.map(|s| s.to_string()),
            created_at: crypto::now_iso(),
        };
        self.cloud_repo
            .insert_audit_log(conn, &log)
            .map_err(|e| ControlCenterError::DatabaseError(format!("Failed to insert audit log: {}", e)))
    }

    #[allow(clippy::too_many_arguments)]
    fn record_audit(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        actor_user_id: Option<&str>,
        action: &str,
        entity_type: &str,
        entity_id: Option<&str>,
        details: Option<&str>,
        ip_address: Option<&str>,
    ) {
        let _ = self.record_audit_fallible(
            conn,
            merchant_account_id,
            actor_user_id,
            action,
            entity_type,
            entity_id,
            details,
            ip_address,
        );
    }
}
