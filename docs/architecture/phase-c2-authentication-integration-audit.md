# Merchant OS — Phase C2 Authentication & Integration Architecture Audit

**Document ID:** `PHASE-C2-AUDIT-01`  
**Audit Scope:** Task C2.0 — Read-Only Architecture, Security & Contract Audit prior to Phase C2 Implementation  
**Target Subsystem:** Standalone Platform Administration Portal ([`apps/admin-portal`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal)) ↔ Platform Cloud Backend ([`merchant-os-cloud`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/bin/cloud_server.rs)) under `/api/v1/admin/*`  
**Active Git Branch / Baseline:** `main` | Frozen Release Tag `v0.1.0` (`e247206cfbd306db1614848388d47b7140509bc4`)  
**Audit Classification:** Strictly Read-Only Audit (Zero application code, schema, migration, or test edits made)

---

## Classification Legend & Epistemic Standard

Throughout this audit, every audited capability, endpoint, gap, or finding uses the mandatory status tags:

| Tag | Meaning |
| :--- | :--- |
| `IMPLEMENTED` | Present, functional, and directly verified in current source code and/or executed tests. |
| `PARTIALLY IMPLEMENTED` | Core building blocks exist, but critical integration wiring, enforcement, or UX/contract parity is incomplete. |
| `MISSING` | Required by [`platform-administration-portal-architecture.md`](file:///c:/Users/adity/Merchant%20OS/docs/architecture/platform-administration-portal-architecture.md) or C2 integration, but absent in current code. |
| `NEEDS VERIFICATION` | Unverified assumption, browser/reverse-proxy behavior, or runtime interaction not yet proven by E2E execution against a live browser. |
| `SECURITY CONCERN` | Verified defect, bypass, secret/token exposure, IDOR, CSRF weakness, or fail-open behavior requiring remediation before C2 completion. |

Every finding also distinguishes:
- **Verified Code Facts:** Directly observed in repository files checked on disk or commands executed during this audit.
- **Unverified Assumptions / Hypotheses:** Marked `NEEDS VERIFICATION` where external runtime environments (Safari/WebKit `http://localhost` cookies, reverse proxy setups, live authenticator hardware in headless CI) were not exercised in a browser.

---

## 1. Current Backend Authentication Architecture

**Overall Status:** `PARTIALLY IMPLEMENTED` with active `SECURITY CONCERN` findings

### Verified Code Facts

1. **Sole-Operator Identity Model & Out-of-Band CLI Bootstrap (`IMPLEMENTED`):**
   - Platform administrator identities live in `platform_admins` ([`0008_build06b_control_center.sql`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0008_build06b_control_center.sql#L16-L25)), completely isolated from merchant `merchant_accounts`, `businesses`, and `cloud_business_users`.
   - Single-operator cardinality ($\le 1$ `PLATFORM_ADMIN`) is enforced at the database layer via partial unique index `idx_platform_admins_single_root` and trigger `trg_platform_admins_single_operator` ([`0016_step26_platform_admin_security_hardening.sql`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0016_step26_platform_admin_security_hardening.sql#L19-L26)).
   - Initial provisioning occurs exclusively via out-of-band CLI flag `--bootstrap-admin <USERNAME>` in [`cloud_server.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/bin/cloud_server.rs#L18-L185) invoking [`ControlCenterService::bootstrap_platform_admin`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L291-L455):
     - Enforces minimum 32-character one-time setup secret via `--setup-secret-stdin` or interactive prompt and **explicitly prohibits** `MERCHANT_OS_BOOTSTRAP_SETUP_KEY` environment-variable injection ([`service.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L314-L318)).
     - Enforces strong password policy via [`validate_platform_admin_password`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L161-L214): 14–128 chars, no whitespace, uppercase, lowercase, digit, symbol, not equal to username, hashed with Argon2id.
     - Generates 10 single-use SHA-256 recovery codes (`MOS-RC-XXXX-XXXX-XXXX-XXXX`, 80 bits entropy, [`crypto.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/crypto.rs#L118-L157)).
     - Executes under `TransactionBehavior::Immediate`, marks the setup secret hash consumed in `system_metadata`, and permanently seals repeat bootstraps.
   - Note: [`ControlCenterService::create_platform_admin`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L241-L280) (used by test fixtures) delegates directly to `auth::password::hash_password` without enforcing the 14-char complexity validator; HTTP routes never expose it.

2. **Token Separation & Boundary Enforcement (`IMPLEMENTED`):**
   - Platform admin sessions use 256-bit `tok_admin_*` tokens stored only as SHA-256 hashes (`session_token_hash`) in `platform_admin_sessions` with a 12-hour TTL ([`service.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L600-L625)).
   - Emergency recovery uses single-step restricted `tok_recov_*` challenge tokens (`challenge_type = 'RECOVERY'`, 15-min TTL, [`service.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1574-L1597)).
   - Boundary isolation is double-checked:
     - [`CloudApiRouter::dispatch_admin`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L1009-L1018) and [`ControlCenterService::validate_session`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L698-L706) reject `tok_cloud_*`, `tok_session_*`, `tok_recov_*`, and valid merchant sessions with `403 FORBIDDEN`.
     - [`CloudApiRouter::authenticate_request`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L1576-L1582) rejects `tok_admin_*` and `tok_recov_*` on merchant endpoints with `403 FORBIDDEN`.

3. **Two-Stage MFA Enforcement Gap (`PARTIALLY IMPLEMENTED` / `SECURITY CONCERN`):**
   - [`0017_step27_platform_admin_auth_hardening.sql`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0017_step27_platform_admin_auth_hardening.sql#L44) defines `'PRE_AUTH_LOGIN'` in `platform_admin_auth_challenges`, and [`ControlCenterService::totp_login`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1371-L1404) accepts a `preauth_token`.
   - However, [`ControlCenterService::login`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L528-L643) **never checks enrolled passkeys or confirmed TOTP**, **never creates `PRE_AUTH_LOGIN` challenges**, and unconditionally mints a full `tok_admin_*` session + cookie on username + password alone.
   - [`WebauthnLoginVerifyInput`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/models.rs#L448-L455) does not accept a `preauth_token` field for second-factor WebAuthn verification after password login.

4. **WebAuthn / FIDO2 Verification Engine (`PARTIALLY IMPLEMENTED` / `SECURITY CONCERN`):**
   - Registration attestation parser [`verify_attestation_object`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/webauthn.rs#L209-L441) parses CBOR `attestationObject`, enforces `fmt == "none"` with empty `attStmt {}`, checks `rpIdHash`, `UP`/`AT` flags, extracts credential ID + COSE public key for ES256 (`-7`) and EdDSA (`-8`), and stores up to 10 passkeys.
   - Assertion verifier [`verify_assertion_signature`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/webauthn.rs#L124-L179) validates P-256 SEC1 (`ES256`) and Ed25519 (`EdDSA`) signatures over `authData || SHA-256(clientDataJSON)` and detects non-advancing sign counters (`sign_count > 0 && sign_count <= previous_sign_count`).
   - **Critical Integration Bug:** [`dispatch_admin`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L728-L740) hardcodes `rp_id = "merchantos.local"`, `default_origin = "https://admin.merchantos.local"`, and localhost origins instead of deriving them from [`CloudConfig`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/config.rs#L50-L62).

5. **TOTP Engine & Key Management (`PARTIALLY IMPLEMENTED` / `SECURITY CONCERN`):**
   - [`totp.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/totp.rs#L1-L263) implements RFC 6238 SHA-1 6-digit 30-second TOTP with $\pm 1$ step drift window, monotonic `last_used_timestep` anti-replay protection, and AES-256-GCM encryption at rest (`enc:v1:...`).
   - [`CloudConfig::validate`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/config.rs#L328-L343) mandates `MOS_TOTP_ENCRYPTION_KEY` in `Environment::Production` (64-hex or 32-byte Base64, rejecting trivial repeating bytes).
   - **Coupling Risk:** `totp::resolve_totp_encryption_key()` ([`totp.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/totp.rs#L218-L245)) re-reads `std::env::var` per call instead of reading injected validated `CloudConfig`. Furthermore, `enroll_totp` overwrites already confirmed TOTP rows before the new secret is confirmed.

6. **Rate Limiting, Audit Logging & Cookie/CSRF Layer (`PARTIALLY IMPLEMENTED` / `SECURITY CONCERN`):**
   - Persistent SQLite rate limiting via [`RateLimiter`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/rate_limit.rs#L6-L109) locks out after 5 failures in 15 min for 15 min (`login:ip:*`, `webauthn:*`, `totp:*`, `recovery:*`).
   - Admin audit events are persisted in `cloud_audit_logs` with `merchant_account_id = "PLATFORM"` via [`record_audit`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L2476-L2500). Note architectural divergence: [`platform-administration-portal-architecture.md`](file:///c:/Users/adity/Merchant%20OS/docs/architecture/platform-administration-portal-architecture.md#L296) named a `platform_admin_audit_log` table, whereas the implemented code standardizes on `cloud_audit_logs`.
   - [`csrf.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/csrf.rs#L3-L108) emits `__Host-cc_admin_session` cookies and validates Fetch Metadata + `Origin`/`Referer` + `X-Requested-With`/`X-CSRF-Token`, with multiple integration & security gaps detailed in Section 7.

7. **Cloud HTTP Daemon & Legacy Desktop Coupling (`PARTIALLY IMPLEMENTED`):**
   - [`CloudHttpServer`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs#L103-L707) is a custom raw-TCP HTTP/1.1 multi-threaded server parsing headers (`inspect_headers`, `parse_raw_http`) and calling `CloudApiRouter::dispatch` via [`CloudDatabaseManager`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/db.rs).
   - Legacy Tauri desktop IPC commands `control_center_*` in [`commands.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/commands.rs#L1-L232) remain registered in [`lib.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/lib.rs#L368-L375) (only `control_center_bootstrap_admin` was removed in Phase A; full desktop removal is deferred to Phase D). Modifying `ControlCenterService::login` in Phase C2 must keep `commands.rs` compiling until Phase D.

---

## 2. Current Admin API Capabilities

All administrative HTTP handlers are routed inside [`CloudApiRouter::dispatch_admin`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L720-L1556). Every endpoint returns JSON wrapped in [`CloudApiResponse`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/models.rs#L583-L624):
`{ "statusCode": number, "data": T | null, "error": string | null, "errorCode": string | null, "setCookie"?: string }`.

### Implemented Capability Groups (`IMPLEMENTED` unless noted)

1. **Authentication, MFA Setup & Session Management (`/api/v1/admin/auth/*`):**
   - Password login (`POST /auth/login`), logout (`POST /auth/logout`), WebAuthn login challenge/verify, TOTP login, 2-step recovery (`verify` -> `complete`), session introspection (`GET /auth/session`, `GET /me`), WebAuthn passkey registration challenge/verify, TOTP enroll/confirm, authenticators listing (`GET /auth/authenticators`), authenticator deletion (`DELETE /auth/authenticators/{id}`), and individual session revocation (`POST|DELETE /auth/sessions/{id}/revoke`).
2. **Platform Telemetry Dashboard (`GET /api/v1/admin/dashboard` — `IMPLEMENTED`):**
   - Delegates to [`ControlCenterService::get_dashboard`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1841-L1847), returning aggregate counts across merchant accounts, businesses, users, devices, and subscriptions.
3. **Merchant Directory (`GET /api/v1/admin/merchants` — `IMPLEMENTED`):**
   - Supports search, `status`, `subscription_status`, `sort_by` (`createdAt`, `businessName`, `accountStatus`), `sort_order`, `page`, and `page_size` (1–100) via [`query_merchant_directory`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs#L753-L986).
   - Enforces server-side phone masking via [`mask_phone_number`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L217-L232) (`+91******3210`).
4. **Merchant Account Provisioning (`POST /api/v1/admin/merchants` — `IMPLEMENTED`):**
   - Restricted to `PLATFORM_ADMIN` ([`provision_merchant_account`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L2000-L2174)); atomically creates merchant account, primary business, owner user, optional initial password, audit entry, and 24h `cloud_bootstrap_challenges` token.
5. **Merchant Detail & Operational Metadata (`GET /api/v1/admin/merchants/{id}*` — `IMPLEMENTED`):**
   - Returns merchant overview (`GET /merchants/{id}` via [`get_merchant_detail`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs#L992-L1107)) plus sub-views `/businesses`, `/users`, `/devices`, `/subscription`, and `/sync` (`totalEvents`, `lastCloudSequence`, `unresolvedConflicts`).
   - Note: `GET /merchants/{id}/sync` queries `cloud_sync_events` and `sync_conflicts` directly in [`api.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L1358-L1383) and returns `0` via `.unwrap_or(0)` if merchant doesn't exist rather than checking `get_merchant_detail`.
6. **Account Governance, Credential Enrollment & Device Bootstrap (`PATCH|POST /status`, `POST /credential`, `POST /bootstrap` — `PARTIALLY IMPLEMENTED`):**
   - `PATCH|POST /api/v1/admin/merchants/{id}/status` enforces `PLATFORM_ADMIN` role and rejects reactivation from `CLOSED` ([`update_merchant_account_status`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1888-L1992)). Note: `reason` remains optional (`Option<String>`) despite [`platform-administration-portal-architecture.md`](file:///c:/Users/adity/Merchant%20OS/docs/architecture/platform-administration-portal-architecture.md#L315) specifying mandatory 10+ character justification (scoped to Phase E).
   - `POST /api/v1/admin/merchants/{id}/credential` performs atomic first-time password enrollment only (fails `409` if non-empty, [`enroll_merchant_user_credential`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L2336-L2460)). Note: checks neither `PLATFORM_ADMIN` role explicitly (relies on session validation) nor passes `client_ip` into `audit_log` (hardcodes `None` at line 2433).
   - `POST /api/v1/admin/merchants/{id}/bootstrap` revokes prior pending bootstrap challenges and issues a new 256-bit `tok_boot_*` challenge bound to active primary business & owner ([`issue_bootstrap_authorization`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L2180-L2328)).
7. **Platform Audit Log Query (`GET /api/v1/admin/audit` — `IMPLEMENTED`):**
   - Queries `cloud_audit_logs` filtered by `merchant_account_id`, `action`, `limit` (1–200), `offset` ([`query_audit_logs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs#L1113-L1180)).

---

## 3. Current C1 Frontend Capabilities

**Overall Status:** `IMPLEMENTED` (as a C1 static boundary foundation) / `MISSING` (all C2 authentication, state, and integration features)

### Verified Code Facts

1. **Standalone Workspace & Build Toolchain (`IMPLEMENTED`):**
   - Package [`apps/admin-portal/package.json`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/package.json) declares pure web dependencies only (`react` 19, `react-dom` 19, `@merchant-os/shared`). Zero `@tauri-apps/*`, `better-sqlite3`, `sqlite3`, or `drizzle-orm` dependencies (verified by `C1-04`, `C1-05`, `C1-06`).
   - Root scripts in [`package.json`](file:///c:/Users/adity/Merchant%20OS/package.json#L18-L21) provide `portal:dev`, `portal:build`, `portal:typecheck`, and `portal:test`.
   - [`vite.config.ts`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/vite.config.ts#L8-L18) runs Vite dev server on `http://localhost:5173` and proxies `/api/v1` to `http://127.0.0.1:8080` (`changeOrigin: true, secure: false`).
2. **Routing, Shell & Error Handling (`IMPLEMENTED` for C1 / `MISSING` Auth Guard):**
   - Custom lightweight context router in [`router.tsx`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/src/routes/router.tsx#L1-L101) manages History API `pushState` + `popstate` over `ROUTES` (`/`, `/login`, `/dashboard`, `/404`, [`routes.ts`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/src/types/routes.ts)).
   - [`Layout.tsx`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/src/components/Layout.tsx) renders static header/navigation/banner with `"Portal C1 Ready"` badge and `"Login C2"` link. No operator identity menu, session expiry countdown, or logout button exists yet.
   - [`ErrorBoundary.tsx`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/src/components/ErrorBoundary.tsx) handles unexpected React render crashes (`C1-10`).
   - [`App.tsx`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/src/App.tsx#L9-L23) renders `<DashboardPage />` unauthenticated on `/` and `/dashboard`; zero route guards exist.
3. **C1 Boundary Placeholders (`IMPLEMENTED` for C1):**
   - [`LoginPage.tsx`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/src/pages/LoginPage.tsx) and [`DashboardPage.tsx`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/src/pages/DashboardPage.tsx) contain explicit static C1 boundary markers (`"PHASE C2 BOUNDARY"`, `"Platform Administration Overview"`, `"Protected Domain Boundary"`), enforced by [`portal_foundation.test.ts`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/src/__tests__/portal_foundation.test.ts#L148-L184) (`C1-07`, `C1-08`). C2 implementation will legitimately replace these placeholders and evolve `C1-07`/`C1-08` into C2 auth boundary tests.
4. **API Client Foundation (`PARTIALLY IMPLEMENTED` — Contains Critical Contract Bugs):**
   - [`api.ts`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/src/services/api.ts#L32-L231) resolves `VITE_API_BASE_URL` (default `/api/v1`), timeout (`10000` ms), attaches `credentials: "include"`, `X-Requested-With: MerchantOS-Admin-Portal`, and `AbortController` timeouts.
   - **Verified Bugs in [`api.ts`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/src/services/api.ts):**
     1. **Envelope Unwrapping Bug (`line 193`):** Returns the raw outer [`CloudApiResponse`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/models.rs#L583-L592) (`{ statusCode, data, error, errorCode }`) cast `as T`, rather than unwrapping `response.data`.
     2. **Error Format Desynchronization (`lines 180-190`):** Handles only `{ error: string }`, missing early HTTP errors emitted by [`server.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs#L145-L306) which use nested `{ error: { code, message, status, correlationId } }`, and ignores `errorCode` (`TOKEN_EXPIRED`, `TOKEN_REVOKED`, `TOO_MANY_REQUESTS`, `ADMIN_SUSPENDED`).
     3. **Missing HTTP `429` Mapping (`lines 98-114`):** `mapStatusToErrorCode` lacks `case 429: return "TOO_MANY_REQUESTS"`. Rate-limit lockouts degrade to `"UNKNOWN_ERROR"`.
     4. **Missing `PATCH` Method (`lines 121, 221-230`):** `apiRequest` & `apiClient` only allow `GET | POST | PUT | DELETE`, omitting `PATCH` (used by `PATCH /api/v1/admin/merchants/{id}/status`).
     5. **Empty-Body / `204` & `abort` Listener Leak (`lines 134-136, 164-177`):** `options.signal.addEventListener("abort", ...)` is never removed after completion.

---

## 4. Existing Authentication Endpoints

All endpoints below live in [`CloudApiRouter::dispatch_admin`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L744-L1554). Every response JSON body is wrapped in `CloudApiResponse` (`{ statusCode, data, error, errorCode, setCookie? }`).

| Method & Path | Handler / Service | Auth Required | Rate Limit Key | CSRF Validation (Current) | Exact `data` Response Payload | Cookie Action | Audit Status |
| :--- | :--- | :---: | :--- | :--- | :--- | :--- | :--- |
| `POST /api/v1/admin/auth/login` | [`api.rs:745`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L745-L777) -> [`service.rs:528`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L528-L643) | No | `login:ip:<ip>` (or `unknown`) | **None** (`is_cookie_auth = false`) `SECURITY CONCERN` | `{ token, admin, session }` (`session` includes `sessionTokenHash`; response also leaks `setCookie`!) | Sets `__Host-cc_admin_session` (12h) | `PARTIALLY IMPLEMENTED` / `SECURITY CONCERN` (bypasses MFA!) |
| `POST /api/v1/admin/auth/logout` | [`api.rs:779`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L779-L822) -> [`service.rs:646`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L646-L681) | Bearer/Cookie or body `{ token }` | None | Checked only if cookie present (`server.rs:403`) | `{ success: true, message }` (or `401` without clearing cookie if token invalid/missing) | Clears cookie on `200`; **fails to clear on `401`** | `PARTIALLY IMPLEMENTED` / `SECURITY CONCERN` |
| `POST /api/v1/admin/auth/webauthn/login/challenge` | [`api.rs:824`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L824-L847) -> [`service.rs:991`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L991-L1042) | No | `webauthn:<username_or_admin>` (checked only; mismatch!) | None | `{ challenge, rpId: "merchantos.local", allowCredentials: [{ id, type }], timeout: 60000 }` | None | `PARTIALLY IMPLEMENTED` / `SECURITY CONCERN` (`"admin"` fallback; hardcoded RP) |
| `POST /api/v1/admin/auth/webauthn/login/verify` | [`api.rs:849`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L849-L887) -> [`service.rs:1045`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1045-L1248) | No | `webauthn:<ip>` | None | `{ token, admin, session }` | Sets `__Host-cc_admin_session` (12h) | `PARTIALLY IMPLEMENTED` / `SECURITY CONCERN` (no `preauth_token` mode; hardcoded origin list) |
| `POST /api/v1/admin/auth/totp/login` | [`api.rs:889`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L889-L921) -> [`service.rs:1362`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1362-L1521) | No (`preauthToken` or `username`+`password`) | `totp:<ip>` | None | `{ token, admin, session }` | Sets `__Host-cc_admin_session` (12h) | `IMPLEMENTED` / `SECURITY CONCERN` (`token`/`sessionTokenHash` leak) |
| `POST /api/v1/admin/auth/recovery/verify` | [`api.rs:923`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L923-L952) -> [`service.rs:1524`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1524-L1615) | No | `recovery:<username>` | None | `{ recoveryToken: "tok_recov_...", message }` | None | `IMPLEMENTED` / `SECURITY CONCERN` (`recovery:<username>` allows remote lockout DoS) |
| `POST /api/v1/admin/auth/recovery/complete` | [`api.rs:954`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L954-L991) -> [`service.rs:1618`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1618-L1719) | Recovery token (body or Bearer) | None | None | `{ token, admin, session }` (revokes all prior sessions) | Sets `__Host-cc_admin_session` (12h) | `IMPLEMENTED` / `SECURITY CONCERN` (no rate limit on token; no `Content-Type` check) |
| `GET /api/v1/admin/me` | [`api.rs:1033`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L1033) | `tok_admin_*` | None | Exempt (`GET`) | `PlatformAdmin` (`{ id, username, fullName, role, status, createdAt, updatedAt }`) | None | `IMPLEMENTED` (Mismatches [`shared` `PlatformAdminMeResponse`](file:///c:/Users/adity/Merchant%20OS/shared/src/contracts/control_center.ts#L77-L80)) |
| `GET /api/v1/admin/auth/session` | [`api.rs:1035`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L1035) | `tok_admin_*` | None | Exempt (`GET`) | `{ admin: PlatformAdmin, session: PlatformAdminSession }` | None | `IMPLEMENTED` (leaks `sessionTokenHash`; lacks idle-timeout enforcement) |
| `POST /api/v1/admin/auth/webauthn/register/challenge` | [`api.rs:1037`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L1037-L1051) -> [`service.rs:778`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L778-L836) | `tok_admin_*` | None | Enforced if cookie auth (`server.rs:403`) | `{ challenge, rp: { name, id }, user: { id, name, displayName }, pubKeyCredParams: [-7, -8], timeout: 60000 }` | None | `PARTIALLY IMPLEMENTED` (hardcoded `rpId`, missing `excludeCredentials` & `attestation`) |
| `POST /api/v1/admin/auth/webauthn/register/verify` | [`api.rs:1053`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L1053-L1088) -> [`service.rs:839`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L839-L988) | `tok_admin_*` | None | Enforced if cookie auth | `PlatformAdminPasskey` (`{ id, adminId, credentialId, publicKey, algorithm, signCount, deviceName, createdAt, lastUsedAt }`) | None | `PARTIALLY IMPLEMENTED` (`clientDataJSON` expects raw UTF-8, not Base64URL) |
| `POST /api/v1/admin/auth/totp/enroll` | [`api.rs:1090`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L1090-L1099) -> [`service.rs:1251`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1251-L1299) | `tok_admin_*` | None | Enforced if cookie auth | `{ secret, otpauthUrl }` | None | `IMPLEMENTED` / `SECURITY CONCERN` (overwrites confirmed TOTP prior to verify) |
| `POST /api/v1/admin/auth/totp/verify` | [`api.rs:1101`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L1101-L1135) -> [`service.rs:1302`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1302-L1359) | `tok_admin_*` | **None** (`SECURITY CONCERN`) | Enforced if cookie auth | `{ success: true, message }` | None | `IMPLEMENTED` (missing rate limit on brute-force 6-digit code) |
| `GET /api/v1/admin/auth/authenticators` | [`api.rs:1137`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L1137-L1146) -> [`service.rs:1722`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1722-L1755) | `tok_admin_*` | None | Exempt (`GET`) | `{ passkeys, totpEnabled, totpConfirmed, totpUpdatedAt, remainingRecoveryCodes }` | None | `IMPLEMENTED` |
| `POST\|DELETE /api/v1/admin/auth/sessions/{id}/revoke` | [`api.rs:1502`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L1502-L1523) -> [`service.rs:1812`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1812-L1835) | `tok_admin_*` | None | Enforced if cookie auth | `{ success: true, message }` | None (no cookie clear if self) | `PARTIALLY IMPLEMENTED` / `SECURITY CONCERN` (IDOR, silent no-op, `trim_end_matches` corruption) |
| `DELETE /api/v1/admin/auth/authenticators/{id}` | [`api.rs:1524`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L1524-L1546) -> [`service.rs:1758`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1758-L1809) | `tok_admin_*` | None | Enforced if cookie auth | `{ success: true, message }` (`id == "totp"` deletes TOTP; otherwise passkey ID) | None | `PARTIALLY IMPLEMENTED` / `SECURITY CONCERN` (allows removing last MFA factor down to 0) |

---

## 5. Missing Endpoints and Functionality

### A. Backend & API Endpoints (`MISSING` / `PARTIALLY IMPLEMENTED`)

1. **Two-Stage MFA Login Enforcement (`MISSING`):**
   - `POST /api/v1/admin/auth/login` must check whether the authenticated admin has at least one passkey (`platform_admin_passkeys`) or confirmed TOTP (`is_confirmed == 1`).
   - When MFA is enrolled, `login` must create a short-lived `PRE_AUTH_LOGIN` challenge (5-min TTL) in `platform_admin_auth_challenges` and return `{ status: "MFA_REQUIRED", preauthToken, allowedMethods, webauthnChallenge? }` **without issuing a `tok_admin_*` session or cookie**.
   - **Initial Post-Bootstrap Onboarding Policy (Verified Gap):** Right after CLI `--bootstrap-admin`, the admin has 0 passkeys and 0 TOTP enrolled. C2 must define whether first login with 0 MFA factors issues an onboarding-scoped or full session paired with mandatory `mfaSetupRequired: true` redirect to `/security` so MFA enrollment completes before portal operations.
   - `POST /api/v1/admin/auth/webauthn/login/verify` must accept optional `preauthToken` and validate `challenge.admin_id == passkey.admin_id` so password + passkey works identically to password + TOTP.
2. **Active Sessions Listing (`MISSING` Route):**
   - [`ControlCenterRepository::list_active_sessions_for_admin`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs#L304-L335) exists, but there is **no `GET /api/v1/admin/auth/sessions` endpoint** in [`api.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs) to list sessions (nor `isCurrent` indicator or `lastActiveAt` metadata).
3. **30-Minute Session Idle Timeout Tracking (`MISSING`):**
   - Blueprint [`platform-administration-portal-architecture.md` §5.2](file:///c:/Users/adity/Merchant%20OS/docs/architecture/platform-administration-portal-architecture.md#L281-L283) mandates a 30-minute inactivity idle timeout alongside 12-hour absolute expiration. `platform_admin_sessions` has no `last_active_at` column and [`validate_session`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L685-L758) neither tracks nor checks idle expiration.
4. **Authenticated Password Change (`MISSING`):**
   - No `POST /api/v1/admin/auth/password/change` endpoint exists for rotating the admin password while logged in (verifying current password + optional fresh MFA + enforcing 14-char policy + revoking other sessions).
5. **Recovery Code Regeneration (`MISSING`):**
   - Bootstrap generates 10 recovery codes once. Once consumed via emergency recoveries (`remainingRecoveryCodes` drops toward 0), no `POST /api/v1/admin/auth/recovery-codes/regenerate` (requiring fresh password or step-up MFA) exists to invalidate remaining unused codes and issue a fresh batch of 10 codes.
6. **Public Bootstrap Initialization Status (`MISSING`, Optional with Caveat):**
   - No `GET /api/v1/admin/auth/status` returning `{ initialized: boolean }` exists for showing an operator hint if `merchant-os-cloud --bootstrap-admin` has not been executed yet (`NEEDS VERIFICATION` on security preference: either minimal boolean `{ initialized }` + non-sensitive `mfaMethodsConfigured`? Never enumerate usernames!).
7. **Dynamic Origin & `rpId` Wiring (`MISSING`):**
   - [`CloudConfig`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/config.rs#L50-L62) has `allowed_origins` (passed to [`server.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs#L404) for CORS/CSRF), yet [`CloudApiRequest`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/models.rs#L574-L581) carries no server RP/Origin context, causing [`dispatch_admin`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L728-L740) to hardcode `merchantos.local` and localhost arrays.

### B. Shared Contract Drift (`MISSING` / Mismatched)

[`shared/src/contracts/control_center.ts`](file:///c:/Users/adity/Merchant%20OS/shared/src/contracts/control_center.ts#L1-L157) reflects Phase 1 BUILD 06B only and lacks:
- All Phase B types (`WebauthnRegisterChallengeResponse`, `WebauthnRegisterVerifyInput`, `WebauthnLoginChallengeResponse`, `WebauthnLoginVerifyInput`, `TotpEnrollResponse`, `TotpVerifyInput`, `TotpLoginInput`, `RecoveryVerifyInput`, `RecoveryVerifyResponse`, `RecoveryCompleteInput`, `PlatformAdminAuthenticatorDto`, `PlatformAdminAuthenticatorsResponse`, `PlatformAdminPasskeyDto`).
- Phase C2 types (`LoginStepResponse` union for `AUTHENTICATED` vs `MFA_REQUIRED`, `ActiveSessionListResponse`, `ChangePasswordInput`, `RegenerateRecoveryCodesResponse`, standardized `CloudApiEnvelope<T>` / `CloudApiErrorEnvelope`).
- Shape mismatch: `PlatformAdminMeResponse` ([`control_center.ts`](file:///c:/Users/adity/Merchant%20OS/shared/src/contracts/control_center.ts#L77-L80)) defines `{ admin, session }`, which matches `GET /api/v1/admin/auth/session`, whereas `GET /api/v1/admin/me` currently returns `PlatformAdmin` directly ([`api.rs:1033`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L1033)).

### C. Frontend Capabilities (`MISSING` in [`apps/admin-portal`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal))

- `AuthContext` / session bootstrapper (`GET /api/v1/admin/auth/session` on app load; automatic session-expired redirect on `401 TOKEN_EXPIRED` / `TOKEN_REVOKED`).
- Route guards (`ProtectedRoute` / unauthenticated redirect to `/login`; authenticated redirect from `/login` to `/dashboard`).
- Real `LoginPage`:
  - Stage 1 Username + Password form.
  - Passwordless Passkey Sign-In flow (`navigator.credentials.get` + Base64URL/UTF-8 coercion helpers).
  - Stage 2 MFA challenge step (Passkey assertion + TOTP 6-digit fallback).
  - 2-step Emergency Recovery flow (`/recovery/verify` -> `/recovery/complete`).
  - Rate-limit `429 TOO_MANY_REQUESTS` lockout messaging & countdown UX, plus `403 ADMIN_SUSPENDED` handling.
- Operator Security Settings page (`/security`, e.g., within authenticated shell alongside Logout button):
  - Enroll / list / delete Passkeys (`navigator.credentials.create` with explicit `attestation: "none"` and friendly device name).
  - Enroll / QR-display / confirm / remove TOTP (and warn when last MFA factor is protected).
  - View active sessions (`GET /api/v1/admin/auth/sessions`) + revoke individual sessions (`POST /api/v1/admin/auth/sessions/{id}/revoke`).
  - Rotate password (`POST /api/v1/admin/auth/password/change`) and regenerate emergency recovery codes with one-time download/copy view.
  - Authenticated `/api/v1/admin/dashboard` telemetry wiring replacing C1 static cards.

---

## 6. Proposed Frontend/Backend Integration Contract

### 6.1 Transport & Envelope Normalization (`apps/admin-portal/src/services/api.ts`)

Every endpoint under `/api/v1/admin/*` must conform to one unified HTTP contract:
1. **Success HTTP `200` Envelope:**
   ```json
   {
     "statusCode": 200,
     "data": { ... },
     "error": null,
     "errorCode": null
   }
   ```
   - **Rule:** [`CloudApiResponse.set_cookie`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/models.rs#L590-L591) MUST have `#[serde(skip_serializing)]` so `Set-Cookie` values are emitted **only** in the HTTP `Set-Cookie` header and never serialized into JSON bodies.
   - **Rule:** `api.ts` must parse `CloudApiEnvelope<T>` and return **`envelope.data` as `T`** (handling empty/204 bodies safely if applicable).
2. **Error HTTP `4xx`/`5xx` Envelope Normalization:**
   - Router errors emit `{ statusCode, data: null, error: "message", errorCode: "ENUM" }`.
   - Pre-router [`server.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs#L145-L306) rejections emit `{ error: { code, message, status, correlationId } }`.
   - `api.ts` error extractor must check **both** `data.error` string + `data.errorCode` **and** nested `data.error.message` + `data.error.code`, preserving `errorCode` (`TOO_MANY_REQUESTS`, `TOKEN_EXPIRED`, `TOKEN_REVOKED`, `ADMIN_SUSPENDED`, `UNAUTHORIZED`, `FORBIDDEN`, `CONFLICT`, `BAD_REQUEST`) on `ApiClientError.code`.
3. **Browser Cookie Credential Rule (XSS Token Protection):**
   - Browser portal sends `credentials: "include"` + `X-Requested-With: MerchantOS-Admin-Portal` + `Content-Type: application/json` (for requests with body) on every `/api/v1/admin/*` call, relying **exclusively** on the `__Host-cc_admin_session` `HttpOnly` cookie (never persisting tokens in `localStorage`/`sessionStorage`/memory state).
   - On [`PlatformAdminSession`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/models.rs#L109-L121), add `#[serde(skip_serializing)]` to `session_token_hash`.
   - On HTTP login responses for web clients (`X-Requested-With: MerchantOS-Admin-Portal` or default HTTP response mode), **redact/omit plaintext `token`** from [`PlatformAdminLoginResponse`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/models.rs#L182-L188) (`token: Option<String>` with `skip_serializing_if = "Option::is_none"` when cookie-mode active) while preserving `set_cookie` HTTP header emission (`NEEDS VERIFICATION`: ensure legacy/CLI internal Rust tests relying on `token` in `CloudApiRouter::dispatch` unit calls can either keep `res.token` in Rust struct return or pass an explicit non-browser test flag; HTTP layer redacts it when issuing browser cookies).

### 6.2 Authentication Endpoint Contracts

#### A. `POST /api/v1/admin/auth/login` (Stage 1 Password Verification)
- **Request:** `{ "username": string, "password": string }`
- **Response (`AUTHENTICATED` — ONLY when 0 MFA factors are confirmed/enrolled, plus onboarding flag):**
  ```json
  {
    "authStatus": "AUTHENTICATED",
    "mfaSetupRequired": true,
    "admin": { "id": "...", "username": "...", "fullName": "...", "role": "PLATFORM_ADMIN", "status": "ACTIVE", "createdAt": "...", "updatedAt": "..." },
    "session": { "id": "...", "adminId": "...", "role": "PLATFORM_ADMIN", "status": "ACTIVE", "expiresAt": "...", "lastActiveAt": "...", "createdAt": "...", "updatedAt": "..." }
  }
  ```
  *(Emits `Set-Cookie: __Host-cc_admin_session=<tok>; Path=/; Max-Age=43200; HttpOnly; Secure; SameSite=Strict`)*
- **Response (`MFA_REQUIRED` — Mandatory whenever $\ge 1$ Passkey OR confirmed TOTP exists):**
  ```json
  {
    "authStatus": "MFA_REQUIRED",
    "preauthToken": "tok_preauth_...",
    "expiresInSeconds": 300,
    "allowedMethods": ["webauthn", "totp"],
    "webauthnChallenge": {
      "challenge": "<base64url>",
      "rpId": "<configured_rp_id>",
      "allowCredentials": [{ "id": "<base64url>", "type": "public-key" }],
      "timeout": 60000
    }
  }
  ```
  *(Does NOT set session cookie!)*

#### B. `POST /api/v1/admin/auth/webauthn/login/challenge` (Passwordless Passkey Entry)
- **Request:** `{ "username"?: string }` (Optional: omit for discoverable resident passkey prompt, or pass trimmed lowercase username. Backend must NOT silently fall back to `"admin"`!)
- **Response:**
  ```json
  {
    "challenge": "<32B-base64url>",
    "rpId": "<configured_rp_id>",
    "allowCredentials": [{ "id": "<base64url>", "type": "public-key", "transports"?: ["internal", "usb", "hybrid", "nfc", "ble"] }],
    "userVerification": "preferred",
    "timeout": 60000
  }
  ```

#### C. `POST /api/v1/admin/auth/webauthn/login/verify` (Passwordless OR Stage-2 MFA)
- **Request:**
  ```json
  {
    "preauthToken": "tok_preauth_... (optional; required if completing Stage-2 MFA)",
    "challenge": "<challenge>",
    "credentialId": "<rawId / id base64url>",
    "clientDataJson": "<base64url(response.clientDataJSON) OR exact decoded UTF-8 string>",
    "authenticatorData": "<base64url(response.authenticatorData)>",
    "signature": "<base64url(response.signature)>"
  }
  ```
- **Binary Encoding Rule (`NEEDS VERIFICATION` in live browser WebAuthn API):**
  - Browser `navigator.credentials.get()` returns `ArrayBuffer` fields (`rawId`, `clientDataJSON`, `authenticatorData`, `signature`).
  - Frontend must convert all `ArrayBuffer` values cleanly to **unpadded Base64URL** (`bytesToBase64Url`)—never re-parse/re-stringify `clientDataJSON` (which alters key order/whitespace and invalidates the authenticator signature!).
  - Backend [`verify_webauthn_login`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1125-L1145) and [`verify_webauthn_register`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L888-L893) currently pass `input.client_data_json.as_bytes()` assuming raw UTF-8 JSON. C2 backend must decode Base64URL first when valid JSON doesn't start with `{` (or accept a canonical Base64URL field cleanly alongside raw UTF-8 JSON for existing Rust tests).
- **Response:** `{ "authStatus": "AUTHENTICATED", "mfaSetupRequired": false, "admin": ..., "session": ... }` + `Set-Cookie`.

#### D. `POST /api/v1/admin/auth/totp/login` (Stage-2 MFA or Direct Username+Password+TOTP)
- **Request:** `{ "preauthToken"?: string, "username"?: string, "password"?: string, "code": string }`
- **Response:** `{ "authStatus": "AUTHENTICATED", "mfaSetupRequired": false, "admin": ..., "session": ... }` + `Set-Cookie`.

#### E. WebAuthn Registration (`POST .../register/challenge` & `.../register/verify`)
- `register/challenge` response enhancement:
  ```json
  {
    "challenge": "<base64url>",
    "rp": { "name": "Merchant OS Platform", "id": "<configured_rp_id>" },
    "user": { "id": "<utf8-encoded-admin-id -> frontend TextEncoder().encode(id)>", "name": "...", "displayName": "..." },
    "pubKeyCredParams": [{ "type": "public-key", "alg": -7 }, { "type": "public-key", "alg": -8 }],
    "excludeCredentials": [{ "id": "<base64url>", "type": "public-key" }],
    "authenticatorSelection": { "residentKey": "preferred", "userVerification": "preferred" },
    "attestation": "none",
    "timeout": 60000
  }
  ```
- Frontend MUST pass `attestation: "none"` to `navigator.credentials.create({ publicKey })` because [`verify_attestation_object`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/webauthn.rs#L254-L272) strictly rejects any format other than `"none"` (`packed`, `tpm`, `apple`, `fido-u2f`), and accepts only ES256 (`-7`) and EdDSA (`-8`) (`NEEDS VERIFICATION` on Windows Hello / Touch ID / hardware keys honoring `attestation: "none"` + `-7`/`-8` without attempting RS256 `-257`).

#### F. TOTP Enrollment (`POST .../totp/enroll` & `POST .../totp/verify`)
- `POST /api/v1/admin/auth/totp/enroll` -> `{ "secret": string, "otpauthUrl": string }` (rendered locally into QR SVG/canvas — never send `otpauthUrl` to an external third-party QR image API!). If confirmed TOTP already exists, store pending replacement separately or require confirmation before replacing the active confirmed secret!
- `POST /api/v1/admin/auth/totp/verify` -> `{ "code": string }` -> `{ "success": true, "message": string }`.

#### G. 2-Step Emergency Recovery (`POST .../recovery/verify` & `.../recovery/complete`)
- Step 1 request: `{ "username": string, "recoveryCode": string }` -> response `{ "recoveryToken": "tok_recov_...", "message": string }`.
- Step 2 request: `{ "recoveryToken": "tok_recov_...", "newPassword": string }` (send `recoveryToken` in JSON body, NOT as session cookie) -> response `{ "authStatus": "AUTHENTICATED", "mfaSetupRequired": boolean, "admin": ..., "session": ... }` + `Set-Cookie`.

#### H. Session Introspection, Management, Password Change & Recovery Regeneration
- `GET /api/v1/admin/auth/session` -> `{ "admin": PlatformAdminDto, "session": PlatformAdminSessionDto, "mfaSetupRequired": boolean, "securitySummary"?: ... }` (plus fix `GET /api/v1/admin/me` OR standardize frontend on `/auth/session` and align `shared` type `PlatformAdminMeResponse`!).
- `GET /api/v1/admin/auth/sessions` (**NEW**) -> `{ "sessions": Array<PlatformAdminSessionDto & { isCurrent: boolean }> }`.
- `POST|DELETE /api/v1/admin/auth/sessions/{id}/revoke` -> `{ "success": true, "message": string }` (`404` if ID unknown or doesn't belong to caller; clear cookie if revoking current session).
- `POST /api/v1/admin/auth/logout` -> `{ "success": true, "message": string }` + **Always emits clearing `Set-Cookie: __Host-cc_admin_session=; Max-Age=0; ...`** when requested via browser even if session already expired/revoked (while enforcing CSRF checks on cookie requests).
- `POST /api/v1/admin/auth/password/change` (**NEW**) -> `{ "currentPassword": string, "newPassword": string, "totpCode"?: string }` -> revokes *other* active sessions, updates hash, keeps or refreshes current session.
- `POST /api/v1/admin/auth/recovery-codes/regenerate` (**NEW**) -> `{ "currentPassword": string }` -> `{ "recoveryCodes": string[] }` (10 fresh codes displayed once, invalidating prior unused codes).

---

## 7. Cookie, CSRF, WebAuthn, and Session Security Assessment

### 7.1 Cookie Scoping & Local/Production Topology (`SECURITY CONCERN` + `NEEDS VERIFICATION`)

**Verified Code Facts:**
- [`format_session_cookie`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/csrf.rs#L7-L12) emits:
  `__Host-cc_admin_session=<token>; Path=/; Max-Age=43200; HttpOnly; Secure; SameSite=Strict`.
- Production topology per [`platform-administration-portal-architecture.md` §8.1](file:///c:/Users/adity/Merchant%20OS/docs/architecture/platform-administration-portal-architecture.md#L350-L377) places the SPA static host and `/api/v1/admin/*` reverse proxy behind a single HTTPS origin (`https://admin.merchantos.example.com`). That satisfies all RFC 6265bis `__Host-` requirements cleanly (`Secure`, `Path=/`, no `Domain`, `SameSite=Strict`).

**Broken / Unverified Topology Risks:**
1. **Cross-Origin API Split Deployment Risk (`SECURITY CONCERN` / `NEEDS VERIFICATION`):**
   - If the portal is hosted on `https://admin.domain` while API calls target `https://api.domain`, `__Host-cc_admin_session` set by `api.domain` is scoped strictly to `api.domain`, which works for credentialed XHR **only if** both share the same registrable site (eTLD+1) AND `SameSite=Strict` is accepted on subresource `fetch` in all target browsers (`NEEDS VERIFICATION`). On totally distinct eTLD+1 domains (e.g., `admin-portal.pages.dev` -> `api.merchantos.com`), `SameSite=Strict` blocks sending the cookie on credentialed cross-site requests altogether!
   - **Recommendation:** Require same-origin reverse-proxy topology in production (SPA + `/api/v1/admin/*` on the exact same HTTPS host, as designed in §8.1), so `Sec-Fetch-Site` is `same-origin` and `__Host-` + `SameSite=Strict` works without friction.
2. **Vite Dev Proxy vs Browser Cookie Handling (`NEEDS VERIFICATION`):**
   - [`vite.config.ts`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/vite.config.ts#L8-L18) serves dev UI on `http://localhost:5173` and proxies `/api/v1` to `http://127.0.0.1:8080`.
   - `changeOrigin: true` rewrites the `Host` header to `127.0.0.1:8080`, while Vite leaves the browser `Origin: http://localhost:5173` intact.
   - Chromium and Firefox treat `http://localhost` (not `http://127.0.0.1`!) as a Potentially Trustworthy Origin so they accept `Secure` + `__Host-` cookies over HTTP localhost (`NEEDS VERIFICATION` in this repo's live dev stack). However, **Safari/WebKit is historically strict on `Secure` cookies over `http://localhost`**, and accessing `http://127.0.0.1:5173` fails in all modern browsers. Dev documentation/config may need HTTPS local dev (`@vitejs/plugin-basic-ssl` or local TLS proxy) or explicit dev-mode non-`__Host-` non-`Secure` cookie fallback **gated strictly** to `Environment::Development` (`NEEDS VERIFICATION` on policy preference; keep `__Host-` + `Secure` mandatory in `Production`).

### 7.2 CORS & CSRF Defenses (`SECURITY CONCERN` — Multiple Verified Bugs)

1. **`OPTIONS` Preflight Header Mismatch ([`server.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs#L279-L295)):**
   - Normal responses ([`server.rs:694-697`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs#L694-L697)) allow `X-Requested-With, X-CSRF-Token` and emit `Access-Control-Allow-Credentials: true`.
   - **`OPTIONS` preflight ([`server.rs:283`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs#L283)) omits BOTH `X-Requested-With`, `X-CSRF-Token`, AND `Access-Control-Allow-Credentials: true`!** Any cross-origin `fetch` from [`api.ts`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/src/services/api.ts#L139-L157) (which always sends `X-Requested-With` and `credentials: "include"`) immediately fails browser CORS preflight.
2. **Pre-Authentication & Unauthenticated POST CSRF Exposure ([`server.rs:403, 428`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs#L403-L448)):**
   - Unauthenticated POSTs (`/auth/login`, `/auth/webauthn/login/*`, `/auth/totp/login`, `/auth/recovery/verify`, `/auth/recovery/complete`) have `is_cookie_auth = false` so `validate_cookie_csrf_and_origin` is skipped completely, AND `server.rs:428` parses JSON bodies without verifying `Content-Type: application/json`.
   - An attacker page can submit an HTML `<form enctype="text/plain" method="POST">` with no CORS preflight, enabling **Login CSRF** (forcing victim's browser into an attacker-controlled or recovery session), **recovery-code exhaustion**, or **brute-force lockout triggers** from a third-party site.
   - **Fix:** Enforce `Content-Type: application/json`, Fetch Metadata (`Sec-Fetch-Site != cross-site`), `Origin` allowlist, and `X-Requested-With: MerchantOS-Admin-Portal` on **all** `/api/v1/admin/*` state-changing requests (not only when session cookie is attached) — OR clearly exempt only explicit Bearer token CLI/API clients when `Cookie` header is absent and `Authorization: Bearer` is valid.
3. **`Authorization` Header Precedence Bypass ([`server.rs:388-400`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs#L388-L400)):**
   - If both `Authorization` and `Cookie` are present, `is_cookie_auth` becomes `false`, disabling CSRF checks even if a cookie exists. While `Authorization` also prevents the cookie from authenticating that request, admin routes should also check `Origin` + `Sec-Fetch-Site` whenever a browser `Origin` or `Cookie` header is present.
4. **`Referer` Comparison Bug & Weak `X-CSRF-Token` ([`csrf.rs:66-71, 96-99`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/csrf.rs#L66-L100)):**
   - `Referer` fallback compares the full URL (including path, e.g., `https://admin.example.com/login`) against `allowed_origins` (`https://admin.example.com`), causing false rejections whenever `Origin` is omitted and `Referer` is sent. Must extract `scheme://host[:port]` origin prefix before matching.
   - `X-CSRF-Token` checks only `!v.trim().is_empty()` rather than cryptographic double-submit HMAC validation; currently security depends entirely on custom header CORS enforcement + `Origin`/`Sec-Fetch-Site` + `SameSite=Strict`.
5. **Logout Stale-Cookie Deadlock ([`api.rs:779-821`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L779-L821)):**
   - Calling `POST /api/v1/admin/auth/logout` with an expired or already-revoked cookie returns `401` without emitting `format_clear_session_cookie()`, stranding the `__Host-` cookie (which JS cannot delete due to `HttpOnly`) inside the browser!

### 7.3 WebAuthn Security & Compatibility Findings (`SECURITY CONCERN`)

1. **Hardcoded `rpId` / `allowed_origins` ([`api.rs:728-740`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L728-L740)):**
   - Uses `rp_id = "merchantos.local"` and keeps `http://localhost:*` / `http://127.0.0.1:*` in `allowed_origins` even in production! Real browser WebAuthn (`navigator.credentials`) rejects `rpId: "merchantos.local"` on any other domain (`localhost`, `127.0.0.1`, or `https://admin.example.com`) with `SecurityError`. Keeping `http://localhost:*` in production WebAuthn allowlists also weakens origin checks.
   - **Fix:** Derive `rpId` & `allowed_origins` from [`CloudConfig.allowed_origins`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/config.rs#L55) (and request `Host`/`Origin` validated against `allowed_origins`), strictly rejecting non-HTTPS origins when `config.environment == Environment::Production`.
2. **Default `"admin"` Fallback on Login Challenge ([`api.rs:830`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L830)):**
   - `unwrap_or("admin")` breaks `allowCredentials` population for any admin bootstrapped with a different username. If username is omitted, return `allowCredentials: []` (discoverable credential flow) or verify against the sole admin explicitly without guessing `"admin"`.
3. **Challenge-to-Passkey Ownership & Rate Limit Bugs ([`service.rs:998, 1053, 1094, 1125`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L998-L1130)):**
   - `generate_webauthn_login_challenge` checks bucket `"webauthn:<username_or_ip>"`, while `verify_webauthn_login` checks/increments `"webauthn:<client_ip>"` (key mismatch).
   - `verify_webauthn_login` does not verify `passkey.admin_id == challenge.admin_id` when `challenge.admin_id` is `Some(...)`.
   - `verify_webauthn_login` returns `Err` on `verify_client_data(...)` at line 1125 *before* calling `record_auth_failure`, allowing unlimited brute-force probes with invalid `clientDataJSON` against `challenge` without triggering rate limit!
   - `client_data_json` expects raw UTF-8 JSON bytes (`as_bytes()`) rather than decoding Base64URL from WebAuthn browser `ArrayBuffer` payloads.

### 7.4 Session, TOTP, Rate-Limit & Proxy Security Findings (`SECURITY CONCERN`)

1. **`revoke_session_by_id` IDOR & Path Corruption ([`api.rs:1503`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L1503), [`service.rs:1812`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1812-L1835), [`repository.rs:277`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs#L277-L289)):**
   - `rest.trim_end_matches("/revoke")` in `api.rs:1503` strips any trailing character matching `{'/', 'r', 'e', 'v', 'o', 'k'}` from the session ID! Because `generate_entity_id("pasess")` ends in lowercase hex (`0-9`, `a-f`), **any session ID ending in `'e'` (`pasess_..._1a2e`) gets corrupted and fails to revoke!** Must use `rest.strip_suffix("/revoke")`.
   - `revoke_admin_session` updates `WHERE id = ?` with **no `admin_id = ?` predicate** and returns `Ok(())` even on 0 affected rows (IDOR risk if `PLATFORM_SUPPORT` role is ever used, and silent false `200 OK` on bogus session IDs).
2. **Confirmed TOTP Overwrite Downgrade ([`service.rs:1251-1299`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1251-L1299), [`repository.rs:491`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs#L491-L521)):**
   - Calling `POST /totp/enroll` immediately overwrites an already confirmed (`is_confirmed = 1`) secret in `platform_admin_totp` with an unconfirmed secret (`is_confirmed = 0`). Clicking "Setup Authenticator" and closing the dialog without verifying disables previously working TOTP MFA!
3. **Last-Factor Deletion Allowed ([`service.rs:1758-1809`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1758-L1809)):**
   - `delete_authenticator` lets the admin delete their final passkey and final TOTP record, silently dropping to 0 MFA factors. Policy should either prevent deleting the last confirmed MFA factor without explicit recovery/confirmation, or force `mfaSetupRequired` gating.
4. **Missing Rate Limiting on `verify_and_confirm_totp` ([`service.rs:1302`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1302-L1359)) & Recovery Lockout Bug ([`rate_limit.rs:88-96`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/rate_limit.rs#L88-L96)):**
   - Authenticated TOTP setup verification has zero brute-force throttling.
   - `RateLimiter::record_failure` `None` branch `ON CONFLICT DO UPDATE` increments `attempt_count` without checking threshold/setting `locked_until` on race.
   - `initiate_recovery` keys rate limiting purely on `recovery:<username>` (enabling trivial unauthenticated lockout DoS against the known username; key should include IP, e.g., `recovery:<ip>:<username>` or `recovery:ip:<ip>`).
   - `complete_recovery` has zero rate limit on `recovery_token` brute-force checks.
5. **Reverse Proxy Trusted-IP CIDR Mismatch ([`server.rs:257`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs#L257) vs [`.env.cloud.example:53`](file:///c:/Users/adity/Merchant%20OS/.env.cloud.example#L53)):**
   - `.env.cloud.example` configures `MERCHANT_OS_TRUSTED_PROXIES=127.0.0.1,10.0.0.0/8,172.16.0.0/12`, but `server.rs:257` only performs exact string equality (`p == &peer_addr.ip().to_string()`), ignoring CIDR blocks and falling back to container bridge proxy IPs instead of `X-Forwarded-For` client IPs (degrading IP rate-limit isolation behind Docker/Nginx!).
6. **`http_status_reason` Missing `429` ([`server.rs:709-727`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs#L709-L727)):**
   - Emits `HTTP/1.1 429 Unknown` instead of `HTTP/1.1 429 Too Many Requests`.

---

## 8. Database Impact Assessment

### Verified Current Schema State (`platform_admin*` & `cloud_*`)

| Table | Origin Migration | Current Columns & Constraints | Assessment for C2 |
| :--- | :--- | :--- | :--- |
| `platform_admins` | [`0008`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0008_build06b_control_center.sql#L16-L25), [`0016`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0016_step26_platform_admin_security_hardening.sql#L19-L26) | `id`, `username`, `password_hash`, `full_name`, `role`, `status`, `created_at`, `updated_at` + single-root index & trigger | Sufficient as-is (`IMPLEMENTED`). |
| `platform_admin_sessions` | [`0008`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0008_build06b_control_center.sql#L32-L42) | `id`, `admin_id`, `session_token_hash`, `role`, `status`, `expires_at`, `revoked_at`, `created_at`, `updated_at` | **Needs additive columns (`MISSING`):** `last_active_at` (required for 30-min idle timeout), optional `ip_address` & `user_agent` (for session audit/management UI). |
| `platform_admin_recovery_codes` | [`0016`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0016_step26_platform_admin_security_hardening.sql#L4-L17) | `id`, `admin_id`, `code_hash`, `is_used`, `used_at`, `created_at` | Sufficient as-is (`IMPLEMENTED`). |
| `platform_admin_passkeys` | [`0017`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0017_step27_platform_admin_auth_hardening.sql#L5-L19) | `id`, `admin_id`, `credential_id`, `public_key`, `algorithm`, `sign_count`, `device_name`, `created_at`, `last_used_at` | Sufficient (`IMPLEMENTED`); optional future additive `transports` column if storing hints (`NULL`-safe). |
| `platform_admin_totp` | [`0017`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0017_step27_platform_admin_auth_hardening.sql#L23-L36) | `id`, `admin_id` (`UNIQUE`), `secret_encrypted`, `algorithm`, `digits`, `period`, `is_confirmed`, `last_used_timestep`, `created_at`, `updated_at` | Optional additive column `pending_secret_encrypted` if supporting safe TOTP re-enrollment without clobbering active `secret_encrypted`! (Or enforce explicit delete/re-enroll guard in service layer without schema change.) |
| `platform_admin_auth_challenges` | [`0017`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0017_step27_platform_admin_auth_hardening.sql#L40-L56) | `id`, `admin_id`, `challenge_token`, `challenge_type` (`WEBAUTHN_REG`, `WEBAUTHN_AUTH`, `PRE_AUTH_LOGIN`, `RECOVERY`), `rp_id`, `origin`, `expires_at`, `is_used`, `created_at` | Already includes `'PRE_AUTH_LOGIN'` (`IMPLEMENTED`). Sufficient as-is. |
| `platform_admin_rate_limits` | [`0017`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0017_step27_platform_admin_auth_hardening.sql#L60-L69) | `id`, `action_key`, `attempt_count`, `first_attempt_at`, `last_attempt_at`, `locked_until` | Sufficient as-is (`IMPLEMENTED`). |
| `cloud_audit_logs` | `0007` (pre-existing) | Stores platform admin events with `merchant_account_id = 'PLATFORM'` | Sufficient; no separate `platform_admin_audit_log` table needed unless later separated. |

### Required Additive Migration & Drizzle Alignment
1. **Create additive SQLite migration** `database/migrations/0018_step28_platform_admin_session_hardening.sql` + register `MIGRATION_VERSION_V19` in [`migration.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/db/migration.rs#L51-L55, L537-L551) *(note existing offset in `migration.rs` where file `0017_*` is `MIGRATION_VERSION_V18`)*:
   - `ALTER TABLE platform_admin_sessions ADD COLUMN last_active_at TEXT;`
   - `ALTER TABLE platform_admin_sessions ADD COLUMN ip_address TEXT;`
   - `ALTER TABLE platform_admin_sessions ADD COLUMN user_agent TEXT;`
   - Backfill existing rows or resolve dynamically in SQLite/service via `COALESCE(last_active_at, updated_at, created_at)` so zero existing rows/tests fail.
   - *(Optional additive)* `ALTER TABLE platform_admin_totp ADD COLUMN pending_secret_encrypted TEXT;` for zero-downtime TOTP rotation.
2. **Keep existing schema invariants untouched:** Never drop, rename, or weaken `0008`, `0016`, `0017`, or `trg_platform_admins_single_operator`.
3. **Sync Drizzle Schema ([`database/src/schema/control_center.ts`](file:///c:/Users/adity/Merchant%20OS/database/src/schema/control_center.ts#L18-L32)):** Add the new columns to `platformAdminSessions` (and document/mirror `0016`'s partial unique index if inspected by TS tooling).

---

## 9. Testing Gaps

### Executed Baseline Verification Results (Observed in This Audit)

| Command Actually Executed | Result | Observed Output Summary |
| :--- | :---: | :--- |
| `npm.cmd run portal:typecheck` | **PASSED** (exit 0) | Clean TypeScript check across `@merchant-os/admin-portal`. |
| `npm.cmd run portal:test` | **PASSED** (exit 0) | **10/10 passed** (`C1-01`..`C1-10` in [`portal_foundation.test.ts`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/src/__tests__/portal_foundation.test.ts)). |
| `npm.cmd test` | **PASSED** (exit 0) | **10/10** in `@merchant-os/admin-portal` + **24/24** in `@merchant-os/tests` (`dist/contracts.test.js`). |
| `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test control_center_test --test cloud_infrastructure_test --test cloud_security_audit_test` | **FAILED** (exit 1) | `cloud_infrastructure_test`: **18/18 PASS**. `cloud_security_audit_test`: **33 passed, 1 failed** (`test_production_fail_closed_weak_secrets` panicked at [`cloud_security_audit_test.rs:589`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/cloud_security_audit_test.rs#L589) because `config.totp_encryption_key` is `None` while `CloudConfig::validate` requires it in `Production`). Combined run aborted before `control_center_test`. |
| `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test control_center_test` | **PASSED** (exit 0) | **76/76 passed**. |

### Critical Test Coverage Gaps (`MISSING` / Defect Notes)

1. **Pre-Existing Failing Regression Test ([`cloud_security_audit_test.rs:568-590`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/cloud_security_audit_test.rs#L568-L590)):**
   - `test_production_fail_closed_weak_secrets` fails because Phase B added mandatory `MOS_TOTP_ENCRYPTION_KEY` validation to `CloudConfig::validate()` for `Environment::Production` ([`config.rs:328-343`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/config.rs#L328-L343)), and `cloud_security_audit_test.rs:588` was not updated with a valid synthetic `totp_encryption_key`. Notice lines 596, 613, 625 similarly lack it (currently passing only because they expect earlier field failures).
2. **Deployment Template Drift ([`docker-compose.cloud.yml`](file:///c:/Users/adity/Merchant%20OS/docker-compose.cloud.yml), [`.env.cloud.example`](file:///c:/Users/adity/Merchant%20OS/.env.cloud.example)):**
   - Neither file configures or documents `MOS_TOTP_ENCRYPTION_KEY`, meaning `merchant-os-cloud` in `Environment::Production` currently **aborts at startup** if launched with the checked-in template!
3. **Zero Full HTTP Stack Tests for `/api/v1/admin/*` Cookies, CORS Preflight & CSRF:**
   - Existing Phase B tests test `CloudApiRouter::dispatch` directly in memory ([`control_center_test.rs:3334-3618`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/control_center_test.rs#L3334-L3618)) and unit-test `validate_cookie_csrf_and_origin` standalone — **never hitting `CloudHttpServer` over TCP!**
   - Consequently, the broken `OPTIONS` preflight missing `X-Requested-With` + `Access-Control-Allow-Credentials: true`, the leaked `"setCookie"` / `"token"` / `"sessionTokenHash"` JSON fields over HTTP, unvalidated `Content-Type` on login/recovery POSTs, and `Referer` path matching bug were never caught.
4. **Missing Security Policy Tests (MFA Enforcement, Idle Timeout, Session IDOR, Minimum-Factor Invariant):**
   - No test verifies password login is gated behind `MFA_REQUIRED` when TOTP or passkeys are enrolled (no test ever exercises `PRE_AUTH_LOGIN` end-to-end).
   - [`test_phase_b_authenticators_management_and_minimum_factor_invariants`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/control_center_test.rs#L3543-L3579) despite its name passes while allowing deletion of both passkey and TOTP down to 0 factors!
   - No test verifies 30-min session idle timeout, `GET /auth/sessions`, `revoke_session_by_id` rejecting foreign/nonexistent IDs or IDs ending in `'e'`, TOTP enrollment preserving already-confirmed TOTP, or WebAuthn Base64URL `clientDataJSON` decoding.
5. **Zero Portal Integration, Auth Flow, or Error-Normalization Tests in [`apps/admin-portal`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal):**
   - `portal:test` currently tests only config defaults, error prototype, route constants, static source grep guards, and placeholder markers (`C1-01`..`C1-10`). Zero tests exercise `apiRequest` HTTP `CloudApiResponse` unwrapping, `429`/`errorCode` handling, auth state lifecycle, MFA transitions, or Vite proxy integration.
6. **Live Browser WebAuthn & Cookie E2E Verification (`NEEDS VERIFICATION`):**
   - Virtual WebAuthn authenticator behavior (Chromium DevTools WebAuthn / Playwright) verifying `fmt == "none"`, ES256/EdDSA COSE extraction, and `http://localhost` vs HTTPS `__Host-` cookie acceptance across Chromium/Firefox/Safari is completely absent.

---

## 10. Identified Risks and Recommended Solutions

| # | Severity / Tag | Risk Description | Verified Evidence | Recommended Solution |
| :-: | :--- | :--- | :--- | :--- |
| **1** | **CRITICAL** `SECURITY CONCERN` | **Password-only MFA bypass:** `login()` issues full 12h session & `__Host-` cookie on password alone even when passkeys or TOTP are enrolled. | [`service.rs:528-643`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L528-L643) | Enforce 2-stage flow: if $\ge 1$ passkey or confirmed TOTP exists, return `authStatus: "MFA_REQUIRED"` + `preauthToken` (`PRE_AUTH_LOGIN`, 5m TTL) + optional `webauthnChallenge` with **zero cookie/session**. Require verification via `/totp/login` or `/webauthn/login/verify` (`preauthToken`). |
| **2** | **CRITICAL** `SECURITY CONCERN` | **XSS-Defeating Token & Hash Leaks in JSON Bodies:** HTTP responses leak `"setCookie": "__Host-cc_admin_session=tok_admin_..."`, raw `token`, and `sessionTokenHash` in JSON bodies, bypassing `HttpOnly`. | [`cloud/models.rs:590`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/models.rs#L590-L591), [`control_center/models.rs:114, 185`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/models.rs#L114-L188) | Add `#[serde(skip_serializing)]` on `CloudApiResponse.set_cookie` and `PlatformAdminSession.session_token_hash`. Omit plaintext `token` from web cookie HTTP responses (`Option<String>` skipped during JSON serialization on cookie responses). |
| **3** | **HIGH** `SECURITY CONCERN` | **CORS Preflight Blocks Browser Portal:** `OPTIONS` preflight omits `X-Requested-With`, `X-CSRF-Token`, and `Access-Control-Allow-Credentials: true`. | [`server.rs:279-295`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs#L279-L295) | Align `OPTIONS` CORS response headers with [`server.rs:694-697`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs#L694-L697) (include `X-Requested-With, X-CSRF-Token` and `Access-Control-Allow-Credentials: true`, plus `Vary: Origin`). |
| **4** | **HIGH** `SECURITY CONCERN` | **API Envelope & Error Client Bugs Break All Calls:** `api.ts` returns raw wrapper (`envelope`) instead of `.data`, misses early `{ error: { ... } }` format, drops `errorCode`, lacks `429`, lacks `PATCH`. | [`api.ts:98-114, 121, 179-193`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/src/services/api.ts#L98-L230) | Rewrite `apiRequest` to unwrap `envelope.data`, normalize both router string errors + `errorCode` and pre-router object errors, map HTTP `429` (`TOO_MANY_REQUESTS`), and add `apiClient.patch()`. Add `429 => "Too Many Requests"` to [`server.rs:710`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs#L710-L727). |
| **5** | **HIGH** `SECURITY CONCERN` | **Hardcoded WebAuthn `rpId` & Dev Origins in Production:** `dispatch_admin` hardcodes `"merchantos.local"` & includes `http://localhost:*` even in prod. Breaks real browsers & weakens origin policy. | [`api.rs:728-740`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L728-L740) | Pass `CloudConfig` (or resolved `rp_id`, `primary_origin`, `allowed_origins`) into `CloudApiRouter::dispatch` (e.g., via `CloudConfig` / `MERCHANT_OS_WEBAUTHN_RP_ID` + validated `allowed_origins`); forbid `http://` localhost origins in `Environment::Production`. |
| **6** | **HIGH** `SECURITY CONCERN` | **Pre-Auth CSRF & Missing `Content-Type` Enforcement:** Unauthenticated admin POSTs allow `<form enctype="text/plain">` cross-site requests without preflight; `Referer` fallback fails on URLs with paths; logout refuses to clear stale cookies. | [`server.rs:388-448`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs#L388-L448), [`csrf.rs:66-71`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/csrf.rs#L66-L71), [`api.rs:779-822`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L779-L822) | Enforce `Content-Type: application/json`, Fetch Metadata (`Sec-Fetch-Site`), `Origin` (extracting scheme+host+port from `Referer`), and `X-Requested-With` across `/api/v1/admin/*` browser POSTs (including pre-auth). Always clear `__Host-cc_admin_session` on `/logout`. |
| **7** | **HIGH** `SECURITY CONCERN` | **WebAuthn Wire Format & Auth Bugs:** `clientDataJSON` expects UTF-8 (not Base64URL); login challenge defaults missing username to `"admin"`; missing `challenge.admin_id` check; clientData failures bypass rate limiting; key mismatch (`username_or_ip` vs `ip`). | [`api.rs:830`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L830), [`service.rs:889, 998, 1053, 1094, 1125`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L889-L1130) | Accept Base64URL OR raw JSON UTF-8 cleanly for `clientDataJSON`; return empty `allowCredentials` when username omitted; enforce `challenge.admin_id` match; record failures on clientData checks; unify WebAuthn rate-limit key to IP (`webauthn:ip:<ip>`). |
| **8** | **HIGH** `SECURITY CONCERN` | **Session IDOR, `trim_end_matches` Bug & Missing Idle Timeout:** IDs ending in `'e'`/`'r'`/`'v'`/`'o'`/`'k'` corrupt on `/revoke`; `revoke_session_by_id` skips `admin_id` ownership check; 30-min idle timeout absent. | [`api.rs:1503`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs#L1503), [`service.rs:685, 1812`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L685-L1835) | Replace `trim_end_matches` with `strip_suffix("/revoke")`; scope `UPDATE ... WHERE id = ? AND admin_id = ?` and return `404` when `rows == 0`; add `last_active_at` migration & enforce 30-min idle timeout + `GET /auth/sessions`. |
| **9** | **HIGH** `SECURITY CONCERN` | **TOTP Overwrite Downgrade, Unthrottled Confirm & Last-Factor Lockout:** `enroll_totp` un-confirms active TOTP immediately; `verify_and_confirm_totp` lacks rate limit; `delete_authenticator` lets user hit 0 MFA factors. | [`service.rs:1251-1359, 1758-1809`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1251-L1809) | Stage pending TOTP separately (or block overwrite until deleted/confirmed); add IP rate limit on `verify_and_confirm_totp`; forbid removing the final confirmed MFA factor unless replacing/explicit recovery policy applies. |
| **10** | **MEDIUM** `SECURITY CONCERN` | **Cookie/Dev Browser Compatibility & Recovery/Proxy Hardening:** Vite `http://localhost:5173` + Safari `Secure` cookies (`NEEDS VERIFICATION`); CIDR trusted proxies ignored in `server.rs:257`; `recovery:<username>` lockout DoS; `totp.rs` reads env directly; `MOS_TOTP_ENCRYPTION_KEY` missing from Docker/example + `cloud_security_audit_test`. | [`server.rs:257`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs#L257), [`totp.rs:218`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/totp.rs#L218), [`docker-compose.cloud.yml`](file:///c:/Users/adity/Merchant%20OS/docker-compose.cloud.yml) | Fix `cloud_security_audit_test.rs:589` & Docker/env templates (`MOS_TOTP_ENCRYPTION_KEY`); implement CIDR matching in `trusted_proxies`; key recovery rate limits by IP+username; read TOTP key from `CloudConfig`; verify Vite HTTPS/cookie dev mode in live browsers (`NEEDS VERIFICATION`). |

---

## 11. Small, Ordered Implementation Plan for C2

All steps preserve frozen `v0.1.0`, avoid Phase D desktop stripping (`apps/desktop/` stays compiling untouched except `commands.rs` compatibility if `login()` signature splits), and isolate each concern into small verifiable increments:

1. **Step C2.1 — Baseline Hygiene & Environment Prerequisites:**
   - Update [`cloud_security_audit_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/cloud_security_audit_test.rs#L569-L635) (`test_production_fail_closed_weak_secrets` & siblings) with synthetic valid `totp_encryption_key` so the Rust security suite is 100% green before C2 changes.
   - Add `MOS_TOTP_ENCRYPTION_KEY` and optional `MERCHANT_OS_WEBAUTHN_RP_ID` documentation/wiring to [`.env.cloud.example`](file:///c:/Users/adity/Merchant%20OS/.env.cloud.example) and [`docker-compose.cloud.yml`](file:///c:/Users/adity/Merchant%20OS/docker-compose.cloud.yml).
2. **Step C2.2 — Additive Database Migration & Session Repository Hardening:**
   - Add [`database/migrations/0018_step28_platform_admin_session_hardening.sql`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0017_step27_platform_admin_auth_hardening.sql) (next file `0018_*`) and `MIGRATION_VERSION_V19` in [`migration.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/db/migration.rs) adding `last_active_at`, `ip_address`, `user_agent` to `platform_admin_sessions` (and optionally `pending_secret_encrypted` to `platform_admin_totp`). Sync [`control_center.ts`](file:///c:/Users/adity/Merchant%20OS/database/src/schema/control_center.ts).
   - Enforce 30-min idle timeout + `last_active_at` touch in [`validate_session`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L685-L758).
   - Fix `revoke_session_by_id` IDOR & affected-row check (`404` when absent/unowned), `trim_end_matches` -> `strip_suffix("/revoke")`, `RateLimiter::record_failure` race branch, and recovery IP+username rate limiting.
3. **Step C2.3 — Two-Stage MFA Engine, Missing Auth Endpoints & Security Fixes:**
   - Keep `ControlCenterService::login` compatible with existing [`commands.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/commands.rs) OR introduce `login_portal(...)` / enum result used by HTTP `/api/v1/admin/auth/login` so MFA-enrolled accounts strictly return `authStatus: "MFA_REQUIRED"` + `PRE_AUTH_LOGIN` token (without session/cookie) and initial 0-MFA logins return `mfaSetupRequired: true`.
   - Extend `WebauthnLoginVerifyInput` to support `preauthToken`; fix Base64URL `clientDataJSON` decoding, `challenge.admin_id` validation, rate-limit key unification, `excludeCredentials` / `attestation: "none"` in register challenge, TOTP pending secret staging, `verify_and_confirm_totp` rate limiting, and minimum-MFA-factor protection.
   - Add missing HTTP routes in [`api.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs): `GET /api/v1/admin/auth/sessions`, `POST /api/v1/admin/auth/password/change`, `POST /api/v1/admin/auth/recovery-codes/regenerate`, and align `GET /api/v1/admin/me` with `shared` contract (or standardize `/auth/session`).
4. **Step C2.4 — HTTP Daemon CORS, CSRF, Origin/RP Config & Token Redaction:**
   - Inject resolved `rp_id`, `primary_origin`, and `allowed_origins` from [`CloudConfig`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/config.rs) + TOTP encryption key into [`CloudHttpServer`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs) -> `CloudApiRouter`.
   - Fix `OPTIONS` CORS preflight headers (`X-Requested-With`, `X-CSRF-Token`, `Access-Control-Allow-Credentials: true`), `http_status_reason(429)`, `Referer` origin parsing, `Content-Type: application/json` + pre-auth CSRF validation on `/api/v1/admin/*`, CIDR matching for `trusted_proxies`, and unconditional cookie-clearing on `/auth/logout`.
   - Add `#[serde(skip_serializing)]` on `CloudApiResponse.set_cookie` and `PlatformAdminSession.session_token_hash`, and suppress plaintext `token` in browser cookie HTTP responses.
5. **Step C2.5 — Shared Contracts & Standalone Admin Portal UI (`apps/admin-portal`):**
   - Update [`shared/src/contracts/control_center.ts`](file:///c:/Users/adity/Merchant%20OS/shared/src/contracts/control_center.ts) and rebuild `@merchant-os/shared`.
   - Fix [`apps/admin-portal/src/services/api.ts`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/src/services/api.ts) (`data` unwrapping, unified error/errorCode parsing, `429`, `patch`, listener cleanup).
   - Build WebAuthn browser `ArrayBuffer` <-> Base64URL helpers, `AuthContext` (`GET /api/v1/admin/auth/session` restore + global `401` expiry redirect), `ProtectedRoute` guards, real `LoginPage` (Password -> Stage 2 Passkey/TOTP MFA, Passwordless Passkey, 2-step Emergency Recovery), `SecuritySettingsPage` (Passkeys, local-only TOTP QR setup, Active Sessions + Revoke, Change Password, Regenerate Recovery Codes), and wire live `/api/v1/admin/dashboard` telemetry + Logout into `Layout`/`DashboardPage`.
6. **Step C2.6 — End-to-End Integration, Browser Cookie & Regression Verification:**
   - Add Rust HTTP TCP integration tests verifying `OPTIONS` preflight, CSRF rejections on pre-auth & authenticated cookies, absent `setCookie`/`token`/`sessionTokenHash` in HTTP JSON, MFA bypass rejection, idle timeout, IDOR session revocation, and WebAuthn Base64URL payloads.
   - Update [`portal_foundation.test.ts`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/src/__tests__/portal_foundation.test.ts) (`C1-07`/`C1-08` -> C2 boundary assertions) + add portal unit/integration tests for `apiRequest`, auth context transitions, and recovery/MFA state machine.
   - Manually verify live browser Vite dev (`http://localhost:5173` -> proxy `127.0.0.1:8080`) and TLS reverse-proxy `__Host-` cookie / WebAuthn ceremonies (`NEEDS VERIFICATION` resolution).

---

## 12. Exact Files Likely to Require Modification in Implementation Stage

### A. Rust Backend & Cloud Daemon
- [`apps/desktop/src-tauri/src/cloud/config.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/config.rs) — optional WebAuthn RP ID / primary origin config fields & prod validation.
- [`apps/desktop/src-tauri/src/cloud/models.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/models.rs) — `#[serde(skip_serializing)]` on `CloudApiResponse.set_cookie`; add RP/origin/browser-mode context fields to `CloudApiRequest`.
- [`apps/desktop/src-tauri/src/cloud/server.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs) — fix `OPTIONS` preflight headers, `429` status reason, pre-auth CSRF & `Content-Type: application/json`, CIDR `trusted_proxies`, pass `CloudConfig` context to `CloudApiRouter::dispatch`, handle optional `Set-Cookie` clearing.
- [`apps/desktop/src-tauri/src/cloud/api.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs) — replace hardcoded `rp_id`/`allowed_origins`, remove `"admin"` fallback, fix `strip_suffix("/revoke")`, wire 2-stage MFA login, add `GET /auth/sessions`, `POST /auth/password/change`, `POST /auth/recovery-codes/regenerate`, align `/me` vs `/auth/session`, clear cookie on logout, suppress token in browser cookie responses.
- [`apps/desktop/src-tauri/src/control_center/models.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/models.rs) — `#[serde(skip_serializing)]` on `session_token_hash`, `last_active_at`/`ip_address`/`user_agent` session fields, MFA stage response DTOs, `preauth_token` on `WebauthnLoginVerifyInput`, `exclude_credentials`/`authenticator_selection`/`attestation` on WebAuthn register challenge, password-change & recovery-regeneration DTOs.
- [`apps/desktop/src-tauri/src/control_center/service.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs) — two-stage MFA policy + `PRE_AUTH_LOGIN` generation, idle timeout tracking/enforcement, WebAuthn Base64URL `clientDataJSON` decoding + ownership/rate-limit fixes, safe TOTP pending enrollment + confirmation throttling, last-factor guard, `revoke_session_by_id` `admin_id` ownership check, password rotation, recovery-code regeneration, IP-scoped recovery rate limit.
- [`apps/desktop/src-tauri/src/control_center/repository.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs) — SQL queries for `last_active_at`/`ip_address`/`user_agent`, `touch_admin_session_activity`, ownership-scoped `revoke_admin_session` returning `bool`, pending TOTP staging, and session list queries.
- [`apps/desktop/src-tauri/src/control_center/csrf.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/csrf.rs) — fix `Referer` URL origin parsing + pre-auth/browser CSRF validation helpers + dev-vs-prod cookie considerations if approved.
- [`apps/desktop/src-tauri/src/control_center/rate_limit.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/rate_limit.rs) — fix `ON CONFLICT` threshold handling in `record_failure`.
- [`apps/desktop/src-tauri/src/control_center/totp.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/totp.rs) — accept injected validated key from `CloudConfig` while preserving test ergonomics.
- [`apps/desktop/src-tauri/src/control_center/commands.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/commands.rs) — compatibility update only if `ControlCenterService::login` return type changes before Phase D removal.

### B. Database Migrations & Schemas
- **New file:** `database/migrations/0018_step28_platform_admin_session_hardening.sql` (additive session columns + optional pending TOTP column).
- [`apps/desktop/src-tauri/src/db/migration.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/db/migration.rs) — register `MIGRATION_VERSION_V19` / `MIGRATION_SQL_V19` in `run_control_center_migrations`.
- [`database/src/schema/control_center.ts`](file:///c:/Users/adity/Merchant%20OS/database/src/schema/control_center.ts) — mirror new `platform_admin_sessions` (and any `platform_admin_totp`) columns in Drizzle.

### C. Shared Contracts
- [`shared/src/contracts/control_center.ts`](file:///c:/Users/adity/Merchant%20OS/shared/src/contracts/control_center.ts) — add `CloudApiEnvelope`, Phase B/C2 WebAuthn/TOTP/Recovery/Session/MFA-Stage contracts, reconcile `PlatformAdminMeResponse` & `PlatformAdminSessionDto`.
- [`shared/src/index.ts`](file:///c:/Users/adity/Merchant%20OS/shared/src/index.ts) — verify all newly added `control_center` symbols remain re-exported.

### D. Standalone Admin Portal (`apps/admin-portal`)
- [`apps/admin-portal/package.json`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/package.json) & `tsconfig.test.json` — only if adding lightweight QR-code SVG generator package (or pure TS QR matrix module) and running C2 portal tests.
- [`apps/admin-portal/src/services/api.ts`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/src/services/api.ts) — unwrap `CloudApiResponse.data`, normalize both backend error shapes & `errorCode`, add `429` & `PATCH`, abort listener cleanup.
- [`apps/admin-portal/src/types/routes.ts`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/src/types/routes.ts) — add authenticated routes (e.g., `/security`, `/recovery` or sub-routes).
- **New frontend modules (`apps/admin-portal/src/`):**
  - `context/AuthContext.tsx` (session boot check `/auth/session`, login/MFA/logout state, global `401` expiry handler)
  - `services/admin-auth.service.ts` (typed wrappers over `/api/v1/admin/auth/*`)
  - `services/webauthn.browser.ts` (`navigator.credentials.create/get` + `ArrayBuffer` <-> Base64URL conversion)
  - `components/ProtectedRoute.tsx`
  - `pages/SecuritySettingsPage.tsx` (Passkeys, TOTP enrollment QR/confirm, Active sessions + revoke, Change password, Regenerate recovery codes)
- [`apps/admin-portal/src/App.tsx`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/src/App.tsx), [`Layout.tsx`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/src/components/Layout.tsx), [`LoginPage.tsx`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/src/pages/LoginPage.tsx), [`DashboardPage.tsx`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/src/pages/DashboardPage.tsx), [`index.css`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/src/index.css) — wire real authentication UI, protected navigation shell, and live `/api/v1/admin/dashboard` metrics.

### E. Deployment Configuration & Test Suites
- [`.env.cloud.example`](file:///c:/Users/adity/Merchant%20OS/.env.cloud.example), [`docker-compose.cloud.yml`](file:///c:/Users/adity/Merchant%20OS/docker-compose.cloud.yml), [`docs/deployment/cloud_deployment_guide.md`](file:///c:/Users/adity/Merchant%20OS/docs/deployment/cloud_deployment_guide.md) — add `MOS_TOTP_ENCRYPTION_KEY` & WebAuthn RP ID deployment instructions.
- [`apps/desktop/src-tauri/tests/cloud_security_audit_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/cloud_security_audit_test.rs) — fix outdated `CloudConfig::default()` production tests missing `totp_encryption_key`, add HTTP CORS `OPTIONS` / pre-auth CSRF / redacted JSON token tests.
- [`apps/desktop/src-tauri/tests/control_center_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/control_center_test.rs) — align `test_phase_b_session_dual_delivery_and_host_cookie_format` and `test_phase_b_authenticators_management_and_minimum_factor_invariants` with hardened MFA policy; add MFA bypass, idle timeout, IDOR revocation, and Base64URL WebAuthn tests.
- [`apps/admin-portal/src/__tests__/portal_foundation.test.ts`](file:///c:/Users/adity/Merchant%20OS/apps/admin-portal/src/__tests__/portal_foundation.test.ts) (evolve `C1-07`/`C1-08` placeholders to C2 auth-boundary assertions) + new `auth_integration.test.ts` + [`tests/`](file:///c:/Users/adity/Merchant%20OS/tests) contract alignment tests.

---

## Audit Integrity Confirmation

- Zero application, backend, frontend, migration, schema, or test files were modified during Task C2.0.
- Frozen release tag `v0.1.0` (`e247206cfbd306db1614848388d47b7140509bc4`) remains untouched.
- Repository contains only the pre-existing workspace state plus this audit report.

