# AUD-M1 — Recovery and MFA Lifecycle Security Investigation Report

**Document Version:** 1.0.0  
**Investigation Target:** AUD-M1 — Account Recovery Challenge Invalidation, Compromised Factor Lifecycle, and Recovery TOTP Replacement Safety  
**Execution Context:** Strictly Read-Only Security Investigation  
**Evaluation Date:** 2026-11-22  
**Overall Verdict:** **FAIL**  
- **AUD-M1-A (Challenge & Factor Invalidation):** **FAIL**  
- **AUD-M1-B (Recovery TOTP Overwrite Safety):** **FAIL**  

---

## Executive Summary

An independent, strictly read-only security investigation was conducted on Merchant OS Cloud Control Center to assess the account recovery lifecycle, pre-authentication challenge invalidation, factor lifecycle, and TOTP replacement mechanics.

The investigation confirmed two principal security vulnerabilities:

1. **AUD-M1-A (FAIL — Pre-Authentication Challenge Invalidation & Compromised Factor Retention):**
   When an administrator completes emergency recovery (`complete_recovery`), the service revokes active administrator sessions in `platform_admin_sessions` and invalidates pending recovery MFA tokens in `platform_admin_recovery_mfa_challenges`. However, **it completely fails to invalidate active pre-authentication challenges (`PRE_AUTH_LOGIN`, `WEBAUTHN_AUTH`, `WEBAUTHN_REG`, or `RECOVERY`) stored in `platform_admin_auth_challenges`**. Any `tok_preauth_*` token issued before the password reset remains valid and usable until its 5-minute TTL expires. Furthermore, **recovery does not revoke, quarantine, or invalidate existing registered WebAuthn passkeys or confirmed TOTP configurations**. If an administrator initiates recovery because an authenticator device was stolen or compromised, those compromised factors remain active and usable.

2. **AUD-M1-B (FAIL — Destructive Recovery TOTP Overwriting Prior to Confirmation):**
   The `/api/v1/admin/auth/recovery/totp/enroll` endpoint invokes `ControlCenterRepository::upsert_totp` directly without checking whether the administrator already has a confirmed TOTP factor, and without using `upsert_totp_preserving_mfa`. The database schema for `platform_admin_totp` maintains a single row per administrator with no separate staging or pending columns. Consequently, **simply initiating TOTP enrollment immediately destroys the administrator's active confirmed TOTP secret and resets `is_confirmed = 0`**. If the administrator does not complete confirmation (e.g., due to network disconnection, browser crash, device clock skew, or token expiration), the previous confirmed TOTP secret is permanently lost. If the administrator has no registered passkeys, they are immediately locked out of standard password-based login.

3. **Compounding Concurrency & Transaction Defect:**
   Neither `initiate_recovery` nor `complete_recovery` executes inside a `BEGIN IMMEDIATE` transaction. Both execute multiple database mutations in separate autocommit operations. A failure between consuming the recovery token and creating the recovery MFA challenge leaves the administrator account in a partially recovered, deadlocked state.

---

## 1. Source Files and Line Coordinates

| Component / Function | File Path | Exact Coordinates |
| :--- | :--- | :--- |
| `initiate_recovery` | `apps/desktop/src-tauri/src/control_center/service.rs` | Lines 2141–2233 |
| `complete_recovery` | `apps/desktop/src-tauri/src/control_center/service.rs` | Lines 2243–2379 |
| `enroll_totp_via_recovery` | `apps/desktop/src-tauri/src/control_center/service.rs` | Lines 2384–2424 |
| `confirm_totp_via_recovery` | `apps/desktop/src-tauri/src/control_center/service.rs` | Lines 2430–2523 |
| `generate_webauthn_register_challenge_via_recovery` | `apps/desktop/src-tauri/src/control_center/service.rs` | Lines 2527–2550 |
| `verify_webauthn_register_via_recovery` | `apps/desktop/src-tauri/src/control_center/service.rs` | Lines 2559–2638 |
| `validate_preauth_challenge` | `apps/desktop/src-tauri/src/control_center/service.rs` | Lines 657–710 |
| `validate_recovery_mfa_challenge` | `apps/desktop/src-tauri/src/control_center/service.rs` | Lines 715–762 |
| `login` (Stage A) | `apps/desktop/src-tauri/src/control_center/service.rs` | Lines 771–914 |
| `build_pending_totp_enrollment` | `apps/desktop/src-tauri/src/control_center/service.rs` | Lines 1845–1887 |
| `enroll_totp` (Post-login MFA rotation) | `apps/desktop/src-tauri/src/control_center/service.rs` | Lines 1892–1937 |
| `totp_login` (Stage B) | `apps/desktop/src-tauri/src/control_center/service.rs` | Lines 2018–2112 |
| `delete_authenticator` | `apps/desktop/src-tauri/src/control_center/service.rs` | Lines 2682–2773 |
| `consume_recovery_code` | `apps/desktop/src-tauri/src/control_center/repository.rs` | Lines 172–196 |
| `upsert_totp` | `apps/desktop/src-tauri/src/control_center/repository.rs` | Lines 537–567 |
| `upsert_totp_preserving_mfa` | `apps/desktop/src-tauri/src/control_center/repository.rs` | Lines 572–604 |
| `confirm_totp_and_advance_timestep` | `apps/desktop/src-tauri/src/control_center/repository.rs` | Lines 693–723 |
| `consume_auth_challenge` | `apps/desktop/src-tauri/src/control_center/repository.rs` | Lines 826–836 |
| `consume_auth_challenge_scoped` | `apps/desktop/src-tauri/src/control_center/repository.rs` | Lines 840–857 |
| `invalidate_recovery_mfa_challenges_for_admin` | `apps/desktop/src-tauri/src/control_center/repository.rs` | Lines 936–950 |
| Recovery API route dispatchers | `apps/desktop/src-tauri/src/cloud/api.rs` | Lines 957–1180 |
| Schema: `platform_admin_totp` & `challenges` | `database/migrations/0017_step27_platform_admin_auth_hardening.sql` | Lines 23–50 |

---

## 2. Complete Account Recovery Lifecycle Mapping

The recovery subsystem is structured across three distinct phases:

```mermaid
sequenceDiagram
    autonumber
    actor Admin as Administrator / Attacker
    participant API as cloud/api.rs
    participant Svc as ControlCenterService
    participant DB as SQLite Database

    Note over Admin,DB: Phase 1: Recovery Initiation
    Admin->>API: POST /recovery/verify { username, recovery_code }
    API->>Svc: initiate_recovery(conn, input)
    Svc->>DB: UPDATE platform_admin_recovery_codes SET is_used = 1 WHERE ...
    Svc->>DB: INSERT INTO platform_admin_auth_challenges (type='RECOVERY', ...)
    Svc-->>API: RecoveryVerifyResponse { recovery_token: "tok_recov_*" }
    API-->>Admin: 200 OK { recoveryToken }

    Note over Admin,DB: Phase 2: Password Reset & Session Invalidation
    Admin->>API: POST /recovery/complete { recoveryToken, new_password }
    API->>Svc: complete_recovery(conn, token, new_password)
    Svc->>DB: UPDATE platform_admin_auth_challenges SET is_used = 1 (consumes tok_recov_*)
    Svc->>DB: UPDATE platform_admins SET password_hash = ?
    Svc->>DB: UPDATE platform_admin_sessions SET status = 'REVOKED'
    Svc->>DB: UPDATE platform_admin_recovery_mfa_challenges SET is_used = 1
    Svc->>DB: INSERT INTO platform_admin_recovery_mfa_challenges (tok_recov_mfa_*)
    Note over Svc,DB: BUG: platform_admin_auth_challenges (PRE_AUTH_LOGIN) NOT invalidated!
    Note over Svc,DB: BUG: platform_admin_passkeys NOT revoked!
    Note over Svc,DB: BUG: platform_admin_totp NOT revoked/isolated!
    Svc-->>API: RecoveryCompleteResponse { recoveryMfaToken: "tok_recov_mfa_*" }
    API-->>Admin: 200 OK (NO Set-Cookie, NO tok_admin_*)

    Note over Admin,DB: Phase 3A: Recovery TOTP Establishment
    Admin->>API: POST /recovery/totp/enroll { recoveryMfaToken }
    API->>Svc: enroll_totp_via_recovery(conn, token)
    Svc->>DB: upsert_totp() (OVERWRITES existing confirmed TOTP to unconfirmed!)
    Svc-->>API: TotpEnrollResponse { secret, otpauth_url }
    API-->>Admin: 200 OK
    Admin->>API: POST /recovery/totp/confirm { recoveryMfaToken, code }
    API->>Svc: confirm_totp_via_recovery(conn, token, code)
    Svc->>DB: UPDATE platform_admin_recovery_mfa_challenges SET is_used = 1
    Svc->>DB: UPDATE platform_admin_totp SET is_confirmed = 1
    Svc->>DB: INSERT INTO platform_admin_sessions (tok_admin_*)
    Svc-->>API: PlatformAdminLoginResponse { token: "tok_admin_*" }
    API-->>Admin: 200 OK (Full session issued)

    Note over Admin,DB: Phase 3B: Recovery WebAuthn Establishment
    Admin->>API: POST /recovery/webauthn/register/challenge { recoveryMfaToken }
    API->>Svc: generate_webauthn_register_challenge_via_recovery()
    Svc->>DB: INSERT INTO platform_admin_auth_challenges (type='WEBAUTHN_REG')
    Admin->>API: POST /recovery/webauthn/register/verify { recoveryMfaToken, payload }
    API->>Svc: verify_webauthn_register_via_recovery()
    Svc->>DB: UPDATE platform_admin_recovery_mfa_challenges SET is_used = 1
    Svc->>DB: UPDATE platform_admin_auth_challenges SET is_used = 1
    Svc->>DB: INSERT INTO platform_admin_passkeys (new passkey)
    Svc->>DB: INSERT INTO platform_admin_sessions (tok_admin_*)
    API-->>Admin: 200 OK (Full session issued)
```

### Database Records Affected at Each Stage

| Stage | Operation | Database Table | Affected Columns / State Change |
| :--- | :--- | :--- | :--- |
| **Phase 1** | `consume_recovery_code` | `platform_admin_recovery_codes` | `is_used = 1, used_at = now` (1 row) |
| | Create challenge | `platform_admin_auth_challenges` | `INSERT` row with `challenge_type = 'RECOVERY'`, TTL 15 min |
| | Audit event | `cloud_audit_logs` | `INSERT` row `ADMIN_RECOVERY_CODE_CONSUMED` |
| **Phase 2** | `consume_auth_challenge` | `platform_admin_auth_challenges` | `is_used = 1` for the `RECOVERY` token (1 row) |
| | Update password | `platform_admins` | `password_hash = new_hash, updated_at = now` (1 row) |
| | Revoke sessions | `platform_admin_sessions` | `status = 'REVOKED', revoked_at = now` (All active rows for admin) |
| | Invalidate prior MFA tokens | `platform_admin_recovery_mfa_challenges` | `is_used = 1, used_at = now` (All unconsumed rows for admin) |
| | Issue recovery MFA token | `platform_admin_recovery_mfa_challenges` | `INSERT` row with `tok_recov_mfa_*` hash, TTL 15 min |
| | Audit event | `cloud_audit_logs` | `INSERT` row `ADMIN_PASSWORD_RESET_VIA_RECOVERY` |
| **Phase 3 (TOTP)** | `upsert_totp` | `platform_admin_totp` | `INSERT ... ON CONFLICT(admin_id) DO UPDATE`: `secret_encrypted = new, is_confirmed = 0, last_used_timestep = 0` |
| | `consume_recovery_mfa_challenge` | `platform_admin_recovery_mfa_challenges` | `is_used = 1, used_at = now` (1 row) |
| | Confirm TOTP | `platform_admin_totp` | `is_confirmed = 1, last_used_timestep = timestep` (1 row) |
| | Issue session | `platform_admin_sessions` | `INSERT` row with `status = 'ACTIVE'`, TTL 12 hours |
| | Update last login | `platform_admins` | `last_login_at = now` (1 row) |
| | Audit event | `cloud_audit_logs` | `INSERT` row `ADMIN_RECOVERY_MFA_CONFIRMED` |
| **Phase 3 (WebAuthn)**| Create challenge | `platform_admin_auth_challenges` | `INSERT` row with `challenge_type = 'WEBAUTHN_REG'`, TTL 5 min |
| | Consume MFA challenge | `platform_admin_recovery_mfa_challenges` | `is_used = 1, used_at = now` (1 row) |
| | Consume Reg challenge | `platform_admin_auth_challenges` | `is_used = 1` for the registration challenge |
| | Insert passkey | `platform_admin_passkeys` | `INSERT` row with new credential ID and public key |
| | Issue session | `platform_admin_sessions` | `INSERT` row with `status = 'ACTIVE'`, TTL 12 hours |
| | Update last login | `platform_admins` | `last_login_at = now` (1 row) |
| | Audit event | `cloud_audit_logs` | `INSERT` row `ADMIN_RECOVERY_MFA_CONFIRMED` |

---

## 3. AUD-M1-A: Existing `PRE_AUTH_LOGIN` Challenge Invalidation

### 3.1 Code Inspection

In `apps/desktop/src-tauri/src/control_center/service.rs`:

```rust
// service.rs:2313-2332 (complete_recovery)
// 1. Atomically consume recovery token by its SHA-256 hash
let consumed = self.repo.consume_auth_challenge(conn, &recovery_token_hash)?;
if !consumed {
    return Err(ControlCenterError::Unauthorized("Recovery token has already been used".to_string()));
}

// 2. Update password hash
self.repo.update_admin_password_hash(conn, &admin.id, &new_hash)?;

// 3. Revoke all existing active sessions & invalidate any prior pending recovery MFA tokens
let now = crypto::now_iso();
self.repo.revoke_all_sessions_for_admin(conn, &admin.id)?;
let _ = self.repo.invalidate_recovery_mfa_challenges_for_admin(conn, &admin.id, &now)?;
```

### 3.2 Detailed Findings

1. **Missing Invalidation of Pre-Authentication Challenges:**
   Step 3 above explicitly calls `self.repo.revoke_all_sessions_for_admin(conn, &admin.id)` and `self.repo.invalidate_recovery_mfa_challenges_for_admin(conn, &admin.id, &now)`.
   **It does NOT invoke any invalidation on `platform_admin_auth_challenges`**.
   Specifically, no query such as `UPDATE platform_admin_auth_challenges SET is_used = 1 WHERE admin_id = ?1 AND is_used = 0` is executed.

2. **Validation Logic Blind to Password and Recovery Events:**
   [`ControlCenterService::validate_preauth_challenge`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L657-L710) checks:
   - Token prefix: `tok_preauth_`
   - Hash lookup in `platform_admin_auth_challenges`
   - `challenge.challenge_type == "PRE_AUTH_LOGIN"`
   - `!challenge.is_used`
   - `!crypto::is_expired(&challenge.expires_at)` (5-minute TTL)
   - `admin.status == PlatformAdminStatus::Active`
   
   It performs **zero verification of whether the password was updated after the challenge was issued**, and checks no recovery state or revocation timestamps.

3. **Concrete Attack Scenario (Post-Recovery Unauthorized Session Issuance):**
   - **T0:** Attacker with compromised administrator password calls `POST /api/v1/admin/auth/login`. Stage A succeeds, and the server generates a 5-minute pre-authentication challenge `tok_preauth_ATTACKER`.
   - **T1:** Legitimate administrator detects account compromise, navigates to the recovery portal, and executes `complete_recovery` using a physical recovery code, resetting their password and revoking all active sessions in `platform_admin_sessions`.
   - **T2:** Attacker (who also possesses access to the administrator's MFA factor, e.g. from a compromised device, malware, or an authenticator backup) submits `tok_preauth_ATTACKER` along with an OTP code to `POST /api/v1/admin/auth/totp/login` (or completes `POST /api/v1/admin/auth/webauthn/login/verify`).
   - **T3:** The server validates `tok_preauth_ATTACKER`. Because `platform_admin_auth_challenges` was never invalidated, `is_used` is still `0` and the token is unexpired.
   - **T4:** The server issues a brand new 12-hour session (`tok_admin_*`) to the attacker.
   - **Outcome:** The attacker obtains full administrator access *after* the administrator reset the password and revoked all sessions via recovery.

---

## 4. AUD-M1-A: Compromised MFA Factor Lifecycle Analysis

### 4.1 Behavior of Registered Factors During Recovery

When `complete_recovery` executes:
- **`platform_admin_passkeys`:** Untouched. Every previously registered WebAuthn credential ID, public key, and signature counter remains completely active.
- **`platform_admin_totp`:** Untouched during `complete_recovery`. The existing secret remains confirmed (`is_confirmed = 1`) and active.

### 4.2 Security Analysis & Invariant Evaluation

1. **Can an attacker continue using a compromised passkey post-recovery?**
   **YES.** If an administrator's laptop is stolen and the administrator uses an emergency recovery code from another terminal to reset the password, the stolen laptop's WebAuthn credential ID and private key remain valid on the server. If the attacker obtains the new password or intercepts a pre-auth token, the stolen laptop's passkey authenticates without restriction.

2. **Can a compromised TOTP secret remain usable post-recovery?**
   **YES.** If the administrator completes recovery by registering a new WebAuthn passkey via `verify_webauthn_register_via_recovery`, the old compromised TOTP secret in `platform_admin_totp` is **never touched** and remains in `is_confirmed = 1` status. The attacker holding the compromised TOTP secret can continue to pass TOTP login challenges.

3. **Can the administrator safely retain a trusted factor while replacing another?**
   Currently, the recovery flow provides no selective factor inspection or retention. Step 3 forces enrollment of a new factor, but does not provide an interface or API route during recovery to audit or selectively remove existing factors. While `delete_authenticator` exists in post-login management (`/api/v1/admin/auth/authenticators/:id`), it is inaccessible until a full session has been issued.

4. **Security vs. Lockout Dilemma:**
   - Blindly deleting *all* registered factors during `complete_recovery` before a replacement factor is confirmed would lock out the administrator if they drop connection during Step 3.
   - However, failing to invalidate or quarantine existing factors upon recovery completion defeats the primary security purpose of account recovery: regaining exclusive control after device loss or credential theft.

---

## 5. AUD-M1-B: Recovery TOTP Replacement Safety

### 5.1 Code Inspection

In `apps/desktop/src-tauri/src/control_center/service.rs`:

```rust
// service.rs:2384-2413 (enroll_totp_via_recovery)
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
        let (_challenge, _token_hash, admin) =
            self.validate_recovery_mfa_challenge(conn, recovery_mfa_token)?;

        let (totp, enroll_res) = self.build_pending_totp_enrollment(&admin, issuer)?;
        self.repo.upsert_totp(conn, &totp)?; // <-- CRITICAL DEFECT: Unconditional overwrite

        self.record_audit(...);
        Ok(enroll_res)
    });
    ...
}
```

Compare with standard post-login TOTP enrollment:

```rust
// service.rs:1916-1931 (enroll_totp)
let (passkey_count, has_confirmed_totp) =
    self.count_active_mfa_factors(conn, admin_id)?;
if has_confirmed_totp && passkey_count == 0 {
    return Err(ControlCenterError::BadRequest(
        "Cannot overwrite your sole confirmed TOTP authenticator; register a passkey first before rotating TOTP"
            .to_string(),
    ));
}
let written = self.repo.upsert_totp_preserving_mfa(conn, &totp)?;
```

And in `apps/desktop/src-tauri/src/control_center/repository.rs`:

```rust
// repository.rs:537-567 (upsert_totp)
pub fn upsert_totp(&self, conn: &Connection, totp: &PlatformAdminTotp) -> Result<(), ControlCenterError> {
    conn.execute(
        "INSERT INTO platform_admin_totp (id, admin_id, secret_encrypted, algorithm, digits, period, is_confirmed, last_used_timestep, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT(admin_id) DO UPDATE SET
            secret_encrypted = excluded.secret_encrypted,
            algorithm = excluded.algorithm,
            digits = excluded.digits,
            period = excluded.period,
            is_confirmed = excluded.is_confirmed,
            last_used_timestep = excluded.last_used_timestep,
            updated_at = excluded.updated_at",
        params![...],
    )?;
    Ok(())
}
```

### 5.2 Detailed Findings

1. **Destructive Overwriting of Active Confirmed TOTP:**
   When `enroll_totp_via_recovery` is called, `build_pending_totp_enrollment` sets `is_confirmed = false`.
   `self.repo.upsert_totp(conn, &totp)` executes an unconditional `ON CONFLICT(admin_id) DO UPDATE`.
   If the administrator had an existing confirmed TOTP configuration, **it is immediately overwritten with the new unconfirmed secret**, and `is_confirmed` is flipped to `0`.

2. **Absence of Staging / Pending Secret Isolation:**
   The `platform_admin_totp` table schema contains only one row per administrator (`admin_id TEXT NOT NULL UNIQUE`). There are no columns for `pending_secret_encrypted` or `pending_is_confirmed`. Active and pending states share the same record.

3. **Denial-of-Service & Permanent Account Lockout:**
   - If an administrator initiates recovery and triggers `/recovery/totp/enroll`, but experiences an interrupted connection, browser closure, or token expiration (15-min TTL) before calling `/recovery/totp/confirm`, the original TOTP secret is permanently erased.
   - If the administrator had no passkeys, they now possess **zero confirmed MFA factors**.
   - Standard password login (`/api/v1/admin/auth/login`) executes lines 845–864:
     ```rust
     let (passkey_count, has_confirmed_totp) = self.count_active_mfa_factors(conn, &admin.id)?;
     if passkey_count == 0 && !has_confirmed_totp {
         return Err(ControlCenterError::Forbidden(
             "Mandatory MFA enrollment is required before administrator login. Complete initial TOTP enrollment via server CLI."
                 .to_string(),
         ));
     }
     ```
   - The administrator is completely locked out of standard web login and forced to consume another emergency recovery code or seek manual database intervention.

4. **Multi-Call Race & Overwrite Window:**
   Because `enroll_totp_via_recovery` does not consume the `recovery_mfa_token` (it is only consumed upon confirmation in `confirm_totp_via_recovery`), a client or attacker holding `tok_recov_mfa_*` can invoke `/recovery/totp/enroll` repeatedly. Each invocation replaces the secret, immediately invalidating any QR code or secret the legitimate administrator just scanned into their authenticator app.

---

## 6. Recovery Concurrency and Transaction Integrity

### 6.1 Transaction Boundary Audit

Inspection of database transaction management revealed that neither `initiate_recovery` nor `complete_recovery` wraps its database operations in an immediate transaction:

```mermaid
flowchart TD
    subgraph initiate_recovery - Autocommit Mode
        I1["check_rate_limit"] --> I2["consume_recovery_code (Autocommit UPDATE)"]
        I2 --> I3["create_auth_challenge (Autocommit INSERT)"]
        I3 --> I4["record_audit (Autocommit INSERT)"]
    end

    subgraph complete_recovery - Autocommit Mode
        C1["consume_auth_challenge (Autocommit UPDATE)"] --> C2["update_admin_password_hash (Autocommit UPDATE)"]
        C2 --> C3["revoke_all_sessions_for_admin (Autocommit UPDATE)"]
        C3 --> C4["invalidate_recovery_mfa_challenges_for_admin (Autocommit UPDATE)"]
        C4 --> C5["create_recovery_mfa_challenge (Autocommit INSERT)"]
        C5 --> C6["record_audit (Autocommit INSERT)"]
    end
```

### 6.2 Partial Failure and Inconsistency Risks

1. **Deadlock in `complete_recovery`:**
   In `service.rs:2314-2356`, if a database constraint error, lock timeout, or application crash occurs at Step 4 (`create_recovery_mfa_challenge`), the previous operations (`consume_auth_challenge`, `update_admin_password_hash`, `revoke_all_sessions_for_admin`) have already committed.
   - The recovery token is marked `is_used = 1`.
   - The password has been changed.
   - But **no recovery MFA challenge exists**.
   - The user cannot complete recovery, cannot reuse the recovery token, and cannot log in with the new password because MFA enrollment is required. The account is completely deadlocked.

2. **Interleaving Concurrent Requests:**
   Because operations run in autocommit mode without `BEGIN IMMEDIATE`, concurrent requests can interleave between session revocation and password update, creating observable state inconsistencies.

---

## 7. Existing Test Coverage and Gap Analysis

### 7.1 Existing Tests Audited

| Test Name | File | Actual Test Scenario Verified | Result |
| :--- | :--- | :--- | :---: |
| `test_aud_h2_concurrent_totp_enrollment_and_recovery_races` | `control_center_test.rs:7611` | Concurrent `confirm_totp_via_recovery` vs second `enroll_totp_via_recovery` on the same token | **PASS** |
| `test_aud_h2_concurrent_recovery_webauthn_registration_race` | `control_center_test.rs:7908` | Two concurrent `verify_webauthn_register_via_recovery` calls on the same token | **PASS** |
| `test_http_c2_1_1_admin_mfa_and_recovery_complete_cookie_only_over_http` | `cloud_security_audit_test.rs:952` | Verifies recovery complete returns no session cookie until MFA confirmed | **PASS** |
| `test_http_aud_h3_recovery_token_hashed_in_sqlite_and_never_leaks_hash_over_http` | `cloud_security_audit_test.rs:2248` | Verifies recovery token is stored hashed and raw token is returned | **PASS** |

### 7.2 Execution Proof of Audited Tests

Automated regression executions were conducted during this audit:

```bash
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test control_center_test test_aud_h2_concurrent_totp_enrollment_and_recovery_races -- --nocapture
# Output: test test_aud_h2_concurrent_totp_enrollment_and_recovery_races ... ok. 1 passed; finished in 4.89s

cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test control_center_test test_aud_h2_concurrent_recovery_webauthn_registration_race -- --nocapture
# Output: test test_aud_h2_concurrent_recovery_webauthn_registration_race ... ok. 1 passed; finished in 3.31s
```

### 7.3 Critical Regression Gaps Identified

The test suite contains **zero test coverage** for:
1. `complete_recovery` invalidating pre-existing `PRE_AUTH_LOGIN` challenges.
2. Attempting `totp_login` or `webauthn_login` using a pre-auth token issued prior to `complete_recovery`.
3. Verifying whether pre-existing registered passkeys or confirmed TOTP factors remain usable post-recovery.
4. Calling `/recovery/totp/enroll` when an administrator already possesses a confirmed TOTP, and asserting that the old TOTP remains usable if the new enrollment is never confirmed.
5. Testing atomicity / rollback of `complete_recovery` when `create_recovery_mfa_challenge` fails.

---

## 8. Concrete Attack Scenarios

### Scenario 1: Pre-Auth Token Survival Across Password Reset (AUD-M1-A)
```
Attacker                                 Admin                                  Control Center Server
   |                                       |                                              |
   |-- 1. POST /auth/login (old pass) ---->|                                              |
   |<-- 2. Returns tok_preauth_1 ----------|                                              |
   |                                       |                                              |
   |                                       |-- 3. POST /auth/recovery/verify ------------>|
   |                                       |<-- 4. Returns tok_recov_1 -------------------|
   |                                       |-- 5. POST /auth/recovery/complete ---------->|
   |                                       |      (Resets password, revokes sessions)     |
   |                                       |<-- 6. Returns tok_recov_mfa_1 ---------------|
   |                                       |                                              |
   |-- 7. POST /auth/totp/login ---------->|                                              |
   |      (preauth_token: tok_preauth_1,   |                                              |
   |       code: valid OTP from app)       |                                              |
   |                                       |                                              |
   |                                       |      8. Server checks tok_preauth_1:         |
   |                                       |         - challenge_type == PRE_AUTH_LOGIN   |
   |                                       |         - is_used == 0 (NEVER INVALIDATED!)  |
   |                                       |         - expires_at > now                   |
   |                                       |         - OTP code valid                     |
   |<-- 9. Returns NEW tok_admin_SESSION --|                                              |
   |   (Attacker has full admin session!)  |                                              |
```

### Scenario 2: Unconfirmed Recovery TOTP Denial-of-Service / Lockout (AUD-M1-B)
```
User / Attacker                                                                  Control Center Server
   |                                                                                      |
   |-- 1. Possesses active account with Confirmed TOTP (is_confirmed = 1)                 |
   |-- 2. Initiates recovery: POST /recovery/complete -> gets tok_recov_mfa_1 ----------->|
   |-- 3. POST /recovery/totp/enroll { tok_recov_mfa_1 } --------------------------------->|
   |                                                                                      |
   |      4. Server executes upsert_totp():                                               |
   |         - OVERWRITES existing secret with new unconfirmed secret                     |
   |         - Sets is_confirmed = 0                                                      |
   |<-- 5. Returns new secret & QR code --------------------------------------------------|
   |                                                                                      |
   |-- 6. [Network Drops / Browser Tab Closed / User Aborts Enrollment]                    |
   |      (confirm_totp_via_recovery is NEVER called)                                     |
   |                                                                                      |
   |-- 7. User tries to log in normally: POST /auth/login -------------------------------->|
   |      8. Server inspects MFA status:                                                  |
   |         - passkeys: 0                                                                |
   |         - confirmed TOTP: FALSE (is_confirmed == 0)                                  |
   |<-- 9. HTTP 403 Forbidden: "Mandatory MFA enrollment is required... Complete CLI" ----|
   |   (Administrator is completely locked out of regular login!)                         |
```

---

## 9. Recommended Minimal Remediation Strategy

### 9.1 Remediation for AUD-M1-A

1. **Invalidate All Auth Challenges in `complete_recovery`:**
   Add a dedicated repository method:
   ```rust
   pub fn invalidate_auth_challenges_for_admin(
       &self,
       conn: &Connection,
       admin_id: &str,
   ) -> Result<usize, ControlCenterError> {
       let count = conn.execute(
           "UPDATE platform_admin_auth_challenges SET is_used = 1 WHERE admin_id = ?1 AND is_used = 0",
           params![admin_id],
       )?;
       Ok(count)
   }
   ```
   Call this method inside `complete_recovery` immediately upon consuming the recovery token.

2. **Compromised Factor Revocation / Isolation:**
   When recovery is completed, the administrator is restoring access via an emergency recovery code. The system must ensure that un-verified factors from a potentially compromised device cannot be used:
   - **Option A (Safe Quarantine upon Confirmation):** Keep existing factors intact during the restricted recovery state, but once the replacement factor is successfully confirmed in `confirm_totp_via_recovery` or `verify_webauthn_register_via_recovery`, automatically revoke or delete all prior passkeys and prior TOTP secrets for that administrator, ensuring only the freshly established factor remains.
   - **Option B (Explicit Reset Directive):** Add an explicit `reset_all_mfa: bool` option to `complete_recovery`, allowing the administrator to choose whether to invalidate existing authenticators or retain them.

### 9.2 Remediation for AUD-M1-B

1. **Isolate Pending TOTP State from Confirmed TOTP State:**
   - **Option 1 (Challenge-Scoped Pending Secret — Zero Database Schema Change):**
     Instead of writing the unconfirmed secret to `platform_admin_totp`, store the encrypted pending secret directly in `platform_admin_recovery_mfa_challenges` (or a dedicated pending column/table). When `confirm_totp_via_recovery` is called, it verifies the code against the secret bound to that recovery challenge, and *only upon successful code verification* performs the atomic replacement in `platform_admin_totp`.
   - **Option 2 (Schema-Additive Pending Columns in `platform_admin_totp`):**
     Add `pending_secret_encrypted TEXT`, `pending_algorithm TEXT`, etc., to `platform_admin_totp`. `enroll_totp_via_recovery` writes solely to the `pending_*` columns, leaving `secret_encrypted` and `is_confirmed = 1` intact until `confirm_totp_via_recovery` copies pending into active.

2. **Enforce Transaction Atomicity in `initiate_recovery` and `complete_recovery`:**
   Wrap the entirety of `complete_recovery` and `initiate_recovery` inside `Self::with_immediate_tx(conn, || { ... })` so that challenge consumption, password update, session revocation, challenge invalidation, and recovery token issuance succeed or fail as a single indivisible unit.

---

## 10. Database Migration Implications

- **If Option 1 (Challenge-Scoped Pending Secret) is selected:**
  Can store the pending secret in an existing challenge or auxiliary column without a destructive schema change.
- **If Option 2 (Schema Migration) is selected:**
  A new additive migration (e.g., `0020_step30_pending_totp_isolation.sql`) would be required to add `pending_secret_encrypted` to `platform_admin_totp` or create `platform_admin_pending_totp`.

---

## 11. Git and Release Safety Verification

- **Current Branch:** `main`
- **HEAD Commit:** `ecfdd8a76e4f0a280b187dd795b6f24ae0048ce1`
- **Working Tree State:** All existing user changes preserved; no git write operations performed.
- **Staged Changes:** Exactly 0 (`git diff --cached` is empty).
- **Frozen Release Tag:** `v0.1.0` pointing to commit `e247206cfbd306db1614848388d47b7140509bc4` (100% verified and untouched).

---

## 12. Final Verdicts

| Finding | Description | Verdict |
| :--- | :--- | :---: |
| **AUD-M1-A** | `complete_recovery` fails to invalidate active `PRE_AUTH_LOGIN` challenges and fails to revoke/isolate compromised MFA factors. | **FAIL** |
| **AUD-M1-B** | `enroll_totp_via_recovery` immediately overwrites active confirmed TOTP with unconfirmed secret, risking permanent lockout. | **FAIL** |
| **Transaction Atomicity** | `complete_recovery` and `initiate_recovery` lack immediate transaction boundaries, risking partial recovery deadlock. | **FAIL** |
| **OVERALL AUD-M1** | Material security and denial-of-service vulnerabilities confirmed in recovery and MFA lifecycle. | **FAIL** |

**Investigation Complete. Standing by for review and explicit authorization before any implementation.**
