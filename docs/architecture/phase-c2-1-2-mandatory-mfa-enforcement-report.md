# Merchant OS — Phase C2.1.2 Mandatory MFA Enforcement — Implementation & Verification Report

**Document ID:** `PHASE-C2-1-2-MANDATORY-MFA-COMPLETION-01`  
**Task Scope:** Phase C2.1.2 — Mandatory MFA Enforcement for Platform Administrator Authentication  
**Active Git Branch / Baseline:** `main` | Frozen Release Tag `v0.1.0` (`e247206cfbd306db1614848388d47b7140509bc4`)  
**Status:** **`COMPLETED & VERIFIED`**  
**Authorization Basis:** All six architectural decisions from the C2.1.2 blocker analysis were explicitly approved by the user prior to implementation.

---

## 1. Summary of Approved Architectural Decisions Implemented

| Decision | Scope | Implemented Enforcement |
| :--- | :--- | :--- |
| **Decision 1** | **First MFA Factor (Out-of-Band CLI Enrollment)** | Initial TOTP enrollment is performed strictly out-of-band via `merchant-os-cloud` CLI (`--bootstrap-admin` interactive confirmation or `--enroll-admin-totp <USERNAME>`). CSPRNG Base32 secret displayed once on terminal stdout only, encrypted at rest with AES-256-GCM (`platform_admin_totp`), and requires a valid 6-digit RFC 6238 OTP confirmation before `is_confirmed = 1`. Network login is fail-closed (`403 Forbidden`) until at least one confirmed MFA factor exists. Re-running CLI initial enrollment once any MFA factor is active is refused (`409 Conflict`). |
| **Decision 2** | **Legacy Desktop Control Center Compatibility** | Desktop IPC `control_center_login` (`control_center_login_inner`) no longer issues a `tok_admin_*` session on password alone; it returns `PlatformAdminPreAuthResponse` (`tok_preauth_*`). Added `control_center_totp_login` (`control_center_totp_login_inner`) and updated `shared/src/contracts/control_center.ts`, `control-center.service.ts`, and `ControlCenterWorkspace.tsx` for a minimal 2-stage password + TOTP IPC flow without removing Control Center. |
| **Decision 3** | **Removal of Standalone Passwordless WebAuthn** | Both `POST /api/v1/admin/auth/webauthn/login/challenge` (`generate_webauthn_login_challenge`) and `POST /api/v1/admin/auth/webauthn/login/verify` (`verify_webauthn_login`) strictly require a valid, unconsumed, unexpired `PRE_AUTH_LOGIN` token (`tok_preauth_*`) issued by Stage A password verification. Enforces `wa_challenge.admin_id == preauth_admin.id` and `passkey.admin_id == preauth_admin.id`, consumes both single-use challenges atomically, and preserves cryptographic assertion + sign-count clone checks. |
| **Decision 4** | **Restricted Emergency Recovery MFA Re-Enrollment** | `POST /api/v1/admin/auth/recovery/complete` (`complete_recovery`) resets the password, revokes all active administrator sessions, and **never** issues a full session or `Set-Cookie`. Instead it enters `MFA_ENROLLMENT_REQUIRED` and issues a 15-minute, single-use, SHA-256-hashed-at-rest `tok_recov_mfa_*` challenge in `platform_admin_recovery_mfa_challenges`. Full session issuance occurs only after establishing and confirming a new TOTP or WebAuthn factor via the 4 dedicated recovery MFA routes. |
| **Decision 5** | **Last MFA Factor Deletion & Overwrite Protection** | `delete_authenticator` strictly blocks (`400 BadRequest`) deleting `"totp"` or a passkey if doing so would leave `0` active confirmed MFA factors (unconfirmed TOTP does not count). Authenticated `enroll_totp` also blocks overwriting a sole confirmed TOTP when `passkey_count == 0` so an admin cannot silently downgrade to 0 confirmed factors. |
| **Decision 6** | **Narrowly Scoped Test Fixture Alignment** | Updated test fixtures across `control_center_test.rs`, `cloud_security_audit_test.rs`, `cloud_auth_challenge_test.rs`, `cloud_bootstrap_test.rs`, `cloud_pairing_flow_test.rs`, and `hybrid_operator_auth_test.rs` to authenticate via genuine 2-stage cryptographic MFA (zero bypasses) and added comprehensive C2.1.2 security & HTTP regression tests. |

---

## 2. Initial Out-of-Band CLI MFA Enrollment Architecture (Decision 1)

- **CLI Entry Points** ([`cloud_server.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/bin/cloud_server.rs)):
  - **Interactive `--bootstrap-admin <USERNAME>`:** Immediately after sole-admin bootstrap succeeds on an interactive TTY, runs out-of-band initial TOTP enrollment, prints the CSPRNG Base32 secret and `otpauth://` URI once on stdout, and prompts up to 3 attempts for a valid 6-digit OTP confirmation. Non-interactive piped bootstrap runs preserve deterministic automation compatibility and print an explicit notice that network login remains blocked until `merchant-os-cloud --enroll-admin-totp <USERNAME>` is confirmed.
  - **Dedicated `--enroll-admin-totp <USERNAME>`:** Accepts password via masked interactive terminal prompt or `--password-stdin`, and confirmation OTP via interactive prompt or `--totp-code-stdin`.
- **Secret Handling Safeguards:**
  - Rejects unexpected positional arguments (never accepts passwords, TOTP secrets, or OTP codes on the command line).
  - Explicitly rejects and scrubs forbidden environment variables (`MERCHANT_OS_TOTP_CODE`, `MERCHANT_OS_BOOTSTRAP_TOTP_CODE`, `MERCHANT_OS_TOTP_SECRET`).
  - Secret is never written to logs, stderr, audit details, or browser JSON responses, and is stored exclusively as AES-256-GCM ciphertext (`nonce_hex:ciphertext_hex`) in `platform_admin_totp`.
  - One-time enrollment invariant: [`initiate_cli_initial_totp_enrollment`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs) refuses with `409 Conflict` once the administrator has any confirmed TOTP or registered passkey.

---

## 3. Two-Stage Authentication Flow & Challenge Lifecycle

```text
Stage A: Password Verification
  POST /api/v1/admin/auth/login  (or Desktop IPC control_center_login)
    ├─ Rate-limited per client IP (login:ip:<ip>)
    ├─ Verifies active admin + Argon2id password hash
    ├─ Checks count_active_mfa_factors() >= 1  ──(if 0)──> 403 Forbidden (ADMIN_AUTH_BLOCKED_NO_MFA)
    ├─ Creates 0 platform_admin_sessions rows; emits NO Set-Cookie
    └─ Issues 5-minute, single-use, identity-bound tok_preauth_* (SHA-256 hashed in platform_admin_auth_challenges, type PRE_AUTH_LOGIN)
       Returns PlatformAdminPreAuthResponse { authStatus: "MFA_REQUIRED", preauthToken, expiresInSeconds: 300, allowedMethods }

Stage B1: TOTP MFA Completion
  POST /api/v1/admin/auth/totp/login  (or Desktop IPC control_center_totp_login)
    ├─ Rate-limited per client IP (totp:<ip>)
    ├─ Requires valid, unused, unexpired tok_preauth_* (direct username+password bypass removed)
    ├─ Decrypts AES-256-GCM secret, verifies RFC 6238 6-digit OTP & strict anti-replay last_used_timestep
    ├─ Atomically consumes PRE_AUTH_LOGIN challenge + advances last_used_timestep
    └─ Calls private issue_admin_session() -> 12h tok_admin_* session (HTTP: HttpOnly __Host-cc_admin_session Set-Cookie only; JSON omits raw token & hashes)

Stage B2: WebAuthn MFA Completion
  POST /api/v1/admin/auth/webauthn/login/challenge
    ├─ Requires valid tok_preauth_* (standalone username/passwordless flow removed -> 401)
    ├─ Verifies admin owns >= 1 passkey
    └─ Issues single-use WEBAUTHN_AUTH challenge bound to admin.id
  POST /api/v1/admin/auth/webauthn/login/verify
    ├─ Requires valid tok_preauth_* + matching WEBAUTHN_AUTH challenge (challenge.admin_id == preauth_admin.id)
    ├─ Atomically consumes WEBAUTHN_AUTH challenge before cryptographic check (prevents oracle retries)
    ├─ Verifies passkey.admin_id == preauth_admin.id, clientDataJSON ceremony/origin/challenge, RP ID hash, UP flag, ES256/EdDSA signature, and strict sign_count advance
    ├─ Atomically consumes PRE_AUTH_LOGIN challenge
    └─ Calls private issue_admin_session() -> 12h tok_admin_* session (HttpOnly __Host-cc_admin_session Set-Cookie only)
```

- **Sole Session Issuance Gate:** All `tok_admin_*` sessions are minted exclusively through the private helper [`ControlCenterService::issue_admin_session`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs), reachable only after Stage B MFA completion (`totp_login`, `verify_webauthn_login`) or recovery MFA re-enrollment confirmation (`confirm_totp_via_recovery`, `verify_webauthn_register_via_recovery`).
- **Token Domain Isolation:**
  - `ControlCenterService::validate_session` explicitly rejects `tok_preauth_*`, `tok_recov_*`, `tok_recov_mfa_*`, and merchant tokens with `403 Forbidden`.
  - `CloudApiRouter::authenticate_request` explicitly rejects `tok_admin_*`, `tok_preauth_*`, `tok_recov_*`, and `tok_recov_mfa_*` on merchant endpoints with `403 Forbidden`.

---

## 4. Emergency Recovery MFA Re-Enrollment & Last-Factor Policy

- **Recovery Flow (Decision 4):**
  1. `POST /api/v1/admin/auth/recovery/verify` validates and consumes a single-use emergency recovery code and issues a 15-minute `tok_recov_*` challenge.
  2. `POST /api/v1/admin/auth/recovery/complete` validates and consumes `tok_recov_*`, updates the Argon2id password hash, revokes **all** existing active `platform_admin_sessions`, invalidates any prior recovery MFA challenges, and issues a 15-minute single-use `tok_recov_mfa_*` challenge (SHA-256 hashed in `platform_admin_recovery_mfa_challenges`). Emits **no** session and **no** `Set-Cookie`; returns `{ authStatus: "MFA_ENROLLMENT_REQUIRED", recoveryMfaToken, expiresInSeconds: 900, allowedEnrollmentMethods: ["totp", "webauthn"], message }`.
  3. Administrator completes MFA re-enrollment using one of:
     - `POST /api/v1/admin/auth/recovery/totp/enroll` -> `POST /api/v1/admin/auth/recovery/totp/confirm`
     - `POST /api/v1/admin/auth/recovery/webauthn/register/challenge` -> `POST /api/v1/admin/auth/recovery/webauthn/register/verify`
  4. Only upon successful cryptographic confirmation is `tok_recov_mfa_*` atomically consumed and a new 12-hour `tok_admin_*` session issued via `HttpOnly` `__Host-cc_admin_session` cookie.
- **Last-Factor Deletion & Overwrite Protection (Decision 5):**
  - `count_active_mfa_factors` counts registered `platform_admin_passkeys` plus confirmed (`is_confirmed = 1`) `platform_admin_totp` rows.
  - `delete_authenticator` rejects deleting `"totp"` if it is confirmed and `passkey_count == 0`, and rejects deleting a passkey if `passkey_count <= 1 && !has_confirmed_totp`.
  - `enroll_totp` rejects overwriting a confirmed TOTP secret when `passkey_count == 0`.

---

## 5. Inventory of Platform-Admin Authentication Entry Points Inspected & Secured

| Entry Point | File | Status |
| :--- | :--- | :--- |
| `POST /api/v1/admin/auth/login` | [`apps/desktop/src-tauri/src/cloud/api.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs) | Secured: Stage A pre-auth only, no `Set-Cookie`, no session |
| `POST /api/v1/admin/auth/totp/login` | [`apps/desktop/src-tauri/src/cloud/api.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs) | Secured: requires `preauthToken` + valid non-replayed TOTP -> cookie-only session |
| `POST /api/v1/admin/auth/webauthn/login/challenge` | [`apps/desktop/src-tauri/src/cloud/api.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs) | Secured: requires `preauthToken` (passwordless removed) |
| `POST /api/v1/admin/auth/webauthn/login/verify` | [`apps/desktop/src-tauri/src/cloud/api.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs) | Secured: requires `preauthToken` + challenge/credential admin binding -> cookie-only session |
| `POST /api/v1/admin/auth/recovery/verify` & `/complete` | [`apps/desktop/src-tauri/src/cloud/api.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs) | Secured: `/complete` revokes all sessions, returns `MFA_ENROLLMENT_REQUIRED` + `tok_recov_mfa_*` only |
| `POST /api/v1/admin/auth/recovery/{totp/enroll,totp/confirm,webauthn/register/challenge,webauthn/register/verify}` | [`apps/desktop/src-tauri/src/cloud/api.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs) | Added: restricted `tok_recov_mfa_*` re-enrollment routes; full session issued only after MFA confirmation |
| `DELETE /api/v1/admin/auth/authenticators/:id` & `POST /api/v1/admin/auth/totp/enroll` | [`apps/desktop/src-tauri/src/control_center/service.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs) | Secured: minimum 1 confirmed MFA factor invariant enforced |
| `merchant-os-cloud --bootstrap-admin` & `--enroll-admin-totp` | [`apps/desktop/src-tauri/src/bin/cloud_server.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/bin/cloud_server.rs) | Secured: out-of-band initial TOTP enrollment with one-time confirmation & zero secret leakage |
| Desktop IPC `control_center_login` & `control_center_totp_login` | [`apps/desktop/src-tauri/src/control_center/commands.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/commands.rs) | Secured: password-only IPC never returns full session; 2-stage TOTP IPC registered in [`lib.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/lib.rs) |
| Desktop UI Control Center | [`apps/desktop/src/workspaces/ControlCenterWorkspace.tsx`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src/workspaces/ControlCenterWorkspace.tsx) | Updated: minimal 2-stage password -> TOTP form; `pendingPreauthToken` kept strictly in React memory |

---

## 6. Additive Migration (`0018_step28_mandatory_mfa_enforcement`) & Rollback

- **SQL Migration:** [`database/migrations/0018_step28_mandatory_mfa_enforcement.sql`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0018_step28_mandatory_mfa_enforcement.sql)
- **Rust Migration Version:** `MIGRATION_VERSION_V19` (`MIGRATION_SQL_V19`) in [`apps/desktop/src-tauri/src/db/migration.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/db/migration.rs), applied solely in `run_control_center_migrations` (desktop V1 `run_migrations` remains unchanged at its 27-table baseline, verified by `hardening_stress_test`).
- **Drizzle Schema Mirror:** `platformAdminRecoveryMfaChallenges` in [`database/src/schema/control_center.ts`](file:///c:/Users/adity/Merchant%20OS/database/src/schema/control_center.ts).
- **Schema Details:** Creates additive table `platform_admin_recovery_mfa_challenges (id, admin_id REFERENCES platform_admins(id) ON DELETE CASCADE, challenge_token_hash UNIQUE, expires_at, is_used, used_at, created_at)` and 3 indexes (`idx_pa_recov_mfa_token_hash`, `idx_pa_recov_mfa_admin_id`, `idx_pa_recov_mfa_expires_at`). Preserves all existing tables and rows; strictly idempotent (`CREATE TABLE IF NOT EXISTS` / `CREATE INDEX IF NOT EXISTS`).
- **Rollback Considerations:** Because migration `0018` is purely additive, rolling back schema state requires only `DROP TABLE IF EXISTS platform_admin_recovery_mfa_challenges;` (and deleting the `0018_step28_mandatory_mfa_enforcement` tracking row in `_migrations` if rolling back binary versions). No existing rows in `platform_admins`, `platform_admin_sessions`, `platform_admin_passkeys`, or `platform_admin_totp` are altered or dropped.

---

## 7. Exact Files Created & Modified

### Created
- [`database/migrations/0018_step28_mandatory_mfa_enforcement.sql`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0018_step28_mandatory_mfa_enforcement.sql)

### Modified — Production, Schema & Contracts
- [`apps/desktop/src-tauri/src/db/migration.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/db/migration.rs)
- [`database/src/schema/control_center.ts`](file:///c:/Users/adity/Merchant%20OS/database/src/schema/control_center.ts)
- [`apps/desktop/src-tauri/src/control_center/models.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/models.rs)
- [`apps/desktop/src-tauri/src/control_center/repository.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs)
- [`apps/desktop/src-tauri/src/control_center/service.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs)
- [`apps/desktop/src-tauri/src/control_center/commands.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/commands.rs)
- [`apps/desktop/src-tauri/src/cloud/api.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs)
- [`apps/desktop/src-tauri/src/bin/cloud_server.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/bin/cloud_server.rs)
- [`apps/desktop/src-tauri/src/lib.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/lib.rs)
- [`shared/src/contracts/control_center.ts`](file:///c:/Users/adity/Merchant%20OS/shared/src/contracts/control_center.ts)
- [`apps/desktop/src/services/control-center.service.ts`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src/services/control-center.service.ts)
- [`apps/desktop/src/workspaces/ControlCenterWorkspace.tsx`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src/workspaces/ControlCenterWorkspace.tsx)

### Modified — Tests & Documentation
- [`apps/desktop/src-tauri/tests/control_center_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/control_center_test.rs)
- [`apps/desktop/src-tauri/tests/cloud_security_audit_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/cloud_security_audit_test.rs)
- [`apps/desktop/src-tauri/tests/cloud_auth_challenge_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/cloud_auth_challenge_test.rs)
- [`apps/desktop/src-tauri/tests/cloud_bootstrap_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/cloud_bootstrap_test.rs)
- [`apps/desktop/src-tauri/tests/cloud_pairing_flow_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/cloud_pairing_flow_test.rs)
- [`apps/desktop/src-tauri/tests/hybrid_operator_auth_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/hybrid_operator_auth_test.rs)
- [`docs/architecture/phase-c2-1-2-mandatory-mfa-enforcement-report.md`](file:///c:/Users/adity/Merchant%20OS/docs/architecture/phase-c2-1-2-mandatory-mfa-enforcement-report.md) *(this report)*

---

## 8. Executed Verification Commands & Actual Results

All verification commands below were executed sequentially against the final saved state:

| # | Command | Exit Code | Observed Result |
| :---: | :--- | :---: | :--- |
| 1 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test control_center_test` | `0` | **85 passed, 0 failed** (includes 7 new C2.1.2 security tests covering real CLI binary `--enroll-admin-totp` end-to-end, password-only zero-session invariant, preauth lifecycle, WebAuthn password binding & cross-admin isolation, recovery TOTP + WebAuthn re-enrollment, last-factor deletion/overwrite prevention, Desktop IPC bypass prevention, and migration `0018` idempotency) |
| 2 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test cloud_security_audit_test` | `0` | **39 passed, 0 failed** (includes real TCP HTTP `test_http_c2_1_2_mandatory_mfa_enforcement_and_bypass_prevention` + updated C2.1.1 cookie/header confidentiality tests) |
| 3 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test cloud_infrastructure_test --test cloud_deployment_test` | `0` | **`cloud_deployment_test`: 16 passed, 0 failed**; **`cloud_infrastructure_test`: 18 passed, 0 failed** |
| 4 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test cloud_auth_challenge_test --test cloud_bootstrap_test --test cloud_pairing_flow_test --test hybrid_operator_auth_test --test hardening_stress_test` | `0` | **`cloud_auth_challenge_test`: 40/40**; **`cloud_bootstrap_test`: 13/13**; **`cloud_pairing_flow_test`: 12/12**; **`hardening_stress_test`: 13/13**; **`hybrid_operator_auth_test`: 31/31** (all 0 failed) |
| 5 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --no-run` | `0` | All Rust library, binary, and integration test targets compiled cleanly |
| 6 | `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --bins` | `0` | Both `desktop` and `merchant-os-cloud` binaries checked cleanly with 0 warnings and 0 errors |
| 7 | `cmd /c "npm run build --workspace=@merchant-os/shared && npm run typecheck && npm run portal:typecheck && npm run portal:test && npm run portal:build && npm test"` | `0` | `@merchant-os/shared` built cleanly; all 5 workspace typechecks passed (`shared`, `database`, `desktop`, `admin-portal`, `tests`); `portal:typecheck` passed; `portal:test` **10/10 passed**; `portal:build` succeeded (`2.41s`); `npm test` **10/10** (`admin-portal`) + **24/24** (`@merchant-os/tests`) passed |

---

## 9. Remaining Operational Notes & Limitations

- **Production TOTP Encryption Key:** Production deployments (`MERCHANT_OS_ENV=production`) must supply a valid 32-byte `MOS_TOTP_ENCRYPTION_KEY` (already enforced fail-closed by `CloudConfig::validate()`).
- **Standalone Admin Portal UI Integration:** `apps/admin-portal` remains at its Phase C1 foundation (typed API client + placeholder pages). Its interactive 2-stage login, TOTP/WebAuthn verification, and recovery MFA re-enrollment UI flows are scoped to Phase C2.2 and will directly consume the hardened C2.1.2 endpoints documented above.
- **Legacy Desktop Control Center:** Retained intact with minimal 2-stage password + TOTP IPC support per Decision 2; scheduled for retirement in Phase D.

---

## 10. Safety Protocol Confirmations

- **Existing Desktop Control Center intact:** Confirmed — compiles, typechecks, and operates via the hardened 2-stage MFA IPC flow without removal.
- **Merchant / POS functionality unaffected:** Confirmed — desktop V1 27-table baseline (`hardening_stress_test` 13/13), merchant auth/pairing/sync suites, and `@merchant-os/tests` (24/24) all pass; merchant/admin token isolation enforced in both directions.
- **C2.1.1 session confidentiality preserved:** Confirmed — raw `tok_admin_*` tokens are still delivered exclusively via `HttpOnly`, `Secure`, `SameSite=Strict`, `__Host-cc_admin_session` cookies over HTTP and never appear in HTTP JSON bodies or error responses; password/session/TOTP/challenge hashes remain redacted.
- **Environment & secrets safety:** Confirmed — `.env.local` and `.env.cloud*` were never overwritten, and no secrets, passwords, TOTP secrets, or keys were printed or logged.
- **No unauthorized Git operations occurred:** Confirmed — no `git add`, `commit`, `push`, `tag`, `reset`, or destructive commands were executed (`git diff --cached --name-only` is empty).
- **Frozen `v0.1.0` untouched:** Confirmed — `git rev-parse v0.1.0` remains `e247206cfbd306db1614848388d47b7140509bc4`.
