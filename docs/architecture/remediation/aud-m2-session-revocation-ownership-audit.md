# Security Audit Report: AUD-M2 — Session Revocation Ownership Enforcement

**Task Reference:** AUD-M2 Security Investigation — Platform Administrator Session Revocation Ownership  
**Date:** November 22, 2026  
**Auditor:** DeepMind Antigravity Security Agent  
**Scope:** Control Center Platform Admin Service & Repository (`apps/desktop/src-tauri/src/control_center/`, `apps/desktop/src-tauri/src/cloud/`)  
**Audit Finding Status:** **CONFIRMED**  
**Final Audit Verdict:** **FAIL** — Cross-admin session revocation is possible.

---

## 1. Executive Summary

An independent security investigation of finding **AUD-M2** was conducted on the Merchant OS codebase. The audit inspected the complete call chain from the HTTP/1.1 endpoint through the API router, service layer, repository, SQLite queries, and test coverage.

The finding is **CONFIRMED**:
1. In `apps/desktop/src-tauri/src/control_center/service.rs` (line 2776), `revoke_session_by_id` receives the authenticated caller's `admin_id: &str`, but completely discards it when invoking the repository.
2. In `apps/desktop/src-tauri/src/control_center/repository.rs` (line 277), `revoke_admin_session` executes an un-scoped SQL query:
   ```sql
   UPDATE platform_admin_sessions SET status = 'REVOKED', revoked_at = ?1, updated_at = ?2 WHERE id = ?3
   ```
   This query filters solely by session ID (`WHERE id = ?3`) and contains no `admin_id` ownership constraint.
3. In `apps/desktop/src-tauri/src/cloud/api.rs` (lines 1721–1742), any authenticated platform administrator (including lower-privileged roles such as `PLATFORM_SUPPORT`) can issue `POST /api/v1/admin/auth/sessions/:id/revoke` or `DELETE /api/v1/admin/auth/sessions/:id` specifying any arbitrary session ID. The system revokes the target session regardless of who owns it, immediately terminating the target administrator's active session.
4. Furthermore, if a non-existent or foreign session ID is submitted, the repository ignores the zero-row update count, returns `Ok(())`, and the service logs a false `ADMIN_SESSION_REVOKED` audit event while returning `200 OK` (`"Session ... revoked successfully"`).

---

## 2. Root Cause Analysis

The flaw originates from an incomplete ownership contract between the Control Center service layer and repository:

1. **Parameter Discard in Service Layer:**
   `ControlCenterService::revoke_session_by_id` accepts `admin_id: &str`:
   ```rust
   // apps/desktop/src-tauri/src/control_center/service.rs:2776-2799
   pub fn revoke_session_by_id(
       &self,
       conn: &Connection,
       admin_id: &str,
       session_id: &str,
       client_ip: Option<&str>,
   ) -> Result<(), ControlCenterError> {
       let now = crypto::now_iso();
       self.repo
           .revoke_admin_session(conn, session_id, &now, &now)?; // <--- admin_id DISCARDED

       self.record_audit(
           conn,
           "PLATFORM",
           Some(admin_id),
           "ADMIN_SESSION_REVOKED",
           "PLATFORM_SESSION",
           Some(session_id),
           Some("Platform admin session revoked by operator"),
           client_ip,
       );

       Ok(())
   }
   ```
   The `admin_id` parameter was supplied by `CloudApiRouter` from trusted session validation (`&admin_ctx.admin.id`), but was only used as the actor in `self.record_audit(...)`.

2. **Un-scoped Repository Method:**
   `ControlCenterRepository::revoke_admin_session`:
   ```rust
   // apps/desktop/src-tauri/src/control_center/repository.rs:277-289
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
   The SQL query matches any row where `id = ?3`. Because session IDs in SQLite table `platform_admin_sessions` are primary keys, updating by `id = ?3` revokes whichever administrator owns that session.

3. **Comparison with Sibling Methods:**
   Directly above `revoke_session_by_id` is `delete_authenticator` (`control_center/service.rs:2735–2753`), which correctly enforces ownership before deleting passkeys:
   ```rust
   if passkey.admin_id != admin_id {
       return Err(ControlCenterError::Unauthorized(
           "Passkey does not belong to administrator".to_string(),
       ));
   }
   self.repo.delete_passkey_preserving_mfa(conn, authenticator_id, admin_id)?;
   ```
   `revoke_session_by_id` omitted this ownership check.

---

## 3. Complete Call-Path Analysis

All call paths capable of revoking an administrator session were inspected:

### Call Path 1: `revoke_session_by_id` (Vulnerable Endpoint)
- **Initiator:** Authenticated Platform Administrator (`PLATFORM_ADMIN` or `PLATFORM_SUPPORT`).
- **Entry Point:** HTTP `POST /api/v1/admin/auth/sessions/:id/revoke` or `DELETE /api/v1/admin/auth/sessions/:id`.
- **Router:** [`apps/desktop/src-tauri/src/cloud/api.rs:1721-1742`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L1721-L1742).
- **Service:** [`apps/desktop/src-tauri/src/control_center/service.rs:2776-2799`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L2776-L2799).
- **Repository:** [`apps/desktop/src-tauri/src/control_center/repository.rs:277-289`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs#L277-L289).
- **Status:** **VULNERABLE.** Discards `admin_id`. Cross-admin revocation is permitted.

### Call Path 2: `logout_platform_admin` (Self-Logout)
- **Initiator:** Authenticated Platform Administrator logging out their current session.
- **Entry Point:** HTTP `POST /api/v1/admin/auth/logout`.
- **Router:** [`apps/desktop/src-tauri/src/cloud/api.rs:1250-1262`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L1250-L1262).
- **Service:** [`apps/desktop/src-tauri/src/control_center/service.rs:1040-1077`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1040-L1077).
- **Flow:** Hashes the bearer token presented in the request (`crypto::hash_cloud_token(token)`), retrieves the specific session record from `platform_admin_sessions WHERE session_token_hash = ?1`, and revokes that session ID.
- **Status:** **SECURE.** A caller can only revoke the specific session whose secret token they possess.

### Call Path 3: `authenticate_platform_admin` (Opportunistic Expiration Cleanup)
- **Initiator:** Internal system check during bearer token validation (`validate_session`).
- **Service:** [`apps/desktop/src-tauri/src/control_center/service.rs:1134-1144`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1134-L1144).
- **Flow:** If `crypto::is_expired(&session.expires_at)` is true, marks that specific session as `REVOKED`.
- **Status:** **SECURE.** Internal lifecycle transition for an already-expired token.

### Call Path 4: `complete_emergency_recovery` (Recovery Session Scrubbing)
- **Initiator:** Platform Administrator completing Step 2 emergency password recovery with MFA re-enrollment.
- **Service:** [`apps/desktop/src-tauri/src/control_center/service.rs:2327-2328`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L2327-L2328).
- **Repository:** [`apps/desktop/src-tauri/src/control_center/repository.rs:291-302`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs#L291-L302):
  ```sql
  UPDATE platform_admin_sessions SET status = 'REVOKED', revoked_at = ?1, updated_at = ?1 WHERE admin_id = ?2 AND status = 'ACTIVE'
  ```
- **Status:** **SECURE.** Strictly scoped to `WHERE admin_id = ?2`.

### Call Path 5: Merchant Account Sessions (Separate Boundary)
- **Service:** [`apps/desktop/src-tauri/src/cloud/service.rs:320-350`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/service.rs#L320-L350).
- **Status:** Operates on the distinct SQLite table `cloud_sessions`. Fully isolated from `platform_admin_sessions`.

---

## 4. Verification Checklist & Detailed Answers

| # | Question | Finding | Evidence & Details |
|---|---|---|---|
| **1** | Does `revoke_session_by_id` actually discard `admin_id`? | **YES** | [`control_center/service.rs:2776-2785`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L2776-L2785). The method signature accepts `admin_id: &str`, but calls `self.repo.revoke_admin_session(conn, session_id, &now, &now)`. `admin_id` is only passed to `record_audit`. |
| **2** | Does the repository update sessions using only the session ID? | **YES** | [`control_center/repository.rs:284-287`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs#L284-L287). The SQL statement is `UPDATE platform_admin_sessions SET status = 'REVOKED', revoked_at = ?1, updated_at = ?2 WHERE id = ?3`. |
| **3** | Can an authenticated administrator revoke another administrator's session? | **YES** | Any valid administrator session token can call `POST /api/v1/admin/auth/sessions/:id/revoke` with any session ID in the database. The session's `status` is set to `REVOKED`, instantly invalidating the victim's session. |
| **4** | Can an ordinary merchant account or merchant token reach this operation? | **NO** | [`cloud/api.rs:1211-1221`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L1211-L1221) strictly denies merchant tokens with `403 FORBIDDEN: "Merchant sessions cannot access administrative endpoints"`. Unauthenticated requests receive `401 UNAUTHORIZED`. |
| **5** | Is the target session's ownership verified against trusted authenticated identity? | **NO** | Zero checks verify that `session.admin_id == admin_ctx.admin.id`. |
| **6** | Are role and privilege decisions derived from trusted server-side state? | **YES (partially)** | `admin_ctx` is securely derived from the verified bearer token / session cookie. However, `revoke_session_by_id` performs **no** role check and **no** ownership check, allowing even `PLATFORM_SUPPORT` to revoke `PLATFORM_ADMIN` sessions. |
| **7** | Can a caller manipulate an `admin_id`, role, or privilege field to bypass authorization? | **NO** | The caller cannot alter `admin_ctx.admin.id` (server-derived). However, because authorization is missing entirely, no parameter manipulation is required to exploit the flaw. |
| **8** | Are revoked, expired, or nonexistent sessions handled consistently? | **INCONSISTENT** | If `session_id` does not exist or is already revoked, `conn.execute` returns 0 rows affected. `revoke_admin_session` ignores the row count and returns `Ok(())`. The API returns `200 OK` (`"Session ... revoked successfully"`), and `record_audit` logs a false revocation event. |
| **9** | Does the operation reveal whether another administrator's session exists? | **NO (currently)** | Because the endpoint currently returns `200 OK` for both valid and non-existent session IDs, the HTTP response body does not currently leak existence. However, the side effect (disrupting a peer admin) is severe. |
| **10** | Are audit events recorded correctly without exposing tokens or hashes? | **DEFECTIVE** | Audit logs record `actor_user_id: Some(admin_id)` and `entity_id: Some(session_id)`. Raw tokens and hashes are not exposed. However, the audit record falsely asserts that `admin_id`'s own session was revoked and logs phantom revocations for non-existent session IDs. |

---

## 5. Security Boundary & Threat Analysis

### 5.1 Concrete Exploit Scenarios

1. **Denial of Service (Admin Disruption):**
   In an organization with multiple administrators, a malicious or compromised operator (or lower-tier `PLATFORM_SUPPORT` admin) obtains a peer or senior administrator's session ID (e.g. from the audit log endpoint `GET /api/v1/admin/audit-logs`, system logs, or predictable generation). The attacker sends:
   ```http
   POST /api/v1/admin/auth/sessions/pasess_target_admin_123/revoke HTTP/1.1
   Host: cloud.merchantos.local
   Authorization: Bearer tok_admin_attacker
   ```
   The cloud server responds:
   ```json
   {
     "success": true,
     "message": "Session pasess_target_admin_123 revoked successfully"
   }
   ```
   The target administrator's active session is immediately updated to `status = 'REVOKED'`. The victim's next API request returns `401 Unauthorized: "Platform admin session has been revoked"`.

2. **Privilege Inversion:**
   `PLATFORM_SUPPORT` accounts have restricted permissions (cannot provision merchants or modify account statuses). However, a `PLATFORM_SUPPORT` account can revoke the active sessions of all senior `PLATFORM_ADMIN` operators, locking them out of the Control Center while administrative tasks are underway.

### 5.2 Superadmin Bypass / Dangerous Pattern Warning

The audit prompt specifically warned:
> *"Do not introduce a caller-controlled Superadmin bypass. In particular, do not assume that SQL such as `WHERE admin_id = ? OR ? = 'PLATFORM_ADMIN'` is safe."*

**Analysis:**
1. `/api/v1/admin/auth/sessions/:id` is an **account self-management endpoint** under `/api/v1/admin/auth/`, alongside `/login`, `/session`, `/logout`, and `/authenticators`. It exists solely for an administrator to manage their own sessions (e.g. revoking a session from another workstation or device).
2. It is **not** an administrative user management tool. Merchant OS provides no business requirement or API endpoint for one administrator to selectively revoke individual sessions belonging to another administrator by session ID.
3. Allowing `WHERE admin_id = ? OR ? = 'PLATFORM_ADMIN'` would:
   - Conflate self-service authentication management with platform operator management.
   - Introduce severe cross-superadmin disruption risk (`PLATFORM_ADMIN` A could kick `PLATFORM_ADMIN` B).
   - Risk injection or logical bypass if role parameters are incorrectly evaluated.
4. **Conclusion:** Ownership must be **strictly enforced** across all roles: an administrator may only revoke sessions where `session.admin_id == authenticated_admin.id`.

---

## 6. Existing Test Coverage & Verification Gaps

Inspection of all test suites revealed:
- `apps/desktop/src-tauri/tests/control_center_test.rs`:
  Lines 4064–4079 (`test_phase_b_session_introspection_and_selective_revocation`) test selective revocation:
  ```rust
  let session_id = &login_res.session.id;
  let revoke_req = CloudApiRequest {
      method: "POST".to_string(),
      path: format!("/api/v1/admin/auth/sessions/{}/revoke", session_id),
      token: Some(format!("Bearer {}", login_res.token)),
      body: None,
      client_ip: None,
  };
  let revoke_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &revoke_req);
  assert_eq!(revoke_resp.status_code, 200);
  ```
- **The Gap:** The test only asserts that an administrator can revoke **their own** session. It never tests:
  1. Admin A attempting to revoke Admin B's active session.
  2. A non-existent session ID returning an appropriate error (e.g. 404 Not Found) rather than 200 OK.
  3. Attempting to revoke an already-revoked session.
  4. Role boundaries between `PLATFORM_SUPPORT` and `PLATFORM_ADMIN`.

---

## 7. Minimal Safe Remediation Design

To remediate AUD-M2 safely with zero architectural churn, the following minimal, focused changes are recommended:

### 7.1 Scope Repository Revocation by `admin_id`

Update `ControlCenterRepository::revoke_admin_session` to accept `admin_id: &str` and return `Result<bool, ControlCenterError>` indicating whether an active matching row was updated:

```rust
// apps/desktop/src-tauri/src/control_center/repository.rs
pub fn revoke_admin_session(
    &self,
    conn: &Connection,
    session_id: &str,
    admin_id: &str,
    revoked_at: &str,
    updated_at: &str,
) -> Result<bool, ControlCenterError> {
    let count = conn.execute(
        "UPDATE platform_admin_sessions 
         SET status = 'REVOKED', revoked_at = ?1, updated_at = ?2 
         WHERE id = ?3 AND admin_id = ?4 AND status = 'ACTIVE'",
        params![revoked_at, updated_at, session_id, admin_id],
    )?;
    Ok(count > 0)
}
```

### 7.2 Service Layer Ownership Validation & Uniform 404 Response

Update `ControlCenterService::revoke_session_by_id`:
```rust
// apps/desktop/src-tauri/src/control_center/service.rs
pub fn revoke_session_by_id(
    &self,
    conn: &Connection,
    admin_id: &str,
    session_id: &str,
    client_ip: Option<&str>,
) -> Result<(), ControlCenterError> {
    let now = crypto::now_iso();
    let revoked = self
        .repo
        .revoke_admin_session(conn, session_id, admin_id, &now, &now)?;

    if !revoked {
        // Return uniform NotFound whether the session does not exist,
        // belongs to another administrator, or is already revoked.
        // Prevents cross-admin session existence enumeration.
        return Err(ControlCenterError::NotFound(
            "Session not found".to_string(),
        ));
    }

    self.record_audit(
        conn,
        "PLATFORM",
        Some(admin_id),
        "ADMIN_SESSION_REVOKED",
        "PLATFORM_SESSION",
        Some(session_id),
        Some("Platform admin session revoked by operator"),
        client_ip,
    );

    Ok(())
}
```

### 7.3 Align Sibling Internal Callers

Update the two internal callers in `ControlCenterService` to pass their known `session.admin_id`:
1. `logout_platform_admin` (line 1063):
   ```rust
   self.repo.revoke_admin_session(conn, &session.id, &session.admin_id, &now, &now)?;
   ```
2. `validate_session` (line 1140):
   ```rust
   let _ = self.repo.revoke_admin_session(conn, &session.id, &session.admin_id, &now, &now);
   ```

### 7.4 Security Advantages of this Design

1. **Zero Database Migrations:** Uses the existing `platform_admin_sessions.admin_id` column and index (`idx_platform_admin_sessions_admin`).
2. **Atomic Execution:** The `WHERE id = ?3 AND admin_id = ?4 AND status = 'ACTIVE'` condition executes atomically in SQLite. Zero race conditions between ownership verification and update.
3. **No Information Leakage:** Returning `404 Not Found` for non-existent, foreign, or already-revoked sessions ensures that an attacker cannot probe for valid session IDs of other administrators.
4. **Audit Integrity:** Audit records are generated **only** when an active session owned by the authenticated administrator is genuinely revoked.
5. **No Superadmin Bypass:** Avoids caller-controlled role logic. Every admin is strictly limited to their own sessions.

---

## 8. Required Regression Tests

When authorized to implement, the following test cases must be added to `apps/desktop/src-tauri/tests/control_center_test.rs`:

1. **`test_aud_m2_cross_admin_session_revocation_forbidden`:**
   - Seed two platform admins: `admin_alpha` and `admin_bravo`.
   - Log in both admins to obtain active session `sess_alpha` and `sess_bravo`.
   - `admin_alpha` issues `POST /api/v1/admin/auth/sessions/{sess_bravo}/revoke`.
   - Assert response status is `404 NOT_FOUND` (or `403 FORBIDDEN`).
   - Assert `admin_bravo`'s session remains `ACTIVE` in SQLite.
   - Assert `admin_bravo` can still successfully access `/api/v1/admin/me`.
   - Assert zero audit logs claim `sess_bravo` was revoked by `admin_alpha`.

2. **`test_aud_m2_own_session_revocation_succeeds`:**
   - `admin_alpha` issues `POST /api/v1/admin/auth/sessions/{sess_alpha}/revoke`.
   - Assert response status is `200 OK`.
   - Assert `sess_alpha` status in SQLite is `REVOKED`.
   - Subsequent requests with `sess_alpha` return `401 Unauthorized`.
   - Exactly one audit log is recorded with actor `admin_alpha` and entity `sess_alpha`.

3. **`test_aud_m2_nonexistent_or_already_revoked_session_returns_404`:**
   - `admin_alpha` attempts to revoke a non-existent session ID `pasess_bogus_9999`.
   - Assert response status is `404 NOT_FOUND`.
   - Assert zero audit logs are created for the phantom revocation.
   - `admin_alpha` re-revokes an already revoked session; assert response is `404 NOT_FOUND`.

4. **`test_aud_m2_support_admin_cannot_revoke_superadmin_session`:**
   - `PLATFORM_SUPPORT` admin attempts to revoke a `PLATFORM_ADMIN` session ID.
   - Assert request is rejected with `404 NOT_FOUND` (no ownership bypass).

---

## 9. Git Repository & Safety Status

- **Current Branch:** `main`
- **Current HEAD:** `ecfdd8a76e4f0a280b187dd795b6f24ae0048ce1`
- **Frozen Tag `v0.1.0`:** `e247206cfbd306db1614848388d47b7140509bc4` (100% frozen and intact)
- **Staged Changes:** Exactly 0 (`git diff --cached` is empty)
- **Read-Only Compliance:** This audit modified no application code, tests, schemas, migrations, or configurations.

---

## 10. Audit Conclusion & Next Steps

Finding **AUD-M2** is **CONFIRMED**: `revoke_session_by_id` permits cross-administrator session revocation because `admin_id` is discarded and the repository query lacks ownership scoping.

**Verdict:** **FAIL**

As mandated by the Safety Protocol, all investigation was strictly read-only. I am stopping here and awaiting user authorization before implementing the remediation.
