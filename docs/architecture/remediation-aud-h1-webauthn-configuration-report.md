# Merchant OS — AUD-H1 Remediation Report: WebAuthn Production Origin & RP ID Configuration

**Document ID:** `REMEDIATION-AUD-H1-WEBAUTHN-CONFIG-01`  
**Audit Finding Addressed:** `AUD-H1` (High — Phase C2.1.2 Post-Implementation Security Audit)  
**Active Git Branch / Baseline:** `main` | Frozen Release Tag `v0.1.0` (`e247206cfbd306db1614848388d47b7140509bc4`)  
**Status:** **`REMEDIATED & VERIFIED`**  
**Scope Boundary:** Strictly limited to `AUD-H1` (AUD-H2, AUD-H3, AUD-H4, and Medium/Low audit findings intentionally untouched).

---

## 1. Original Vulnerability (`AUD-H1`)

In `apps/desktop/src-tauri/src/cloud/api.rs` (`CloudApiRouter::dispatch_admin`, formerly lines 728–740), WebAuthn platform-administrator authentication hardcoded:
- Relying Party ID: `rp_id = "merchantos.local"`
- Default origin: `default_origin = "https://admin.merchantos.local"`
- Allowed origins: 9 static strings including **8 plaintext `http://localhost:*` / `http://127.0.0.1:*` development origins** (`5173`, `3000`, `8080`, `8081`).

Additionally, `verify_client_data` in `apps/desktop/src-tauri/src/control_center/webauthn.rs` contained a wildcard `clean_allowed == "*"` bypass check, and `verify_webauthn_register` / `verify_webauthn_login` did not cross-check the persisted challenge `rp_id` or origin-to-RP-ID domain consistency.

This created two severe production security failures:
1. Legitimate production HTTPS domains could not be configured for WebAuthn passkey registration or login (`rpIdHash` and `origin` mismatches).
2. Plaintext `http://localhost:*` and `http://127.0.0.1:*` origins were accepted by the WebAuthn verification layer even when `MERCHANT_OS_ENV=production`.

---

## 2. Root Cause

- `CloudConfig` (`apps/desktop/src-tauri/src/cloud/config.rs`) lacked explicit runtime WebAuthn configuration fields (`webauthn_rp_id`, `webauthn_allowed_origins`) and startup validation.
- `CloudHttpServer::handle_connection` (`apps/desktop/src-tauri/src/cloud/server.rs`) dispatched requests via `CloudApiRouter::dispatch(conn, &service, &cloud_req)` without passing runtime `CloudConfig`, causing `dispatch_admin` to rely on hardcoded development constants.

---

## 3. Files Inspected

- [`apps/desktop/src-tauri/src/cloud/config.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/config.rs)
- [`apps/desktop/src-tauri/src/cloud/api.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs)
- [`apps/desktop/src-tauri/src/cloud/server.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs)
- [`apps/desktop/src-tauri/src/control_center/webauthn.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/webauthn.rs)
- [`apps/desktop/src-tauri/src/control_center/service.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs)
- [`apps/desktop/src-tauri/src/bin/cloud_server.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/bin/cloud_server.rs)
- [`.env.cloud.example`](file:///c:/Users/adity/Merchant%20OS/.env.cloud.example)
- [`docker-compose.cloud.yml`](file:///c:/Users/adity/Merchant%20OS/docker-compose.cloud.yml)
- [`apps/desktop/src-tauri/tests/cloud_security_audit_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/cloud_security_audit_test.rs)
- [`apps/desktop/src-tauri/tests/cloud_deployment_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/cloud_deployment_test.rs)
- [`apps/desktop/src-tauri/tests/cloud_infrastructure_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/cloud_infrastructure_test.rs)

---

## 4. Files Modified

### Production Code & Deployment Templates
- [`apps/desktop/src-tauri/src/control_center/webauthn.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/webauthn.rs): Added strict RFC 6454 origin parser and RP ID / origin validators (`parse_webauthn_origin`, `is_loopback_or_local_host`, `validate_webauthn_rp_id`, `is_origin_host_consistent_with_rp_id`, `is_origin_consistent_with_rp_id`, `validate_webauthn_origin`); hardened `verify_client_data` to reject empty lists, reject wildcards (`*`), validate origin syntax, and perform exact origin matching.
- [`apps/desktop/src-tauri/src/cloud/config.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/config.rs): Extended canonical `CloudConfig` with `webauthn_rp_id` (`MERCHANT_OS_WEBAUTHN_RP_ID`) and `webauthn_allowed_origins` (`MERCHANT_OS_WEBAUTHN_ALLOWED_ORIGINS`); cleared development WebAuthn defaults automatically in `from_env()` when `environment == Environment::Production`; added `validate_webauthn()` invoked by `CloudConfig::validate()` for all environments; added WebAuthn fields to `safe_summary()`.
- [`apps/desktop/src-tauri/src/control_center/service.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs): Updated `verify_webauthn_register` and `verify_webauthn_login` to verify `challenge.rp_id == rp_id` and `is_origin_consistent_with_rp_id(&client_data.origin, rp_id)` in addition to exact `allowed_origins` matching and `rpIdHash` verification.
- [`apps/desktop/src-tauri/src/cloud/api.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs): Added `CloudApiRouter::dispatch_with_config(..., config: &CloudConfig)`; removed all hardcoded `merchantos.local` and localhost origins from `dispatch_admin`; sourced `rp_id`, `allowed_origins`, and `default_origin` strictly from `config`; added fail-closed `config.validate_webauthn()` guard on all 6 WebAuthn endpoints (login, registration, and recovery registration).
- [`apps/desktop/src-tauri/src/cloud/server.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs): Enforced fail-closed `self.config.validate()?` at `CloudHttpServer::start()` before socket bind, and dispatched requests via `CloudApiRouter::dispatch_with_config(conn, &service, &cloud_req, &config)`.
- [`apps/desktop/src-tauri/src/bin/cloud_server.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/bin/cloud_server.rs): Documented `MERCHANT_OS_WEBAUTHN_RP_ID`, `MERCHANT_OS_WEBAUTHN_ALLOWED_ORIGINS`, and `MOS_TOTP_ENCRYPTION_KEY` in `--help`.
- [`.env.cloud.example`](file:///c:/Users/adity/Merchant%20OS/.env.cloud.example) & [`docker-compose.cloud.yml`](file:///c:/Users/adity/Merchant%20OS/docker-compose.cloud.yml): Added explicit placeholder entries for `MERCHANT_OS_WEBAUTHN_RP_ID`, `MERCHANT_OS_WEBAUTHN_ALLOWED_ORIGINS`, and `MOS_TOTP_ENCRYPTION_KEY`.

### Tests & Documentation
- [`apps/desktop/src-tauri/tests/cloud_security_audit_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/cloud_security_audit_test.rs): Updated existing `CloudConfig` fixtures and added 4 comprehensive AUD-H1 tests covering all 12 required scenarios.
- [`apps/desktop/src-tauri/tests/cloud_deployment_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/cloud_deployment_test.rs) & [`apps/desktop/src-tauri/tests/cloud_infrastructure_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/cloud_infrastructure_test.rs): Updated existing `CloudConfig` struct literals and production `--validate` CLI test with explicit WebAuthn fields.
- [`docs/architecture/remediation-aud-h1-webauthn-configuration-report.md`](file:///c:/Users/adity/Merchant%20OS/docs/architecture/remediation-aud-h1-webauthn-configuration-report.md) *(this report)*.

---

## 5. Configuration Design

Reused the canonical `CloudConfig` (`MERCHANT_OS_*`) system with zero parallel configuration mechanisms:

| Environment Variable | `CloudConfig` Field | Production Requirement | Development Default |
| :--- | :--- | :--- | :--- |
| `MERCHANT_OS_WEBAUTHN_RP_ID` | `webauthn_rp_id: String` | **Required.** Explicit multi-label domain (no scheme/port/path/wildcard/IP/`localhost`/`127.0.0.1`/`*.local`). | `"localhost"` |
| `MERCHANT_OS_WEBAUTHN_ALLOWED_ORIGINS` | `webauthn_allowed_origins: Vec<String>` | **Required.** Non-empty comma-separated explicit `https://` origins, each matching or a subdomain of `webauthn_rp_id`. | `["http://localhost:5173", "http://localhost:1420"]` |

Trusted origins and RP ID are **never** inferred from HTTP `Host`, `Origin`, or `Referer` request headers.

---

## 6. Production Security Behavior

When `config.environment == Environment::Production`:
1. `CloudConfig::from_env()` immediately clears development defaults (`webauthn_rp_id.clear()`, `webauthn_allowed_origins.clear()`) before reading environment variables so localhost defaults can never leak into production.
2. `CloudConfig::validate()` (invoked at CLI startup, `--validate`, and `CloudHttpServer::start()`) fails closed if:
   - `webauthn_rp_id` is empty, malformed, single-label, an IP address, `localhost`, `127.0.0.1`, `::1`, `0.0.0.0`, `merchantos.local`, `*.local`, or `*.localhost`.
   - `webauthn_allowed_origins` is empty or contains wildcards (`*`), paths/queries/fragments/userinfo, non-HTTPS (`http://`, `tauri://`, etc.), or any localhost/loopback/`.local` host.
   - Any configured origin host is not identical to or a valid `.`-delimited subdomain of `webauthn_rp_id` (e.g., `https://evil-merchantos.com` and `https://merchantos.com` for `rp_id = "admin.merchantos.com"` are rejected).
3. Defense-in-depth: Every WebAuthn route in `CloudApiRouter::dispatch_admin` re-checks `config.validate_webauthn()` and returns `500 INTERNAL_ERROR` if invalid.
4. During both registration and authentication, `rpIdHash` (SHA-256 of configured `rp_id`), `challenge.rp_id`, exact `clientData.origin` membership in `webauthn_allowed_origins`, and `origin`-to-`rp_id` consistency are strictly verified.

---

## 7. Development Behavior

When `config.environment` is `Environment::Development` or `Environment::Test`:
- Explicit localhost/loopback HTTP origins (`http://localhost:<port>`, `http://127.0.0.1:<port>`) are permitted **only when explicitly configured** in `webauthn_allowed_origins` and consistent with `webauthn_rp_id` (e.g., `rp_id = "localhost"` with `http://localhost:5173`, or `rp_id = "127.0.0.1"` with `http://127.0.0.1:5173`).
- Non-loopback `http://` origins (e.g., `http://insecure.example.com`) and wildcards (`*`) are rejected even in development.
- Unconfigured development ports/origins (e.g., `http://localhost:3000` when only `http://localhost:5173` is configured) are rejected during WebAuthn verification.

---

## 8. Tests Added or Modified

Added in [`apps/desktop/src-tauri/tests/cloud_security_audit_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/cloud_security_audit_test.rs) (Section 11):
1. `test_aud_h1_production_webauthn_config_validation_matrix`: Verifies scenarios 1–7 (valid production HTTPS origin, invalid production HTTP origin, production `localhost` rejection, production `127.0.0.1` rejection, production `merchantos.local` rejection, missing production RP ID, missing production allowed origins, wildcard rejection, and invalid RP ID/origin relationships including suffix spoofing `evil-merchantos.com` and parent-domain mismatch).
2. `test_aud_h1_cli_validate_fails_closed_when_production_webauthn_env_missing`: Spawns the real `merchant-os-cloud --validate` binary to prove production fails closed when `MERCHANT_OS_WEBAUTHN_RP_ID` or `MERCHANT_OS_WEBAUTHN_ALLOWED_ORIGINS` is unset or set to localhost (verifying development defaults never leak into production).
3. `test_aud_h1_development_explicit_localhost_and_unconfigured_origin_rejection`: Verifies scenarios 8 & 9 (explicit dev `localhost` and `127.0.0.1` validation, wildcard `*` rejection in `verify_client_data`, and real TCP HTTP WebAuthn registration rejecting an unconfigured dev origin `http://localhost:3000` when only `http://localhost:5173` is configured).
4. `test_aud_h1_http_webauthn_registration_and_auth_use_configured_rp_id_and_reject_untrusted_origins`: Verifies scenarios 10, 11, & 12 over real TCP HTTP against custom `rp_id = "corp.example.com"` and `origin = "https://admin.corp.example.com"` — proves registration and authentication return and verify `corp.example.com`, reject untrusted `https://evil.example.com`, reject `http://localhost:5173`, reject stale `merchantos.local` `rpIdHash`, and succeed with cookie-only session delivery on matching `rpIdHash` + configured HTTPS origin.

Updated existing `CloudConfig` struct literals / fixtures in `cloud_deployment_test.rs`, `cloud_infrastructure_test.rs`, and `cloud_security_audit_test.rs` to provide explicit WebAuthn fields.

---

## 9. Exact Verification Results

All commands were executed sequentially against the saved state:

| # | Command | Exit Code | Observed Result |
| :---: | :--- | :---: | :--- |
| 1 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test cloud_security_audit_test` | `0` | **43 passed, 0 failed** (including all 4 new AUD-H1 tests) |
| 2 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test control_center_test --test cloud_infrastructure_test --test cloud_deployment_test` | `0` | **`cloud_deployment_test`: 16/16**; **`cloud_infrastructure_test`: 18/18**; **`control_center_test`: 85/85** (all 0 failed) |
| 3 | `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --bins` | `0` | Both `desktop` and `merchant-os-cloud` compiled with 0 warnings / 0 errors |
| 4 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --no-run` | `0` | All Rust library, binary, and integration test targets compiled cleanly |

*(TypeScript / `@merchant-os/shared` contracts were not modified during AUD-H1 remediation.)*

---

## 10. Remaining Limitations

- Per §6 scope restrictions, the remaining C2.1.2 audit findings were intentionally left untouched in this task and still require remediation before Phase C2.1.3:
  - **`AUD-H2`:** Multi-connection concurrency / TOCTOU races across MFA state transitions (`delete_authenticator`, `enroll_totp`, `totp_login` timestep update, `verify_webauthn_register`, `verify_webauthn_register_via_recovery`).
  - **`AUD-H3`:** Step 1 recovery token (`tok_recov_*`) plaintext storage in `platform_admin_auth_challenges`.
  - **`AUD-H4`:** WebAuthn `sign_count == 0` clone-detection bypass when `previous_sign_count > 0`.
  - **Medium/Low findings:** `AUD-M1`–`AUD-M5`, `AUD-L1`–`AUD-L2`.
- `CloudApiRouter::dispatch` (legacy 3-argument helper used by internal unit tests) delegates to `dispatch_with_config(..., &CloudConfig::default())`; production HTTP traffic always passes runtime `CloudConfig` via `CloudHttpServer::handle_connection` -> `dispatch_with_config`.

---

## 11. Git State & Safety Confirmations

- **Active Branch:** `main`
- **Staged Changes (`git diff --cached --name-only`):** Empty (0 staged files)
- **Frozen `v0.1.0` Tag (`git rev-parse v0.1.0`):** `e247206cfbd306db1614848388d47b7140509bc4` (untouched)
- **No Git Write Operations:** Confirmed — zero `git add`, `commit`, `push`, `tag`, `reset`, or destructive commands were executed.
- **Secrets & `.env` Protection:** Confirmed — `.env.local` and `.env` were never touched; only template `.env.cloud.example` was updated with non-secret placeholders.
