# Merchant OS — Phase C2.1.2 Post-Implementation Security Audit Report

**Document ID:** `PHASE-C2-1-2-POST-AUDIT-01`  
**Audit Type:** Independent Read-Only Post-Implementation Security Audit  
**Target Milestone:** Phase C2.1.2 — Mandatory MFA Enforcement for Platform Administrator Authentication  
**Active Git Branch / Baseline:** `main` | Frozen Release Tag `v0.1.0` (`e247206cfbd306db1614848388d47b7140509bc4`)  
**Audit Date:** 2026-11-18  
**Overall Security Verdict:** **`STOP / REMEDIATION REQUIRED BEFORE C2.1.3`** *(4 High, 5 Medium, 2 Low findings; Core password-only login bypass elimination is verified PASS, but High-severity concurrency/WebAuthn/recovery-token-storage defects must be remediated and re-verified before progressing to C2.1.3.)*

> [!CAUTION]
> **Progression Gate Recommendation:** **Do NOT proceed to Phase C2.1.3** until the four **High-severity** findings (`AUD-H1` through `AUD-H4`) are remediated and re-verified with dedicated concurrency and HTTP regression tests.

---

## 1. Audit Scope and Methodology

This audit was conducted strictly as a **read-only** independent code and architecture verification against the latest saved files on disk. Prior implementation reports and passing test suites were **not** treated as proof of correctness.

Methodology applied:
1. Verified repository state (`git branch`, `git status -s`, `git diff --cached`, `git rev-parse v0.1.0`).
2. Performed full static symbol tracing for every administrator session/authentication primitive (`issue_admin_session`, `create_admin_session`, `create_session`, `validate_session`, `tok_admin_`, `PRE_AUTH_LOGIN`, `login`, `verify_webauthn_login`, `totp_login`, `complete_recovery`, `ensure_default_platform_admin`, `create_platform_admin`, `revoke_session_by_id`).
3. Audited control flow, cryptographic verification, transaction boundaries, concurrency semantics, rate limiting, secret handling, HTTP/cookie/CSRF enforcement, SQLite schema/migrations, and test-suite depth line by line.
4. Zero source, test, schema, migration, config, or existing documentation files were modified.

---

## 2. Initial Git State

Verified via read-only Git inspection prior to audit:
- **Active Branch:** `main`
- **Staged Changes (`git diff --cached --name-only`):** Empty (0 staged files)
- **Frozen `v0.1.0` Tag (`git rev-parse v0.1.0`):** `e247206cfbd306db1614848388d47b7140509bc4`
- **Working Tree:** Matches the C2.1.2 implementation state (19 tracked modified/deleted files + untracked Phase 1 / Phase A / Phase B / Phase C1 / C2.1.2 files including `database/migrations/0018_step28_mandatory_mfa_enforcement.sql`). No unexpected external or unauthorized modifications were observed.

---

## 3. Files and Authentication Entry Points Inspected

### Source, Schema & Frontend Files Inspected
- [`apps/desktop/src-tauri/src/control_center/service.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs) (lines 235–2505)
- [`apps/desktop/src-tauri/src/control_center/repository.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs) (lines 1–900)
- [`apps/desktop/src-tauri/src/control_center/models.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/models.rs) (lines 1–687)
- [`apps/desktop/src-tauri/src/control_center/error.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/error.rs) (lines 1–120)
- [`apps/desktop/src-tauri/src/control_center/totp.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/totp.rs) (lines 1–263)
- [`apps/desktop/src-tauri/src/control_center/webauthn.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/webauthn.rs) (lines 1–450)
- [`apps/desktop/src-tauri/src/control_center/csrf.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/csrf.rs) (lines 1–109)
- [`apps/desktop/src-tauri/src/control_center/rate_limit.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/rate_limit.rs) (lines 1–109)
- [`apps/desktop/src-tauri/src/control_center/commands.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/commands.rs) (lines 1–200)
- [`apps/desktop/src-tauri/src/cloud/api.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs) (lines 1–200, 690–1800)
- [`apps/desktop/src-tauri/src/cloud/server.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs) (lines 1–875)
- [`apps/desktop/src-tauri/src/cloud/db.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/db.rs) (lines 1–160)
- [`apps/desktop/src-tauri/src/cloud/config.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/config.rs) (lines 60–382)
- [`apps/desktop/src-tauri/src/cloud/crypto.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/crypto.rs) (lines 1–250)
- [`apps/desktop/src-tauri/src/cloud/models.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/models.rs) (lines 310–812)
- [`apps/desktop/src-tauri/src/cloud/service.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/service.rs) (lines 350–430)
- [`apps/desktop/src-tauri/src/bin/cloud_server.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/bin/cloud_server.rs) (lines 1–791)
- [`apps/desktop/src-tauri/src/db/migration.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/db/migration.rs) (lines 50–140, 400–623)
- [`database/migrations/0016_step26_platform_admin_security_hardening.sql`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0016_step26_platform_admin_security_hardening.sql)
- [`database/migrations/0017_step27_platform_admin_auth_hardening.sql`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0017_step27_platform_admin_auth_hardening.sql)
- [`database/migrations/0018_step28_mandatory_mfa_enforcement.sql`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0018_step28_mandatory_mfa_enforcement.sql)
- [`apps/desktop/src/workspaces/ControlCenterWorkspace.tsx`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src/workspaces/ControlCenterWorkspace.tsx) (lines 1–200)
- [`apps/desktop/src-tauri/tests/control_center_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/control_center_test.rs) & [`apps/desktop/src-tauri/tests/cloud_security_audit_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/cloud_security_audit_test.rs)

### Complete Administrator Authentication Entry Points Traced
- Cloud HTTP: `/api/v1/admin/auth/login`, `/logout`, `/totp/login`, `/webauthn/login/challenge`, `/webauthn/login/verify`, `/recovery/verify`, `/recovery/complete`, `/recovery/totp/enroll`, `/recovery/totp/confirm`, `/recovery/webauthn/register/challenge`, `/recovery/webauthn/register/verify`, `/session`, `/sessions/:id/revoke`, `/totp/enroll`, `/totp/verify`, `/webauthn/register/challenge`, `/webauthn/register/verify`, `/authenticators`, `/authenticators/:id`.
- Service Layer: `ControlCenterService::{login, totp_login, generate_webauthn_login_challenge, verify_webauthn_login, initiate_recovery, complete_recovery, enroll_totp_via_recovery, confirm_totp_via_recovery, generate_webauthn_register_challenge_via_recovery, verify_webauthn_register_via_recovery, initiate_cli_initial_totp_enrollment, confirm_cli_initial_totp_enrollment, validate_session, issue_admin_session, create_platform_admin, ensure_default_platform_admin}`.
- Desktop IPC: `control_center_login`, `control_center_totp_login`, `control_center_logout`, and all protected `control_center_*` commands.
- CLI Provisioning: `merchant-os-cloud --bootstrap-admin` and `merchant-os-cloud --enroll-admin-totp`.

---

## 4. CLI Initial MFA Enrollment Findings

- **PASS — CSPRNG secret generation:** `generate_totp_secret()` ([`totp.rs:65-69`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/totp.rs#L65-L69)) generates 160 bits (20 bytes) using `OsRng` and encodes to RFC 4648 Base32.
- **PASS — No secret exposure in CLI args, env vars, logs, or HTTP:** [`cloud_server.rs:120-180, 520-535`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/bin/cloud_server.rs#L520-L535) rejects unknown positional args and explicitly rejects/scrubs `MERCHANT_OS_TOTP_CODE`, `MERCHANT_OS_BOOTSTRAP_TOTP_CODE`, and `MERCHANT_OS_TOTP_SECRET`.
- **PASS — Confirmation required & network login blocked until confirmed:** `enroll_totp_secret_internal` writes `is_confirmed = 0` ([`service.rs:1641`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1641)); `login()` checks `count_active_mfa_factors` (requiring `is_confirmed == true` for TOTP) and returns `403 Forbidden` until confirmed ([`service.rs:535, 779-803`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L779-L803)).
- **PASS — One-time initial enrollment bound to verified administrator:** Both `initiate_cli_initial_totp_enrollment` (requires valid password) and `confirm_cli_initial_totp_enrollment` refuse with `409 Conflict` if `passkey_count > 0 || has_confirmed_totp` ([`service.rs:889-894, 938-943`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L889-L894)), preventing overwrite of an active factor or claiming by another identity.
- **PARTIAL (Medium / Low):**
  - `initiate_cli_initial_totp_enrollment` has no password rate limit (`AUD-M3`).
  - Interactive `--bootstrap-admin` prints the TOTP secret to `stdout` without checking `stdout().is_terminal()`, exits `0` even if all 3 OTP confirmation attempts fail (network login still stays blocked, so no MFA bypass), and does not zeroize in-memory password/secret `String`s (`AUD-L2`).

---

## 5. Password-Only Login Bypass Findings

**Overall Section Classification: PASS**

Exhaustive tracing confirms **zero reachable password-only session issuance paths** remain:
1. `ControlCenterService::issue_admin_session` ([`service.rs:541-592`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L541-L592)) is private (`fn`) and is the **sole** caller of `repo.create_admin_session` and the **sole** generator of `tok_admin_*` tokens in the entire crate.
2. Its **only 4 callers** are:
   - `verify_webauthn_login` ([`service.rs:1608`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1608)) — requires valid `PRE_AUTH_LOGIN` + valid `WEBAUTHN_AUTH` + passkey ownership + signature check.
   - `totp_login` ([`service.rs:1843`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1843)) — requires valid `PRE_AUTH_LOGIN` + confirmed TOTP + valid OTP.
   - `confirm_totp_via_recovery` ([`service.rs:2194`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L2194)) — requires valid `tok_recov_mfa_*` + valid OTP confirmation.
   - `verify_webauthn_register_via_recovery` ([`service.rs:2289`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L2289)) — requires valid `tok_recov_mfa_*` + valid WebAuthn attestation registration.
3. `ControlCenterService::login` ([`service.rs:710-853`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L710-L853)) and `POST /api/v1/admin/auth/login` ([`api.rs:745-777`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L745-L777)) never create a `platform_admin_sessions` row and never emit `Set-Cookie`.
4. Desktop Tauri IPC `control_center_login` ([`commands.rs:24-36, 188-193`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/commands.rs#L24-L36)) returns only `PlatformAdminPreAuthResponse`; Stage B requires `control_center_totp_login`.
5. Merchant/admin isolation holds bidirectionally: `validate_session` rejects `tok_cloud_*`, `tok_session_*`, `tok_preauth_*`, `tok_recov_*`, `tok_recov_mfa_*`, and arbitrary `tok_*` tokens with `403 Forbidden` ([`service.rs:1020-1039`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1020-L1039)); `dispatch_admin` rejects any merchant session ([`api.rs:1181-1190`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L1181-L1190)); and merchant `authenticate_request` rejects `tok_admin_*`, `tok_preauth_*`, `tok_recov_*`, `tok_recov_mfa_*` with `403 Forbidden` ([`api.rs:1750-1760`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L1750-L1760)).
6. Legacy public test helpers `create_platform_admin` and `ensure_default_platform_admin` exist in `service.rs` (`AUD-L1`), but neither can mint sessions or bypass mandatory MFA.

---

## 6. Pre-Authentication Challenge Findings

- **PASS — Entropy, TTL, Hash-at-Rest, Identity Binding, Token Isolation:** `tok_preauth_*` uses 256-bit `OsRng` entropy, 300-second TTL, is stored solely as SHA-256 hash in `platform_admin_auth_challenges.challenge_token` (`PRE_AUTH_LOGIN`), is bound to `admin.id`, and is strictly rejected by `validate_session` and merchant `authenticate_request`.
- **PASS — Atomic Single-Use SQL Statement for One Token:** `consume_auth_challenge` executes `UPDATE platform_admin_auth_challenges SET is_used = 1 WHERE challenge_token = ?1 AND is_used = 0` ([`repository.rs:643-653`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs#L643-L653)), and both `totp_login` and `verify_webauthn_login` check the `bool` return value. Within a single `merchant-os-cloud` process, `CloudDatabaseManager` also serializes all DB access behind `Mutex<Connection>` ([`cloud/db.rs:14, 85`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/db.rs#L14)).
- **FAIL / PARTIAL:**
  - Challenge consumption, counter/timestep update, and session creation are **not wrapped in an explicit SQLite transaction** (`AUD-H2`).
  - `complete_recovery` does **not** invalidate pre-existing active `PRE_AUTH_LOGIN` or `WEBAUTHN_AUTH` challenges (`AUD-M1`).
  - `prune_expired_challenges` ([`repository.rs:655-662`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs#L655-L662)) is never invoked automatically, and repeated Stage A / WebAuthn challenge requests can accumulate unbounded challenge rows (`AUD-M3`).

---

## 7. WebAuthn Findings

- **PASS — Mandatory Password Binding & Credential Ownership:** Standalone passwordless WebAuthn login is blocked at both router (`api.rs:832`) and service (`service.rs:1406`) levels. `verify_webauthn_login` enforces `challenge.admin_id == Some(admin.id)` and `passkey.admin_id == admin.id` ([`service.rs:1464, 1495`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1464)).
- **PASS — Cryptographic Verification & Attestation Policy:** ES256 (P-256) and EdDSA (Ed25519) signatures over `authData || SHA-256(clientDataJSON)` are cryptographically verified ([`webauthn.rs:124-179`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/webauthn.rs#L124-L179)); registration strictly requires CBOR `attestationObject` (`fmt == "none"`, empty `attStmt`, `UP` + `AT` flags, valid curve point, unique `credential_id`).
- **FAIL (HIGH — `AUD-H1`):** `CloudApiRouter::dispatch_admin` ([`api.rs:728-740`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L728-L740)) hardcodes `rp_id = "merchantos.local"` and 9 `allowed_origins` including **8 plaintext `http://localhost:*` / `http://127.0.0.1:*` origins**, completely ignoring runtime `CloudConfig::allowed_origins` in production!
- **FAIL (HIGH — `AUD-H4`):** Cloned-authenticator signature counter check ([`webauthn.rs:112`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/webauthn.rs#L112)) checks `if sign_count > 0 && sign_count <= previous_sign_count`. If `previous_sign_count > 0` and an authenticator/clone submits `sign_count == 0`, the check is bypassed and `service.rs:1605` resets the stored `sign_count` to `0`!
- **FAIL (HIGH — `AUD-H2`):** `verify_webauthn_register` ([`service.rs:1218`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1218)) discards the `bool` return value from `self.repo.consume_auth_challenge(conn, &input.challenge)?`, allowing concurrent registration requests with distinct credential IDs to reuse a single `WEBAUTHN_REG` challenge across multiple DB connections.

---

## 8. TOTP Findings

- **PASS — Secret Generation, AES-256-GCM Encryption, Production Key Fail-Closed:** 160-bit `OsRng` secret, AES-256-GCM with fresh 96-bit `OsRng` nonce, constant-time OTP comparison (`constant_time_compare`), ±1 step window, and strict fail-closed validation of `MOS_TOTP_ENCRYPTION_KEY` when `MERCHANT_OS_ENV`/`APP_ENV`/`NODE_ENV` is `production`/`prod` ([`totp.rs:218-237`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/totp.rs#L218-L237), [`config.rs:328-343`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/config.rs#L328-L343)).
- **PASS — Confirmed-Only Authentication:** `totp_login` requires `Some(t) if t.is_confirmed` ([`service.rs:1785`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1785)) and a valid `PRE_AUTH_LOGIN` token.
- **FAIL (HIGH — `AUD-H2`):** Concurrent OTP replay race across multiple `PRE_AUTH_LOGIN` tokens! `update_totp_last_used_timestep` ([`repository.rs:566-578`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs#L566-L578)) executes `UPDATE platform_admin_totp SET last_used_timestep = ?1, updated_at = ?2 WHERE admin_id = ?3` **without** `AND last_used_timestep < ?1` and without checking affected rows. Two concurrent connections using two valid `PRE_AUTH_LOGIN` tokens can both verify and succeed with the exact same 6-digit OTP.
- **PARTIAL (Medium — `AUD-M3`):** Authenticated `POST /api/v1/admin/auth/totp/verify` (`verify_and_confirm_totp`) lacks rate limiting.
- **PARTIAL (Informational/Low note on non-prod key fallback):** When `MERCHANT_OS_ENV` is unset (defaults to `development`), `resolve_totp_encryption_key` ([`totp.rs:239-244`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/totp.rs#L239-L244)) falls back to a deterministic dev hex key; if an operator mistakenly runs CLI `--enroll-admin-totp` without `MERCHANT_OS_ENV=production` and `MOS_TOTP_ENCRYPTION_KEY`, secrets are encrypted with the dev key (fails closed under production, never bypasses MFA, but causes operational lockout).

---

## 9. Emergency Recovery Findings

- **PASS — Recovery Code Entropy, Hashing, Single-Use, No Immediate Session:** 10 codes with 80 bits unbiased `OsRng` entropy (`MOS-RC-XXXX-...`), stored solely as SHA-256 hashes, atomically consumed via `WHERE id = ?2 AND is_used = 0` ([`repository.rs:189-197`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs#L189-L197)). `complete_recovery` revokes all active sessions, emits no `Set-Cookie`, creates 0 sessions, and returns `MFA_ENROLLMENT_REQUIRED` with `tok_recov_mfa_*` hashed at rest in `platform_admin_recovery_mfa_challenges`.
- **PASS — Recovery Token Domain Isolation:** Both `tok_recov_*` and `tok_recov_mfa_*` are rejected with `403 Forbidden` on ordinary admin and merchant APIs.
- **FAIL (HIGH — `AUD-H3`):** Step 1 recovery token `tok_recov_*` is stored in **plaintext** in `platform_admin_auth_challenges.challenge_token` ([`service.rs:1917, 1966, 2014`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1917)).
- **FAIL (HIGH — `AUD-H2`):** `verify_webauthn_register_via_recovery` ([`service.rs:2264-2285`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L2264-L2285)) inserts the passkey into `platform_admin_passkeys` **before** consuming `tok_recov_mfa_*`, with no wrapping transaction.
- **FAIL (MEDIUM — `AUD-M1`):** `complete_recovery` does not invalidate pre-existing `PRE_AUTH_LOGIN` / `WEBAUTHN_AUTH` challenges, does not revoke potentially compromised prior passkeys/TOTP factors upon recovery completion, and `/recovery/totp/enroll` immediately overwrites an existing confirmed TOTP with `is_confirmed = 0` prior to OTP confirmation.
- **PARTIAL (MEDIUM — `AUD-M3`):** `initiate_recovery` rate-limits solely on `recovery:<username>` ([`service.rs:1860`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1860)), enabling remote DoS lockout of emergency recovery by anyone knowing the admin username.

---

## 10. Last-Factor Deletion and MFA State Findings

- **PASS — Sequential Server-Side Enforcement & Unconfirmed Factor Exclusion:** MFA state is determined exclusively server-side (`count_active_mfa_factors`). Unconfirmed TOTP (`is_confirmed == 0`) is excluded. Sequential deletion of the final active confirmed TOTP or passkey is blocked (`400 BadRequest`), and overwriting a sole confirmed TOTP via `enroll_totp` is blocked (`400 BadRequest`).
- **FAIL (HIGH — `AUD-H2`):** Check-then-act race condition across multiple DB connections! `delete_authenticator` ([`service.rs:2346-2399`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L2346-L2399)) and `enroll_totp` ([`service.rs:1678-1686`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1678-L1686)) run separate `SELECT` and `DELETE`/`UPSERT` statements without an `IMMEDIATE` transaction or SQLite trigger/check. Concurrent deletions of two remaining factors (e.g., passkey + TOTP) on separate SQLite connections can both succeed and leave **0 active MFA factors**.

---

## 11. Session, Cookie, CSRF, and Token Confidentiality Findings

- **PASS — C2.1.1 Token & Hash Confidentiality:**
  - `tok_admin_*` uses 256-bit `OsRng`, stored only as SHA-256 hash (`session_token_hash`).
  - Public HTTP login/session DTOs (`HttpAdminLoginResponse`, `HttpAdminSessionContext`) structurally omit raw tokens and `session_token_hash`; `PlatformAdmin`, `PlatformAdminSession`, `PlatformAdminRecoveryCode`, `PlatformAdminTotp`, `PlatformAdminAuthChallenge`, `PlatformAdminRecoveryMfaChallenge`, and `CloudApiResponse::{set_cookie, set_cookies}` all carry `#[serde(skip_serializing)]` on secret/hash/cookie fields.
  - `__Host-cc_admin_session` cookie enforces `Path=/; Max-Age=43200; HttpOnly; Secure; SameSite=Strict` with no `Domain` attribute ([`csrf.rs:7-12`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/csrf.rs#L7-L12)).
  - Server-side expiration & revocation enforced in `validate_session`; `safe_http_message()` redacts `DatabaseError` and `Internal` errors; HTTP request logger redacts sensitive query params and strips control characters.
- **FAIL (MEDIUM — `AUD-M2`):** `revoke_session_by_id` ([`service.rs:2416-2439`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L2416-L2439), [`repository.rs:277-289`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs#L277-L289)) updates `WHERE id = ?3` without verifying `admin_id`, permitting any authenticated admin/support account to revoke another administrator's session by ID.
- **FAIL (MEDIUM — `AUD-M4`):** CORS `OPTIONS` preflight handler ([`server.rs:279-294`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs#L279-L294)) omits `X-Requested-With`, `X-CSRF-Token`, and `Access-Control-Allow-Credentials: true`; `csrf.rs:53-78` does not reject `Sec-Fetch-Site: same-site` and compares full `Referer` URLs against origin strings.
- **PARTIAL (MEDIUM — `AUD-M5`):** Legacy Desktop `ControlCenterWorkspace.tsx:143` stores raw `tok_admin_*` in WebView `sessionStorage` and does not support WebAuthn-only admins (no MFA bypass; scheduled for Phase D removal).

---

## 12. Database and Migration Audit (`0018_step28_mandatory_mfa_enforcement.sql`)

**Overall Section Classification: PASS** (with concurrency hardening recommendation)

- **Additive & Data-Preserving:** [`0018_step28_mandatory_mfa_enforcement.sql`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0018_step28_mandatory_mfa_enforcement.sql) creates only `platform_admin_recovery_mfa_challenges` and 3 indexes using `IF NOT EXISTS`. Zero existing tables, rows, triggers, or constraints are dropped or altered.
- **Constraints & Binding:** Enforces `admin_id TEXT NOT NULL REFERENCES platform_admins(id) ON DELETE CASCADE`, `challenge_token_hash TEXT NOT NULL UNIQUE`, `is_used INTEGER NOT NULL DEFAULT 0 CHECK (is_used IN (0, 1))`.
- **Registration & Ordering:** Registered as `MIGRATION_VERSION_V19` in [`migration.rs:57-58, 93, 556`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/db/migration.rs#L556), executed in `run_control_center_migrations` immediately after V18 (`0017_step27_platform_admin_auth_hardening`), and excluded from desktop V1 `run_migrations` (preserving desktop 27-table baseline).
- **Schema Limitation Noted:** Neither `0017` nor `0018` adds a database-level trigger/check preventing deletion of the last active MFA factor or requiring monotonic `last_used_timestep` / `sign_count` updates (see `AUD-H2`).

---

## 13. Test Coverage Assessment

| Security Area | Current Coverage | Audit Gap Assessment |
| :--- | :--- | :--- |
| HTTP login / cookie confidentiality / MFA enforcement | Covered in `cloud_security_audit_test.rs` (real TCP HTTP) | Missing HTTP tests for recovery WebAuthn registration, cross-origin CORS preflight with `X-Requested-With`, and `429` status line |
| CLI `--enroll-admin-totp` | Covered end-to-end with real `merchant-os-cloud` binary in `control_center_test.rs` | Does not test interactive TTY `--bootstrap-admin` 3-attempt confirmation path |
| Desktop IPC bypass prevention | Covered via `control_center_*_inner` in `control_center_test.rs` | No test against `ControlCenterWorkspace.tsx` React state transitions |
| WebAuthn verification | Covered (ES256, EdDSA, attestation, clone counter `10 <= 10`, cross-admin, passwordless) | **Did NOT test `sign_count == 0` when `previous_sign_count > 0` (`AUD-H4`)** and **did NOT test production origin enforcement (`AUD-H1`)** |
| TOTP verification | Covered sequentially | **Zero concurrent OTP replay tests across multiple `PRE_AUTH_LOGIN` tokens (`AUD-H2`)** |
| Pre-auth & recovery single-use concurrency | Sequential replay only | **Zero multi-thread / multi-connection `Barrier` concurrency tests** for `PRE_AUTH_LOGIN`, `WEBAUTHN_REG`, `tok_recov_mfa_*` (`AUD-H2`) |
| Last-factor deletion concurrency | Sequential only (`control_center_test.rs:6042`, `cloud_security_audit_test.rs`) | **Zero concurrent deletion race tests** (`delete_authenticator` racing passkey + TOTP, `AUD-H2`) |
| Token-prefix & cross-system isolation | Well covered across `control_center_test.rs` and `cloud_security_audit_test.rs` | Strong coverage |

---

## 14. Consolidated Findings Table (With Exact File & Line References)

| ID | Classification | Severity | Requirement | File & Line References | Summary & Impact | Recommended Remediation (Not Implemented) |
| :--- | :---: | :---: | :--- | :--- | :--- | :--- |
| **`AUD-H1`** | **FAIL** | **High** | §5 WebAuthn RP ID & Origin Validation | [`cloud/api.rs:728-740`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L728-L740), [`service.rs:1177, 1251, 1513`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1513) | `dispatch_admin` hardcodes `rp_id = "merchantos.local"` and 9 origins including 8 plaintext `http://localhost:*` / `http://127.0.0.1:*` origins, ignoring `CloudConfig::allowed_origins`. Breaks production WebAuthn on real HTTPS domains and allows localhost origins in production. | Pass runtime `CloudConfig` (including explicit `webauthn_rp_id` and `allowed_origins`) into `CloudApiRouter::dispatch` / `dispatch_admin`, forbid `http://` and `*` origins in production, and verify against the persisted `challenge.rp_id` / `challenge.origin`. |
| **`AUD-H2`** | **FAIL** | **High** | §4.10–11, §6.6, §7.9, §8 Concurrent Atomicity & Race Safety | [`service.rs:1218`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1218), [`service.rs:1594-1614`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1594-L1614), [`service.rs:1678-1686`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1678-L1686), [`service.rs:1803-1849`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1803-L1849), [`service.rs:2264-2285`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L2264-L2285), [`service.rs:2339-2413`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L2339-L2413), [`repository.rs:566-578`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs#L566-L578) | Multiple multi-step mutations lack `BEGIN IMMEDIATE` transactions and atomic predicates: (1) concurrent `delete_authenticator` / `enroll_totp` calls across DB connections can reduce active MFA factors to 0; (2) `update_totp_last_used_timestep` omits `AND last_used_timestep < ?1`, allowing concurrent OTP replay across two `PRE_AUTH_LOGIN` tokens; (3) `verify_webauthn_register` ignores `consume_auth_challenge`'s `bool` return; (4) `verify_webauthn_register_via_recovery` inserts the passkey before consuming `tok_recov_mfa_*` without rollback. *(Partially mitigated within a single HTTP daemon by `CloudDatabaseManager`'s `Mutex<Connection>`, but broken across multi-connection/CLI/WAL access and crashes.)* | Wrap `delete_authenticator`, `enroll_totp`, `totp_login`, `verify_webauthn_login`, `complete_recovery`, `confirm_totp_via_recovery`, and `verify_webauthn_register_via_recovery` in `BEGIN IMMEDIATE` transactions; enforce `AND last_used_timestep < ?1` with `affected == 1` check; check `consume_auth_challenge` return value in `verify_webauthn_register`; add multi-connection `Barrier` concurrency tests. |
| **`AUD-H3`** | **FAIL** | **High** | §4.3–4, §7.6–8 Recovery Token Storage Confidentiality | [`service.rs:1903-1926`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1903-L1926), [`service.rs:1964-1966, 2014`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1964-L1966) | Step 1 emergency recovery token (`tok_recov_*`, type `RECOVERY`) is persisted in **plaintext** in `platform_admin_auth_challenges.challenge_token`. Read-only DB/WAL/backup disclosure during the 15-min TTL grants full password reset + recovery MFA enrollment takeover. | Store `crypto::hash_cloud_token(&recovery_token)` in `platform_admin_auth_challenges.challenge_token` (matching `PRE_AUTH_LOGIN`), and hash incoming `recovery_token` prior to lookup and consumption in `complete_recovery`. |
| **`AUD-H4`** | **FAIL** | **High** | §5 WebAuthn Signature Counter Policy | [`webauthn.rs:111-117`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/webauthn.rs#L111-L117), [`service.rs:1604-1605`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1604-L1605) | `if sign_count > 0 && sign_count <= previous_sign_count` allows a cloned authenticator submitting `sign_count == 0` to bypass clone detection whenever `previous_sign_count > 0`, and `update_passkey_sign_count` then resets the stored DB counter back to `0`. | Enforce W3C WebAuthn Level 2 §7.2 Step 21: reject whenever `(sign_count > 0 || previous_sign_count > 0) && sign_count <= previous_sign_count`, and persist counter update with `WHERE id = ?3 AND (sign_count = 0 OR sign_count < ?1)`. |
| **`AUD-M1`** | **FAIL** | **Medium** | §7 Emergency Recovery Lifecycle & State Hygiene | [`service.rs:2024-2055`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L2024-L2055), [`service.rs:2081-2116`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L2081-L2116) | `complete_recovery` does not invalidate existing active `PRE_AUTH_LOGIN` / `WEBAUTHN_AUTH` challenges, leaves old potentially compromised MFA factors active, and `enroll_totp_via_recovery` overwrites confirmed TOTP with `is_confirmed = 0` before confirmation (risking 0-factor lockout if abandoned). | Invalidate all active `PRE_AUTH_LOGIN` and `WEBAUTHN_AUTH` challenges on `complete_recovery`; define explicit recovery policy for revoking/replacing compromised factors atomically upon confirmation rather than clobbering pre-confirmation. |
| **`AUD-M2`** | **FAIL** | **Medium** | §9 Session Revocation Authorization | [`service.rs:2416-2439`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L2416-L2439), [`repository.rs:277-289`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs#L277-L289), [`cloud/api.rs:1676-1695`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L1676-L1695) | `revoke_session_by_id` revokes by `session_id` alone without verifying `admin_id` ownership or role authorization, allowing a `PLATFORM_SUPPORT` account to revoke another administrator's session. | Scope `revoke_admin_session` by `WHERE id = ?3 AND admin_id = ?4` (returning `404`/`403` on non-match) unless explicitly authorized for `PLATFORM_ADMIN`. |
| **`AUD-M3`** | **PARTIAL** | **Medium** | §2.4, §6.7, §7, §9 Rate Limiting, Enumeration & Challenge Cleanup | [`service.rs:740, 788, 857, 1690, 1860`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L740), [`rate_limit.rs:43-84`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/rate_limit.rs#L43-L84), [`cloud/server.rs:722-740`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs#L722-L740) | Missing rate limiting on `initiate_cli_initial_totp_enrollment` and authenticated `verify_and_confirm_totp`; `initiate_recovery` keys rate limit solely on username (enabling remote recovery DoS); `login` checks `AdminSuspended` before password verification; `prune_expired_challenges` is never scheduled; `http_status_reason(429)` emits `"Unknown"`. | Rate-limit CLI password check & `verify_and_confirm_totp`; key `initiate_recovery` rate limit by IP (+ IP+username); defer account-status errors until after password check (constant-time dummy Argon2 on missing user); prune expired challenges periodically; add `429 => "Too Many Requests"` in `server.rs`. |
| **`AUD-M4`** | **FAIL** | **Medium** | §9 CSRF & CORS Preflight Defense-in-Depth | [`cloud/server.rs:279-294`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs#L279-L294), [`csrf.rs:53-78`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/csrf.rs#L53-L78) | `OPTIONS` preflight omits `X-Requested-With`, `X-CSRF-Token`, and `Access-Control-Allow-Credentials: true` (breaking cross-origin browser admin portal cookie+CSRF requests); `validate_cookie_csrf_and_origin` allows `Sec-Fetch-Site: same-site` and compares full `Referer` URLs against origin strings. | Align `OPTIONS` preflight headers with `build_http_response_with_type` (`X-Requested-With`, `X-CSRF-Token`, `Access-Control-Allow-Credentials: true`); reject `same-site` on strict admin routes; parse origin scheme+host+port from `Referer`. |
| **`AUD-M5`** | **PARTIAL** | **Medium** | §3.5, §9 Legacy Desktop Control Center Token Storage & MFA Parity | [`ControlCenterWorkspace.tsx:21-23, 141-144`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src/workspaces/ControlCenterWorkspace.tsx#L21-L23), [`commands.rs:32, 46`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/commands.rs#L32) | Desktop `ControlCenterWorkspace` persists full `tok_admin_*` in `sessionStorage` (XSS readable within Tauri WebView) and only supports Stage B TOTP (not passkey-only admins); Desktop IPC passes `client_ip: None`. *(No password-only bypass exists.)* | Keep token strictly in React memory (or Rust Tauri state) until Desktop Control Center is retired in Phase D, and tag IPC calls with an explicit `"desktop-ipc"` rate-limit key. |
| **`AUD-L1`** | **PARTIAL** | **Low** | §3.6 Dead / Test-Only Public Provisioning Helpers in Production Crate | [`service.rs:241-280, 485-520`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L241-L280) | `create_platform_admin` and `ensure_default_platform_admin` (which embeds a hardcoded test setup secret string at line 502) are compiled as `pub fn` in non-test builds, though unreachable via HTTP/IPC/CLI. | Gate `ensure_default_platform_admin` and `create_platform_admin` behind a test feature flag or `#[cfg(any(test, feature = "test-helpers"))]` and remove hardcoded setup secrets from production binaries. |
| **`AUD-L2`** | **PARTIAL** | **Low** | §2.2, §2.4, §6.8 CLI Secret Hygiene & Dev Key Fallback Ergonomics | [`cloud_server.rs:435-506, 593-600`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/bin/cloud_server.rs#L435-L506), [`totp.rs:239-244`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/totp.rs#L239-L244) | Interactive `--bootstrap-admin` checks `stdin().is_terminal()` (not `stdout().is_terminal()`) and exits `0` when all 3 OTP confirmation attempts fail; in-memory secrets are not zeroized; running CLI enrollment without `MERCHANT_OS_ENV=production` silently uses the deterministic dev TOTP key. | Exit non-zero if interactive OTP confirmation fails; warn/refuse if `stdout` is not a TTY unless explicitly requested; zeroize sensitive strings after use; print explicit warning in CLI if encrypting TOTP with the development fallback key. |

---

## 15. Overall Security Verdict

- **Core Mandatory MFA Objective (Password-Only Bypass Elimination):** **VERIFIED PASS.** No HTTP, service, WebAuthn, TOTP, recovery, CLI, or Desktop IPC execution path can mint a `tok_admin_*` session from password verification alone.
- **Production Readiness / Progression to Phase C2.1.3:** **FAIL — HOLD PROGRESSION TO C2.1.3.**
  - Four **High-severity** defects (`AUD-H1` hardcoded WebAuthn origins/RP ID ignoring `CloudConfig`, `AUD-H2` multi-connection TOCTOU concurrency races across last-factor deletion / TOTP replay / WebAuthn registration / recovery passkey registration, `AUD-H3` plaintext `tok_recov_*` storage in SQLite, and `AUD-H4` WebAuthn `sign_count == 0` clone-detection bypass) directly affect WebAuthn, TOTP replay, recovery confidentiality, and mandatory-MFA durability invariants.

---

## 16. Recommended Next Steps (Remediation Sequence Before C2.1.3)

1. **Remediate all 4 High-severity findings (`AUD-H1`, `AUD-H2`, `AUD-H3`, `AUD-H4`)** in a dedicated C2.1.2 security hardening follow-up pass:
   - Wire `CloudConfig` (`allowed_origins`, `webauthn_rp_id`) into `CloudApiRouter::dispatch_admin` (`AUD-H1`).
   - Wrap stateful MFA transitions (`delete_authenticator`, `enroll_totp`, `totp_login`, `verify_webauthn_login`, `complete_recovery`, `confirm_totp_via_recovery`, `verify_webauthn_register_via_recovery`) in `BEGIN IMMEDIATE` transactions, enforce `AND last_used_timestep < ?1`, check `consume_auth_challenge` return in `verify_webauthn_register`, and consume `tok_recov_mfa_*` atomically with passkey insertion (`AUD-H2`).
   - Hash `tok_recov_*` with SHA-256 at rest in `platform_admin_auth_challenges` (`AUD-H3`).
   - Fix `webauthn.rs:112` so `sign_count == 0` is rejected whenever `previous_sign_count > 0` (`AUD-H4`).
2. **Remediate Medium-severity findings (`AUD-M1`–`AUD-M4`)** — especially `revoke_session_by_id` ownership scoping (`AUD-M2`), CORS `OPTIONS` preflight headers (`AUD-M4`), invalidating `PRE_AUTH_LOGIN` challenges on recovery (`AUD-M1`), and `429` status reason + rate-limiting hardening (`AUD-M3`).
3. **Add targeted regression & concurrency tests** (multi-connection `Barrier` races for `PRE_AUTH_LOGIN`, TOTP OTP replay across dual preauth tokens, concurrent last-factor deletion, `sign_count: 10 -> 0` clone rejection, production WebAuthn origin rejection, and cross-admin session revocation rejection).
4. **Re-run a concise verification audit** before starting Phase C2.1.3.

---

## 17. Mandatory Read-Only Audit Confirmations

- **No application source, test, schema, migration, or configuration files were modified:** Confirmed — only this authorized audit report [`docs/architecture/phase-c2-1-2-post-implementation-security-audit.md`](file:///c:/Users/adity/Merchant%20OS/docs/architecture/phase-c2-1-2-post-implementation-security-audit.md) was created.
- **No Git write operations were performed:** Confirmed — zero `git add`, `commit`, `push`, `tag`, `reset`, or destructive commands were executed (`git diff --cached --name-only` remains empty).
- **Frozen Merchant OS `v0.1.0` remains untouched:** Confirmed — `git rev-parse v0.1.0` remains `e247206cfbd306db1614848388d47b7140509bc4`.
