# Independent Security Audit Report: Consolidated Audit of Findings AUD-M1 Through AUD-M5

**Document ID:** `AUD-M1-M5-INDEPENDENT-SECURITY-AUDIT`  
**Target Architecture:** Merchant OS Platform Control Center (Phase C2.1.2)  
**Classification:** Pre-Remediation Security Investigation & Acceptance Audit  
**Date:** November 22, 2026  
**Auditor:** Independent Technical Security Reviewer  
**Deliverable Path:** `docs/architecture/phase-c2-medium-findings-independent-security-audit.md`  
**Final Status:** **READY FOR REMEDIATION** (Audit Complete — Codebase Preserved Untouched)  

---

## 1. Executive Summary

An independent, evidence-based security investigation was conducted on all five remaining Medium-severity findings (AUD-M1 through AUD-M5) originally documented in the post-implementation security audit of Phase C2.1.2 (`docs/architecture/phase-c2-1-2-post-implementation-security-audit.md`). While the four High-severity findings (AUD-H1, AUD-H2, AUD-H3, AUD-H4) have been remediated and independently validated, this audit evaluated the current codebase to determine whether the Medium-severity findings remain active vulnerabilities, are partially mitigated, or have been resolved.

### Investigation Verdicts Summary

| Finding ID | Security Domain | Original Severity | Current Status & Audit Verdict | Exploitability | Production Blocker |
|:---:|---|:---:|:---:|:---:|:---:|
| **AUD-M1** | Recovery & MFA Lifecycle Security | **Medium** | **FAIL** | High | **Yes** (Security) |
| **AUD-M2** | Session Revocation Scoping & Authorization | **Medium** | **FAIL** | High | **Yes** (Security) |
| **AUD-M3** | Rate Limiting, Account Enumeration & Cleanup | **Medium** | **FAIL** | Moderate | **Yes** (Hardening/Security) |
| **AUD-M4** | CORS Preflight, CSRF & Browser Headers | **Medium** | **FAIL** | High | **Yes** (Integration Blocker) |
| **AUD-M5** | Desktop Control Center Token Storage & MFA Parity | **Medium** | **PARTIAL PASS** | Moderate | **No** (Legacy Desktop Scope) |

### Key Findings Summary
1. **AUD-M1 (FAIL):** `complete_recovery` revokes existing sessions and pending recovery MFA challenges, but **omits invalidation of active `PRE_AUTH_LOGIN` and `WEBAUTHN_AUTH` challenges**. A password-authenticated pre-auth token issued prior to emergency recovery remains valid for its remaining 300-second TTL. Furthermore, `/recovery/mfa/totp/enroll` (`enroll_totp_via_recovery`) executes an unconditional `upsert_totp` that immediately sets `is_confirmed = 0` on an existing confirmed TOTP authenticator *before* the replacement code is verified. If the recovery session is abandoned, the administrator is left with zero active MFA factors.
2. **AUD-M2 (FAIL):** `revoke_session_by_id` in `ControlCenterService` takes `admin_id` from the authenticated context but completely ignores it, calling `self.repo.revoke_admin_session(conn, session_id, ...)` which executes an unscoped SQL update: `WHERE id = ?3`. Consequently, any authenticated administrator (including lower-privileged roles such as `PlatformSupport`) can revoke sessions belonging to any other administrator, including the root Superadmin.
3. **AUD-M3 (FAIL):** Multiple rate-limiting and enumeration flaws are present:
   - `initiate_cli_initial_totp_enrollment` lacks password rate limiting.
   - Authenticated `verify_and_confirm_totp` lacks OTP attempt rate limiting.
   - `initiate_recovery` keys rate limits solely on `recovery:<username>`, enabling remote denial-of-service lockout of emergency recovery by any adversary who knows the administrator's username.
   - `login` evaluates `AdminSuspended` before password verification, allowing unauthenticated attackers to enumerate account existence and suspension state.
   - `prune_expired_challenges` is never invoked automatically, causing unbounded SQLite table growth.
   - `http_status_reason(429)` emits `"Unknown"` instead of `"Too Many Requests"`.
4. **AUD-M4 (FAIL):** The HTTP server's `OPTIONS` preflight handler omits `X-Requested-With`, `X-CSRF-Token`, and `Access-Control-Allow-Credentials: true`. Because cross-origin browser requests with cookies require credential permission in the preflight response, web browsers will reject all cross-origin administrative requests from the Admin Portal. Additionally, `validate_cookie_csrf_and_origin` allows `Sec-Fetch-Site: same-site` and compares full `Referer` URLs directly against bare origin strings.
5. **AUD-M5 (PARTIAL PASS):** The password-only login bypass was successfully eliminated (desktop IPC requires both password login and TOTP login before a session is issued). However, `ControlCenterWorkspace.tsx` stores the raw `tok_admin_*` session token in `sessionStorage` (exposing it to XSS within the WebView), lacks WebAuthn MFA support (locking out passkey-only administrators), and passes `client_ip: None` to all IPC commands.

---

## 2. Environment and Git Safety

In accordance with the mandatory Development Safety Protocol:
- **Audit Execution:** Conducted as a strictly **READ-ONLY** investigation. No application source code, tests, schemas, migrations, or configurations were modified, created, deleted, or reformatted.
- **Current Git Branch:** `main`
- **Current Git HEAD:** `ecfdd8a76e4f0a280b187dd795b6f24ae0048ce1`
- **Staged Changes:** Exactly 0 files staged (`git diff --cached` is empty).
- **Working Tree State:** All existing user modifications remain preserved and untouched.
- **Frozen Release Tag:** `v0.1.0` verified at `e247206cfbd306db1614848388d47b7140509bc4` — completely preserved.
- **Git Operations:** Zero Git write operations performed (`add`, `commit`, `stash`, `push`, `tag`, `reset`).

---

## 3. Individual Finding Assessments

### 3.1 AUD-M1: Recovery and MFA Lifecycle Security

#### Original Concern
1. `complete_recovery` does not invalidate existing `PRE_AUTH_LOGIN` or `WEBAUTHN_AUTH` challenges.
2. Potentially compromised MFA factors remain active after recovery.
3. `enroll_totp_via_recovery` immediately overwrites confirmed TOTP authenticators with `is_confirmed = 0` before the replacement is confirmed.

#### Current Implementation Analysis
- **File Reference:** `apps/desktop/src-tauri/src/control_center/service.rs`
  - `complete_recovery` (lines 2243–2379)
  - `validate_preauth_challenge` (lines 657–705)
  - `enroll_totp_via_recovery` (lines 2384–2424)
- **File Reference:** `apps/desktop/src-tauri/src/control_center/repository.rs`
  - `upsert_totp` (lines 534–550)
  - `invalidate_recovery_mfa_challenges_for_admin` (lines 933–944)

#### Code Evidence
In `service.rs:2326-2332`:
```rust
// 3. Revoke all existing active sessions & invalidate any prior pending recovery MFA tokens
let now = crypto::now_iso();
self.repo.revoke_all_sessions_for_admin(conn, &admin.id)?;
let _ = self
    .repo
    .invalidate_recovery_mfa_challenges_for_admin(conn, &admin.id, &now)?;
```
`complete_recovery` revokes sessions and pending recovery MFA challenges, but does **not** call any repository method to mark active `PRE_AUTH_LOGIN` or `WEBAUTHN_AUTH` challenges as `is_used = 1`.

In `service.rs:678-686`:
```rust
if challenge.challenge_type != "PRE_AUTH_LOGIN"
    || challenge.is_used
    || crypto::is_expired(&challenge.expires_at)
{
    return Err(ControlCenterError::Unauthorized(
        "Expired or invalid pre-authentication challenge".to_string(),
    ));
}
```
`validate_preauth_challenge` validates only challenge type, `is_used`, and expiration. It does not check if the password was changed since the challenge was issued. Therefore, an unconsumed `PRE_AUTH_LOGIN` challenge remains usable after password reset until its 300-second TTL expires.

In `service.rs:2394-2400`:
```rust
let tx_res = Self::with_immediate_tx(conn, || {
    let (_challenge, _token_hash, admin) =
        self.validate_recovery_mfa_challenge(conn, recovery_mfa_token)?;

    let (totp, enroll_res) = self.build_pending_totp_enrollment(&admin, issuer)?;
    self.repo.upsert_totp(conn, &totp)?;
```
`enroll_totp_via_recovery` calls `self.repo.upsert_totp(conn, &totp)`. In `repository.rs:542-549`:
```sql
ON CONFLICT(admin_id) DO UPDATE SET
    secret_encrypted = excluded.secret_encrypted,
    is_confirmed = excluded.is_confirmed,
    updated_at = excluded.updated_at
```
Because `totp.is_confirmed` is `false`, any existing confirmed TOTP authenticator is immediately overwritten and set to `is_confirmed = 0`. If the user abandons recovery before verifying the first OTP code, their confirmed TOTP factor is lost.

#### Exploitability & Impact
- **Impact:** An attacker who obtained a valid `preauth_token` before the administrator initiated recovery can still authenticate via `totp_login` within the remaining 5-minute window. Furthermore, an administrator who initiates recovery and cancels during TOTP setup loses their confirmed MFA factor.
- **Verdict:** **FAIL**

---

### 3.2 AUD-M2: Session Revocation Ownership and Authorization

#### Original Concern
`revoke_session_by_id` updates session status by `session_id` alone without verifying `admin_id` ownership, permitting any authenticated administrator to revoke sessions belonging to other administrators.

#### Current Implementation Analysis
- **File Reference:** `apps/desktop/src-tauri/src/cloud/api.rs` (lines 1721–1739)
- **File Reference:** `apps/desktop/src-tauri/src/control_center/service.rs` (lines 2776–2799)
- **File Reference:** `apps/desktop/src-tauri/src/control_center/repository.rs` (lines 277–289)

#### Code Evidence
In `apps/desktop/src-tauri/src/cloud/api.rs:1724-1728`:
```rust
match admin_service.revoke_session_by_id(
    conn,
    &admin_ctx.admin.id,
    session_id,
    client_ip,
)
```
The API route extracts `&admin_ctx.admin.id` from the caller's validated session and passes it to the service.

In `apps/desktop/src-tauri/src/control_center/service.rs:2776-2785`:
```rust
pub fn revoke_session_by_id(
    &self,
    conn: &Connection,
    admin_id: &str,
    session_id: &str,
    client_ip: Option<&str>,
) -> Result<(), ControlCenterError> {
    let now = crypto::now_iso();
    self.repo
        .revoke_admin_session(conn, session_id, &now, &now)?;
```
`revoke_session_by_id` accepts `admin_id: &str`, but completely discards it. It does not pass `admin_id` to `repo.revoke_admin_session`.

In `apps/desktop/src-tauri/src/control_center/repository.rs:277-289`:
```rust
pub fn revoke_admin_session(
    &self,
    conn: &Connection,
    session_id: &str,
    revoked_at: &str,
    updated_at: &str,
) -> Result<(), ControlCenterError> {
    conn.execute(
        "UPDATE platform_admin_sessions SET status = 'REVOKED', revoked_at = ?1, updated_at = ?2 WHERE id = ?3",
        params![revoked_at, updated_at, session_id],
    )?;
    Ok(())
}
```
The SQL query matches solely `WHERE id = ?3`. There is no `AND admin_id = ?4` clause, nor is there an authorization check to verify whether the caller is a `PlatformAdmin` or the session owner.

#### Exploitability & Impact
- **Impact:** An attacker who compromises a `PlatformSupport` account can enumerate or target `pasess_*` IDs and revoke the active sessions of all `PlatformAdmin` users, causing denial of service and disrupting administrative operations. Furthermore, non-existent session IDs return success (`200 OK`) because affected row counts are not verified.
- **Verdict:** **FAIL**

---

### 3.3 AUD-M3: Authentication Rate Limiting, Lockout, and Account Enumeration

#### Original Concern
1. Missing rate limiting on CLI password verification and authenticated TOTP confirmation.
2. `initiate_recovery` keys rate limits solely on username, allowing remote recovery DoS.
3. `login` checks `AdminSuspended` before password verification, allowing account-state enumeration.
4. `prune_expired_challenges` is never scheduled.
5. HTTP status mapping produces `429 Unknown`.

#### Current Implementation Analysis
- **File Reference:** `apps/desktop/src-tauri/src/control_center/service.rs`
  - `login` (lines 780–837)
  - `initiate_cli_initial_totp_enrollment` (lines 918–948)
  - `verify_and_confirm_totp` (lines 1940–1955)
  - `initiate_recovery` (lines 2141–2150)
- **File Reference:** `apps/desktop/src-tauri/src/control_center/repository.rs` (lines 856–866)
- **File Reference:** `apps/desktop/src-tauri/src/cloud/server.rs` (lines 730–748)

#### Code Evidence
1. **CLI Password Rate Limiting:** In `service.rs:918-948` (`initiate_cli_initial_totp_enrollment`), password verification is performed without calling `check_rate_limit`.
2. **Authenticated TOTP Confirmation Rate Limiting:** In `service.rs:1940-1950` (`verify_and_confirm_totp`), the method accepts `client_ip: Option<&str>` but does not invoke `check_rate_limit`. An attacker with access to a pending enrollment can submit 6-digit OTP codes without throttling.
3. **Username-Only Recovery DoS:** In `service.rs:2147-2149`:
   ```rust
   let username = input.username.trim().to_lowercase();
   let rl_key = format!("recovery:{}", username);
   self.check_rate_limit(conn, &rl_key)?;
   ```
   The rate limit key contains no IP address. Five invalid recovery code attempts from anywhere on the Internet locks out `recovery:<username>` for 15 minutes, blocking the legitimate administrator from using recovery codes.
4. **Account State Enumeration in Login:** In `service.rs:801-815`:
   ```rust
   if admin.status != PlatformAdminStatus::Active {
       self.record_auth_failure(conn, &rl_key)?;
       return Err(ControlCenterError::AdminSuspended(
           "Platform administrator account is suspended".to_string(),
       ));
   }
   let is_valid = verify_password(&input.password, &admin.password_hash)...
   ```
   `AdminSuspended` (HTTP 403) is returned before `verify_password` is called. For nonexistent users, the method returns `Unauthorized` (HTTP 401). An attacker can differentiate between nonexistent, suspended, and active accounts without knowing the password.
5. **Orphaned Challenge Accumulation:** `self.repo.prune_expired_challenges(conn)` is defined at `repository.rs:856`, but has zero callers across the entire repository. Expired challenge records accumulate indefinitely.
6. **HTTP 429 Status Line:** In `server.rs:730-748`, `http_status_reason` lacks a match arm for `429`, defaulting to `_ => "Unknown"`. The server responds with `HTTP/1.1 429 Unknown` instead of `HTTP/1.1 429 Too Many Requests`.

#### Exploitability & Impact
- **Impact:** Remote denial of service on administrator recovery, unauthenticated enumeration of suspended administrative accounts, and lack of throttling on CLI and TOTP confirmation attempts.
- **Verdict:** **FAIL**

---

### 3.4 AUD-M4: CORS, CSRF, and Browser Security Integration

#### Original Concern
1. `OPTIONS` preflight omits required CORS response headers (`X-Requested-With`, `X-CSRF-Token`, and `Access-Control-Allow-Credentials: true`).
2. CSRF validation allows `Sec-Fetch-Site: same-site` and performs string comparisons against full `Referer` URLs.

#### Current Implementation Analysis
- **File Reference:** `apps/desktop/src-tauri/src/cloud/server.rs` (lines 282–298, 708–711)
- **File Reference:** `apps/desktop/src-tauri/src/control_center/csrf.rs` (lines 53–78)

#### Code Evidence
In `cloud/server.rs:282-289`:
```rust
if method == "OPTIONS" {
    let mut cors_headers = String::new();
    if let Some(allowed) = &cors_allowed_origin {
        cors_headers.push_str(&format!(
            "Access-Control-Allow-Origin: {}\r\nAccess-Control-Allow-Methods: GET, POST, PUT, PATCH, DELETE, OPTIONS\r\nAccess-Control-Allow-Headers: Authorization, Content-Type, X-Request-ID\r\nAccess-Control-Max-Age: 86400\r\n",
            allowed
        ));
    }
```
Contrast with `build_http_response_with_type` in `cloud/server.rs:708-711`:
```rust
headers.push_str(&format!(
    "Access-Control-Allow-Origin: {}\r\nAccess-Control-Allow-Methods: GET, POST, PUT, PATCH, DELETE, OPTIONS\r\nAccess-Control-Allow-Headers: Authorization, Content-Type, X-Request-ID, X-Requested-With, X-CSRF-Token\r\nAccess-Control-Allow-Credentials: true\r\n",
    orig
));
```
In the `OPTIONS` handler, `Access-Control-Allow-Headers` omits `X-Requested-With` and `X-CSRF-Token`, and `Access-Control-Allow-Credentials: true` is entirely absent. Under the W3C Fetch specification, any browser executing a cross-origin preflight for a credentialed request (`credentials: 'include'`) with custom headers will reject the preflight and fail the request.

In `control_center/csrf.rs:53-59`:
```rust
if let Some((_, sec_fetch_site)) = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("sec-fetch-site")) {
    if sec_fetch_site.eq_ignore_ascii_case("cross-site") {
        return Err(ControlCenterError::Forbidden(
            "Cross-site administrative requests rejected by Fetch Metadata policy".to_string(),
        ));
    }
}
```
`validate_cookie_csrf_and_origin` only blocks `cross-site`. It allows `same-site`, meaning an adversary with control of a sibling subdomain (e.g., `blog.merchantos.example.com` or user-generated hosting) can issue requests that bypass the Fetch Metadata check.

In `control_center/csrf.rs:66-78`:
```rust
.or_else(|| {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("referer"))
        .map(|(_, v)| v.trim().trim_end_matches('/'))
});
```
When `Origin` is missing and `Referer` is used, the full URL (e.g., `https://control.merchantos.example.com/admin/login`) is extracted and compared against `allowed_origins` (e.g., `https://control.merchantos.example.com`). The path suffix causes exact equality to fail, rejecting valid browser requests.

#### Exploitability & Impact
- **Impact:** Functional integration blocker: The Admin Portal cannot perform cross-origin authenticated requests against the Cloud API. In addition, allowing `same-site` leaves administrative endpoints exposed to attacks originating from sibling subdomains.
- **Verdict:** **FAIL**

---

### 3.5 AUD-M5: Legacy Desktop Control Center Authentication and Token Handling

#### Original Concern
1. Legacy Desktop Control Center persists full session tokens in `sessionStorage`.
2. Desktop Control Center supports only TOTP MFA, lacking WebAuthn parity.
3. Desktop IPC calls pass `client_ip: None`.

#### Current Implementation Analysis
- **File Reference:** `apps/desktop/src/workspaces/ControlCenterWorkspace.tsx` (lines 20–30, 140–166)
- **File Reference:** `apps/desktop/src-tauri/src/control_center/commands.rs` (lines 24–50, 188–202)

#### Code Evidence
In `ControlCenterWorkspace.tsx:21-25, 143-144`:
```typescript
const [adminToken, setAdminToken] = useState<string | null>(() => {
    return sessionStorage.getItem("cc_admin_token");
});
// ...
sessionStorage.setItem("cc_admin_token", res.token);
sessionStorage.setItem("cc_admin_profile", JSON.stringify(res.admin));
```
The raw `tok_admin_*` session token is written to `window.sessionStorage`. If an XSS vulnerability occurs within the desktop client's WebView, the full administrative session token can be exfiltrated.

In `commands.rs:24-50`:
```rust
pub fn control_center_login_inner(...) -> Result<PlatformAdminPreAuthResponse, ControlCenterError> {
    service.login(conn, input, None)
}

pub fn control_center_totp_login_inner(...) -> Result<PlatformAdminLoginResponse, ControlCenterError> {
    service.totp_login(conn, input, None)
}
```
- **Password-Only Bypass Check:** Password verification returns `PlatformAdminPreAuthResponse` (a `preauth_token`), not a full session token. Stage B TOTP (`control_center_totp_login_inner`) is mandatory to obtain a session token. No password-only bypass exists.
- **WebAuthn Support:** `commands.rs` exposes no WebAuthn login or challenge commands. An administrator whose only registered MFA factor is a WebAuthn passkey cannot log into the Desktop Control Center.
- **Client IP Handling:** `client_ip` is passed as `None`, collapsing all desktop IPC operations into the shared fallback rate-limit bucket `"unknown"`.

#### Exploitability & Impact
- **Impact:** Medium risk within the local desktop client. The token is exposed in `sessionStorage` (though confined to the Tauri WebView context). Passkey-only administrators cannot use the desktop control center workspace.
- **Verdict:** **PARTIAL PASS** (Password-only bypass is eliminated, but token storage in `sessionStorage` and lack of WebAuthn parity remain).

---

## 4. Cross-Finding Dependency Matrix

The dependencies and potential regressions among the five Medium-severity findings are detailed below:

| Finding | Related Finding | Shared Component | Dependency | Potential Regression |
|---|---|---|---|---|
| **AUD-M1** (Recovery Lifecycle) | **AUD-H2**, **AUD-H3** | `ControlCenterService`, `platform_admin_auth_challenges` | Invalidation of pre-auth tokens must occur within `complete_recovery`'s transaction. | If challenge invalidation deletes rows instead of marking `is_used = 1`, historical audit trails could lose challenge references. |
| **AUD-M2** (Session Revocation) | **AUD-H2** | `ControlCenterRepository`, `api.rs` | Requires modifying `revoke_admin_session` signature to accept `admin_id` or role. | Admin portal session listing UI must handle `403`/`404` if attempting to revoke an already revoked or non-owned session. |
| **AUD-M3** (Rate Limiting & Enumeration) | **AUD-M1**, **AUD-M2** | `rate_limit.rs`, `service.rs`, `server.rs` | `initiate_recovery` rate-limiting must incorporate client IP without breaking valid recovery on shared NATs. | Legitimate administrators behind dynamic or proxy IPs could be affected if IP parsing is too strict. |
| **AUD-M4** (CORS & CSRF) | **AUD-H1** | `cloud/server.rs`, `csrf.rs` | OPTIONS preflight headers must match allowed origins from `CloudConfig`. | If `OPTIONS` headers do not match allowed origin strings, CORS will block all Admin Portal network calls. |
| **AUD-M5** (Desktop Workspace) | **AUD-M3** | `commands.rs`, `ControlCenterWorkspace.tsx` | Passing a distinct client identifier (e.g. `"desktop-ipc"`) prevents IP bucket collision with HTTP traffic. | Modifying React token storage from `sessionStorage` to memory state will require re-authenticating upon workspace refresh. |

---

## 5. Recommended Remediation Order

The recommended sequence for addressing these findings safely without causing regressions is:

```
Step 1: AUD-M4 (CORS OPTIONS Preflight & Referer Parsing)
   └── Unblocks browser-based testing for all subsequent Admin Portal authentication flows.
Step 2: AUD-M2 (Session Revocation Scoping & Authorization)
   └── Self-contained SQL update change: add `AND admin_id = ?4` to `revoke_admin_session`.
Step 3: AUD-M1 (Recovery Lifecycle Invalidation & TOTP Preservation)
   └── Add challenge invalidation to `complete_recovery`; use `upsert_totp_preserving_mfa` in recovery.
Step 4: AUD-M3 (Rate Limiting, Status 429, & Enumeration Hardening)
   └── Add CLI/TOTP rate limits, IP+username recovery rate limits, and constant-time dummy verify on suspended.
Step 5: AUD-M5 (Desktop Workspace Token Memory State)
   └── Replace `sessionStorage` with React in-memory state; tag IPC calls with `"desktop-ipc"`.
```

### Rationale
- **Step 1 (AUD-M4) must come first:** Without correct `OPTIONS` preflight headers (`Access-Control-Allow-Credentials: true`, `X-CSRF-Token`, `X-Requested-With`), any browser testing of the web portal will be blocked by CORS regardless of backend authentication logic.
- **Step 2 (AUD-M2) is low risk and isolated:** Modifying `revoke_admin_session` requires an additive query parameter (`AND (admin_id = ?4 OR ?5 = 'PLATFORM_ADMIN')`) with immediate testability.
- **Step 3 (AUD-M1) stabilizes recovery:** Invalidation of `PRE_AUTH_LOGIN` challenges and preserving confirmed TOTP factors during recovery prevents state corruption.
- **Step 4 (AUD-M3) hardens network endpoints:** Applies rate limits and prevents enumeration across already stabilized endpoints.
- **Step 5 (AUD-M5) isolates legacy desktop:** Addresses legacy workspace token storage without affecting cloud server runtime.

---

## 6. Test Coverage Assessment

### 6.1 Existing Tests Inspected
The following test suites were inspected and verified in the codebase:
- `apps/desktop/src-tauri/tests/control_center_test.rs` (96 tests)
- `apps/desktop/src-tauri/tests/cloud_security_audit_test.rs` (44 tests)
- `apps/desktop/src-tauri/tests/cloud_auth_challenge_test.rs` (40 tests)
- `apps/desktop/src-tauri/tests/cloud_infrastructure_test.rs` (18 tests)
- `apps/desktop/src-tauri/tests/cloud_deployment_test.rs` (16 tests)
- Total existing integration tests: **214 tests** (all compiling and passing).

### 6.2 Missing Test Coverage for AUD-M1–M5
The audit identified specific gaps in the existing test suites where vulnerabilities currently pass unnoticed:
1. **AUD-M1 Gap:** No test asserts that a `PRE_AUTH_LOGIN` challenge is rejected after `complete_recovery` has run for that administrator.
2. **AUD-M1 Gap:** No test asserts that an existing confirmed TOTP remains active if `enroll_totp_via_recovery` is called and abandoned before confirmation.
3. **AUD-M2 Gap:** No test attempts cross-administrator session revocation (e.g. `padmin_support_1` calling `revoke_session_by_id` against `padmin_root_1`'s session).
4. **AUD-M3 Gap:** No test verifies the HTTP response status line for `429` (confirming `"Too Many Requests"` vs `"Unknown"`).
5. **AUD-M3 Gap:** No test asserts that `login` returns constant-time / identical status when a user is suspended versus invalid password.
6. **AUD-M4 Gap:** Existing CORS tests in `cloud_infrastructure_test.rs` check basic origin reflection but omit `OPTIONS` preflight header assertions for `Access-Control-Allow-Credentials: true` and `X-CSRF-Token`.

---

## 7. Production Deployment Blockers

Before the Platform Administration Portal can be authorized for production deployment, the following issues must be resolved:

### Security Blockers (Must Fix)
1. **AUD-M2 Cross-Admin Session Revocation:** Any administrator can revoke sessions belonging to any other administrator. Must be scoped to session owner or superadmin role.
2. **AUD-M1 Challenge Invalidation on Recovery:** `complete_recovery` must invalidate all outstanding `PRE_AUTH_LOGIN` and `WEBAUTHN_AUTH` challenges for that administrator.
3. **AUD-M1 Unconfirmed TOTP Factor Clobbering:** `enroll_totp_via_recovery` must not overwrite an existing confirmed TOTP authenticator until the replacement OTP code is confirmed.
4. **AUD-M3 Remote Recovery DoS:** `initiate_recovery` rate-limiting must incorporate client IP to prevent an unauthenticated attacker from locking out the administrator's emergency recovery.

### Functional Integration Blockers (Must Fix for Web Portal)
1. **AUD-M4 CORS OPTIONS Preflight Headers:** `OPTIONS` preflight must return `Access-Control-Allow-Credentials: true` and allow `X-Requested-With` and `X-CSRF-Token`. Without this, cross-origin web portal requests fail at the browser level.
2. **AUD-M4 Referer URL Parsing:** `validate_cookie_csrf_and_origin` must parse the scheme, host, and port from the `Referer` URL before checking allowed origins.

### Hardening Recommendations (Non-Blocking / Post-Merge)
1. **AUD-M3 Status Enumeration:** Defer `AdminSuspended` check until after password verification or use constant-time dummy password hashing.
2. **AUD-M3 Challenge Table Cleanup:** Schedule periodic execution of `prune_expired_challenges`.
3. **AUD-M5 Desktop Token Storage:** Move `cc_admin_token` from `sessionStorage` to React in-memory state.

---

## 8. Final Recommendation

### Status: **READY FOR REMEDIATION**

The investigation is complete. All five findings have been evaluated against the actual codebase, with exact file and line references documented. The root causes and operational mechanics of each vulnerability are fully understood, and the remediation path is clear.

Progression to Phase C2.1.3 remains **HELD**. Remediation of the Medium-severity blockers (AUD-M1 through AUD-M4) should proceed as the next development priority under explicit user authorization.

---

## 9. Development Safety Protocol & Git Integrity Confirmation

- **Audit Execution:** Strictly **READ-ONLY**. Zero modifications to source files, tests, migrations, schemas, or configurations.
- **Audit Report Path:** `docs/architecture/phase-c2-medium-findings-independent-security-audit.md`
- **Git Branch:** `main`
- **Git HEAD Commit:** `ecfdd8a76e4f0a280b187dd795b6f24ae0048ce1`
- **Staged Changes:** Exactly 0 files staged (`git diff --cached` is empty).
- **Working Tree:** All existing user modifications preserved intact.
- **Frozen Release Tag `v0.1.0`:** Commit `e247206cfbd306db1614848388d47b7140509bc4` is verified untouched.
- **Git Write Operations:** Zero Git write operations performed (`add`, `commit`, `stash`, `push`, `tag`, `reset`).
