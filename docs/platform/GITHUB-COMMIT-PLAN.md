# Merchant OS — Final GitHub Commit Preparation Plan

**Date:** 2026-12-10  
**Repository:** `C:\Users\adity\Merchant OS` (`main` @ `ecfdd8a76e4f0a280b187dd795b6f24ae0048ce1`, remote `origin` -> `git@github.com:MRHELL-dev/Merchant-OS.git`)  
**Safety Verification:** Zero files staged (`staged_count=0`), zero commits/pushes/resets/clean/stash run, `apps/desktop/src-tauri/gen/android/` (`40` files) untouched, production (`merchant_os.db` `794,624` B) and development (`dev_merchant_os.db` `4,096` B) databases untouched.

---

## 1. `Cargo.lock` Tracking Change

- **Modified File:** `.gitignore` (`1` line removed from `# Rust / Cargo` section: `Cargo.lock`). All other ignore protections (`node_modules/`, `dist/`, `dist-test/`, `target/`, `*.o`, `WebView2Loader.dll`, `*.db*`, `*.sqlite*`, `*.mosbackup`, `*.apk`, `*.aab`, `*.jks`, `*.keystore`, `*.p12`, `*.pfx`, `*.pem`, `*.key`, `.env`, `.env.*`, `!.env.example`, `!.env.*.example`, IDE files) were preserved verbatim.
- **Verification (`git check-ignore -v apps/desktop/src-tauri/Cargo.lock`):** Returned exit code `1` (not ignored).
- **Working-Tree Status:** `?? apps/desktop/src-tauri/Cargo.lock` (`137,958` bytes) now appears as eligible for Git tracking and remains **unstaged**.

---

## 2. Files Deliberately Excluded From Commits

| Exclusion | File Count | Status / Reason |
| :--- | :---: | :--- |
| **`apps/desktop/src-tauri/gen/android/`** | `40` untracked files | Pre-Phase-7.2B incomplete Tauri Android scaffold (missing `app/tauri.build.gradle.kts`, `"cdylib"`, and Phase 7.2B APK fixes). Left completely unmodified and **must not be staged** in this GitHub sync. |
| **Gitignored Build & Runtime Artifacts (`!!`)** | — | `apps/admin-portal/dist-test/` (`11` compiled JS files), `apps/desktop/dist/`, `apps/admin-portal/dist/`, `database/dist/`, `shared/dist/`, `tests/dist/`, `apps/desktop/src-tauri/target/`, `apps/desktop/src-tauri/WebView2Loader.dll`, `apps/desktop/src-tauri/manifest.o`, `gen/android/.gradle/`, `gen/android/buildSrc/.gradle/`, `node_modules/`. |

---

## 3. Proposed Commit Groups & Exact File Lists

Total expanded `git status --short -uall` entries after including `docs/platform/GITHUB-COMMIT-PLAN.md`: **`347`** (`307` files across Commit Groups 1–7 + `40` excluded files in `apps/desktop/src-tauri/gen/android/`).

### Group 1 — `.gitignore` & Deterministic Rust Lockfile (`2` files)
**Purpose:** Harden repository ignore protections (`dist-test/`, `.env.*`, `*.mosbackup`, mobile build/signing artifacts) and begin tracking `Cargo.lock` for deterministic desktop, cloud, and Android builds.
- `M .gitignore`
- `?? apps/desktop/src-tauri/Cargo.lock`

### Group 2 — Workspace Scripts, Database Schemas, SQL Migrations & Shared Contracts (`55` files)
**Purpose:** Establish Merchant OS 2.0 Drizzle schema extensions, SQLite migrations `0002`–`0020`, workspace dev/build scripts, and typed shared IPC contracts.
- `M package.json`
- `M database/src/schema/index.ts`
- `M database/src/schema/orders.ts`
- `?? database/src/schema/auth_session.ts`
- `?? database/src/schema/cloud.ts`
- `?? database/src/schema/control_center.ts`
- `?? database/src/schema/device_auth.ts`
- `?? database/src/schema/identity.ts`
- `?? database/src/schema/license.ts`
- `?? database/src/schema/notifications.ts`
- `?? database/src/schema/subscription.ts`
- `?? database/src/schema/sync.ts`
- `?? database/migrations/0002_build01_identity_foundation.sql`
- `?? database/migrations/0003_build02_auth_sessions.sql`
- `?? database/migrations/0004_build03_device_authorization.sql`
- `?? database/migrations/0005_build04_subscription_entitlement.sql`
- `?? database/migrations/0006_build05_license_foundation.sql`
- `?? database/migrations/0007_build06a_cloud_account_foundation.sql`
- `?? database/migrations/0008_build06b_control_center.sql`
- `?? database/migrations/0009_build06c_cloud_sync.sql`
- `?? database/migrations/0010_build06d_sync_worker.sql`
- `?? database/migrations/0011_step23_cloud_device_pairing.sql`
- `?? database/migrations/0012_step23b4_user_challenge_binding.sql`
- `?? database/migrations/0013_step23b5_operator_auth.sql`
- `?? database/migrations/0014_step24_whatsapp_ordering.sql`
- `?? database/migrations/0015_step25_order_notifications.sql`
- `?? database/migrations/0016_step26_platform_admin_security_hardening.sql`
- `?? database/migrations/0017_step27_platform_admin_auth_hardening.sql`
- `?? database/migrations/0018_step28_mandatory_mfa_enforcement.sql`
- `?? database/migrations/0019_step29_hash_recovery_tokens.sql`
- `?? database/migrations/0020_step30_recovery_mfa_hardening.sql`
- `M shared/src/index.ts`
- `?? shared/src/contracts/ai.ts`
- `?? shared/src/contracts/auth.ts`
- `?? shared/src/contracts/auth_session.ts`
- `?? shared/src/contracts/backup.ts`
- `?? shared/src/contracts/catalog.ts`
- `?? shared/src/contracts/cloud.ts`
- `?? shared/src/contracts/common.ts`
- `?? shared/src/contracts/control_center.ts`
- `?? shared/src/contracts/counterparties.ts`
- `?? shared/src/contracts/dashboard.ts`
- `?? shared/src/contracts/device_auth.ts`
- `?? shared/src/contracts/finance.ts`
- `?? shared/src/contracts/identity.ts`
- `?? shared/src/contracts/inventory.ts`
- `?? shared/src/contracts/license.ts`
- `?? shared/src/contracts/notifications.ts`
- `?? shared/src/contracts/orders.ts`
- `?? shared/src/contracts/purchases.ts`
- `?? shared/src/contracts/returns.ts`
- `?? shared/src/contracts/sales.ts`
- `?? shared/src/contracts/subscription.ts`
- `?? shared/src/contracts/sync.ts`
- `?? shared/src/contracts/whatsapp.ts`

### Group 3 — Rust Backend Modules, Build Config & Wave 6/6.2 Security Hardening (`89` files)
**Purpose:** Implement identity/auth-session/device-auth/keystore/subscription/license/cloud/control-center/sync/whatsapp/notification backend engines, timestamp normalization, `merchant-os-cloud` server binary, and Wave 6 / 6.2 security fixes (backup RBAC, canonical path & junction containment, single-read restore TOCTOU remediation, strict session validation, and error token sanitization).
- `M apps/desktop/src-tauri/Cargo.toml`
- `M apps/desktop/src-tauri/build.rs`
- `M apps/desktop/src-tauri/src/auth/error.rs`
- `M apps/desktop/src-tauri/src/auth/service.rs`
- `M apps/desktop/src-tauri/src/backup/mod.rs`
- `M apps/desktop/src-tauri/src/commands.rs`
- `M apps/desktop/src-tauri/src/db/migration.rs`
- `M apps/desktop/src-tauri/src/db/mod.rs`
- `?? apps/desktop/src-tauri/src/db/time.rs`
- `M apps/desktop/src-tauri/src/engine/transaction.rs`
- `M apps/desktop/src-tauri/src/lib.rs`
- `?? apps/desktop/src-tauri/src/auth_session/commands.rs`
- `?? apps/desktop/src-tauri/src/auth_session/error.rs`
- `?? apps/desktop/src-tauri/src/auth_session/mod.rs`
- `?? apps/desktop/src-tauri/src/auth_session/models.rs`
- `?? apps/desktop/src-tauri/src/auth_session/repository.rs`
- `?? apps/desktop/src-tauri/src/auth_session/service.rs`
- `?? apps/desktop/src-tauri/src/auth_session/sms.rs`
- `?? apps/desktop/src-tauri/src/bin/cloud_server.rs`
- `?? apps/desktop/src-tauri/src/cloud/api.rs`
- `?? apps/desktop/src-tauri/src/cloud/commands.rs`
- `?? apps/desktop/src-tauri/src/cloud/config.rs`
- `?? apps/desktop/src-tauri/src/cloud/crypto.rs`
- `?? apps/desktop/src-tauri/src/cloud/db.rs`
- `?? apps/desktop/src-tauri/src/cloud/error.rs`
- `?? apps/desktop/src-tauri/src/cloud/mod.rs`
- `?? apps/desktop/src-tauri/src/cloud/models.rs`
- `?? apps/desktop/src-tauri/src/cloud/repository.rs`
- `?? apps/desktop/src-tauri/src/cloud/server.rs`
- `?? apps/desktop/src-tauri/src/cloud/service.rs`
- `?? apps/desktop/src-tauri/src/control_center/commands.rs`
- `?? apps/desktop/src-tauri/src/control_center/csrf.rs`
- `?? apps/desktop/src-tauri/src/control_center/error.rs`
- `?? apps/desktop/src-tauri/src/control_center/mod.rs`
- `?? apps/desktop/src-tauri/src/control_center/models.rs`
- `?? apps/desktop/src-tauri/src/control_center/rate_limit.rs`
- `?? apps/desktop/src-tauri/src/control_center/repository.rs`
- `?? apps/desktop/src-tauri/src/control_center/service.rs`
- `?? apps/desktop/src-tauri/src/control_center/totp.rs`
- `?? apps/desktop/src-tauri/src/control_center/webauthn.rs`
- `?? apps/desktop/src-tauri/src/device_auth/commands.rs`
- `?? apps/desktop/src-tauri/src/device_auth/error.rs`
- `?? apps/desktop/src-tauri/src/device_auth/mod.rs`
- `?? apps/desktop/src-tauri/src/device_auth/models.rs`
- `?? apps/desktop/src-tauri/src/device_auth/repository.rs`
- `?? apps/desktop/src-tauri/src/device_auth/service.rs`
- `?? apps/desktop/src-tauri/src/identity/commands.rs`
- `?? apps/desktop/src-tauri/src/identity/error.rs`
- `?? apps/desktop/src-tauri/src/identity/mod.rs`
- `?? apps/desktop/src-tauri/src/identity/models.rs`
- `?? apps/desktop/src-tauri/src/identity/repository.rs`
- `?? apps/desktop/src-tauri/src/identity/service.rs`
- `?? apps/desktop/src-tauri/src/keystore/commands.rs`
- `?? apps/desktop/src-tauri/src/keystore/error.rs`
- `?? apps/desktop/src-tauri/src/keystore/migration.rs`
- `?? apps/desktop/src-tauri/src/keystore/mod.rs`
- `?? apps/desktop/src-tauri/src/keystore/models.rs`
- `?? apps/desktop/src-tauri/src/keystore/provider.rs`
- `?? apps/desktop/src-tauri/src/keystore/service.rs`
- `?? apps/desktop/src-tauri/src/license/clock.rs`
- `?? apps/desktop/src-tauri/src/license/commands.rs`
- `?? apps/desktop/src-tauri/src/license/crypto.rs`
- `?? apps/desktop/src-tauri/src/license/error.rs`
- `?? apps/desktop/src-tauri/src/license/mod.rs`
- `?? apps/desktop/src-tauri/src/license/models.rs`
- `?? apps/desktop/src-tauri/src/license/repository.rs`
- `?? apps/desktop/src-tauri/src/license/service.rs`
- `?? apps/desktop/src-tauri/src/notification/commands.rs`
- `?? apps/desktop/src-tauri/src/notification/mod.rs`
- `?? apps/desktop/src-tauri/src/notification/models.rs`
- `?? apps/desktop/src-tauri/src/notification/service.rs`
- `?? apps/desktop/src-tauri/src/subscription/commands.rs`
- `?? apps/desktop/src-tauri/src/subscription/error.rs`
- `?? apps/desktop/src-tauri/src/subscription/mod.rs`
- `?? apps/desktop/src-tauri/src/subscription/models.rs`
- `?? apps/desktop/src-tauri/src/subscription/repository.rs`
- `?? apps/desktop/src-tauri/src/subscription/service.rs`
- `?? apps/desktop/src-tauri/src/sync/commands.rs`
- `?? apps/desktop/src-tauri/src/sync/error.rs`
- `?? apps/desktop/src-tauri/src/sync/mod.rs`
- `?? apps/desktop/src-tauri/src/sync/models.rs`
- `?? apps/desktop/src-tauri/src/sync/outbox.rs`
- `?? apps/desktop/src-tauri/src/sync/service.rs`
- `?? apps/desktop/src-tauri/src/sync/worker.rs`
- `?? apps/desktop/src-tauri/src/whatsapp/commands.rs`
- `?? apps/desktop/src-tauri/src/whatsapp/error.rs`
- `?? apps/desktop/src-tauri/src/whatsapp/mod.rs`
- `?? apps/desktop/src-tauri/src/whatsapp/models.rs`
- `?? apps/desktop/src-tauri/src/whatsapp/service.rs`

### Group 4 — Rust Integration & Security Regression Test Suites (`35` files)
**Purpose:** Commit updated core integration tests and all 28 new Rust feature, hardening, cloud, sync, auth, license, and Wave 6/6.2 security test suites.
- `M apps/desktop/src-tauri/tests/customer_orders_ipc_test.rs`
- `M apps/desktop/src-tauri/tests/daily_report_test.rs`
- `M apps/desktop/src-tauri/tests/hardening_stress_test.rs`
- `M apps/desktop/src-tauri/tests/purchase_ipc_test.rs`
- `M apps/desktop/src-tauri/tests/release_review_e2e_test.rs`
- `M apps/desktop/src-tauri/tests/sales_ipc_test.rs`
- `M apps/desktop/src-tauri/tests/stock_corrections_ipc_test.rs`
- `?? apps/desktop/src-tauri/tests/auth_session_test.rs`
- `?? apps/desktop/src-tauri/tests/cloud_auth_challenge_test.rs`
- `?? apps/desktop/src-tauri/tests/cloud_backend_test.rs`
- `?? apps/desktop/src-tauri/tests/cloud_bootstrap_test.rs`
- `?? apps/desktop/src-tauri/tests/cloud_deployment_test.rs`
- `?? apps/desktop/src-tauri/tests/cloud_infrastructure_test.rs`
- `?? apps/desktop/src-tauri/tests/cloud_pairing_flow_test.rs`
- `?? apps/desktop/src-tauri/tests/cloud_pairing_migration_test.rs`
- `?? apps/desktop/src-tauri/tests/cloud_security_audit_test.rs`
- `?? apps/desktop/src-tauri/tests/control_center_test.rs`
- `?? apps/desktop/src-tauri/tests/cross_platform_mobile_test.rs`
- `?? apps/desktop/src-tauri/tests/device_auth_test.rs`
- `?? apps/desktop/src-tauri/tests/device_keystore_test.rs`
- `?? apps/desktop/src-tauri/tests/first_run_offline_startup_test.rs`
- `?? apps/desktop/src-tauri/tests/history_timestamps_test.rs`
- `?? apps/desktop/src-tauri/tests/hybrid_operator_auth_test.rs`
- `?? apps/desktop/src-tauri/tests/identity_foundation_test.rs`
- `?? apps/desktop/src-tauri/tests/license_test.rs`
- `?? apps/desktop/src-tauri/tests/mobile_otp_auth_test.rs`
- `?? apps/desktop/src-tauri/tests/order_notification_test.rs`
- `?? apps/desktop/src-tauri/tests/pos_customer_sync_test.rs`
- `?? apps/desktop/src-tauri/tests/pos_search_test.rs`
- `?? apps/desktop/src-tauri/tests/reseller_protection_test.rs`
- `?? apps/desktop/src-tauri/tests/subscription_test.rs`
- `?? apps/desktop/src-tauri/tests/sync_foundation_test.rs`
- `?? apps/desktop/src-tauri/tests/sync_worker_test.rs`
- `?? apps/desktop/src-tauri/tests/wave6_security_test.rs`
- `?? apps/desktop/src-tauri/tests/whatsapp_ordering_test.rs`

### Group 5 — Desktop React Frontend Modularization, UI Waves 1–5 & Frontend Tests (`57` files)
**Purpose:** Commit typed IPC service modules, extracted UI components/workspaces, formatting/timestamp utilities, ErrorBoundary protection, Phase 2.1 unified modal system, Waves 1–5 responsive/display fixes, and desktop `node --test` suites.
- `M apps/desktop/src/App.tsx`
- `M apps/desktop/src/index.css`
- `M apps/desktop/src/main.tsx`
- `?? apps/desktop/src/components/ErrorBoundary.tsx`
- `?? apps/desktop/src/components/NotificationCenterModal.tsx`
- `?? apps/desktop/src/components/StockAdjustmentsAuditLog.tsx`
- `?? apps/desktop/src/components/WhatsAppOrderingModal.tsx`
- `?? apps/desktop/src/services/ai.service.ts`
- `?? apps/desktop/src/services/auth.service.ts`
- `?? apps/desktop/src/services/backup.service.ts`
- `?? apps/desktop/src/services/business-profile.service.ts`
- `?? apps/desktop/src/services/catalog.service.ts`
- `?? apps/desktop/src/services/control-center.service.ts`
- `?? apps/desktop/src/services/credits.service.ts`
- `?? apps/desktop/src/services/dashboard.service.ts`
- `?? apps/desktop/src/services/device-identity.service.ts`
- `?? apps/desktop/src/services/device-pairing.service.ts`
- `?? apps/desktop/src/services/expenses.service.ts`
- `?? apps/desktop/src/services/index.ts`
- `?? apps/desktop/src/services/license.service.ts`
- `?? apps/desktop/src/services/notification.service.ts`
- `?? apps/desktop/src/services/orders.service.ts`
- `?? apps/desktop/src/services/purchases.service.ts`
- `?? apps/desktop/src/services/reports.service.ts`
- `?? apps/desktop/src/services/returns.service.ts`
- `?? apps/desktop/src/services/sales.service.ts`
- `?? apps/desktop/src/services/staff.service.ts`
- `?? apps/desktop/src/services/stock-corrections.service.ts`
- `?? apps/desktop/src/services/subscription.service.ts`
- `?? apps/desktop/src/services/supplier-payments.service.ts`
- `?? apps/desktop/src/services/sync.service.ts`
- `?? apps/desktop/src/services/system.service.ts`
- `?? apps/desktop/src/services/unified-history.service.ts`
- `?? apps/desktop/src/services/whatsapp.service.ts`
- `?? apps/desktop/src/utils/conflict-display.ts`
- `?? apps/desktop/src/utils/currency-display.ts`
- `?? apps/desktop/src/utils/dashboard-display.ts`
- `?? apps/desktop/src/utils/header-status.ts`
- `?? apps/desktop/src/utils/pos-search.ts`
- `?? apps/desktop/src/utils/purchase-search.ts`
- `?? apps/desktop/src/utils/stock-display.ts`
- `?? apps/desktop/src/utils/text-display.ts`
- `?? apps/desktop/src/utils/timestamps.ts`
- `?? apps/desktop/src/workspaces/AiAssistantWorkspace.tsx`
- `?? apps/desktop/src/workspaces/ConflictCenter.tsx`
- `?? apps/desktop/src/workspaces/ControlCenterWorkspace.tsx`
- `?? apps/desktop/src/workspaces/SyncDashboard.tsx`
- `?? apps/desktop/tests/conflict-display.test.ts`
- `?? apps/desktop/tests/currency-display.test.ts`
- `?? apps/desktop/tests/error-boundary.test.ts`
- `?? apps/desktop/tests/header-status.test.ts`
- `?? apps/desktop/tests/pos-search.test.ts`
- `?? apps/desktop/tests/purchase-search.test.ts`
- `?? apps/desktop/tests/stock-display.test.ts`
- `?? apps/desktop/tests/timestamps.test.ts`
- `?? apps/desktop/tests/wave3-display.test.ts`
- `?? apps/desktop/tests/wave5-display.test.ts`

### Group 6 — Platform Admin Portal & Cloud Container Deployment (`23` files)
**Purpose:** Add the standalone web Platform Administration Portal (`@merchant-os/admin-portal`) and cloud server Docker deployment templates (`dist-test/` automatically excluded by `.gitignore`).
- `?? .dockerignore`
- `?? .env.cloud.example`
- `?? Dockerfile.cloud`
- `?? docker-compose.cloud.yml`
- `?? apps/admin-portal/.env.example`
- `?? apps/admin-portal/index.html`
- `?? apps/admin-portal/package.json`
- `?? apps/admin-portal/src/App.tsx`
- `?? apps/admin-portal/src/__tests__/portal_foundation.test.ts`
- `?? apps/admin-portal/src/components/ErrorBoundary.tsx`
- `?? apps/admin-portal/src/components/Layout.tsx`
- `?? apps/admin-portal/src/index.css`
- `?? apps/admin-portal/src/main.tsx`
- `?? apps/admin-portal/src/pages/DashboardPage.tsx`
- `?? apps/admin-portal/src/pages/LoginPage.tsx`
- `?? apps/admin-portal/src/pages/NotFoundPage.tsx`
- `?? apps/admin-portal/src/routes/router.tsx`
- `?? apps/admin-portal/src/services/api.ts`
- `?? apps/admin-portal/src/types/routes.ts`
- `?? apps/admin-portal/src/vite-env.d.ts`
- `?? apps/admin-portal/tsconfig.json`
- `?? apps/admin-portal/tsconfig.test.json`
- `?? apps/admin-portal/vite.config.ts`

### Group 7 — Developer Scripts, Obsolete Directory Cleanup & Documentation (`46` entries)
**Purpose:** Add dev mode launcher scripts, preserve architecture/security/UI-audit/review/deployment/platform reports, and remove empty legacy placeholder `core/` and `domains/` READMEs.
- `D core/README.md`
- `D domains/README.md`
- `?? scripts/dev-desktop.cmd`
- `?? scripts/dev-desktop.ps1`
- `?? docs/architecture/business-domains.md`
- `?? docs/architecture/core-engines.md`
- `?? docs/architecture/maintenance-cloud-security-audit-test-report.md`
- `?? docs/architecture/maintenance-hardening-stress-test-report.md`
- `?? docs/architecture/phase-c2-1-1-session-token-confidentiality-report.md`
- `?? docs/architecture/phase-c2-1-2-mandatory-mfa-enforcement-report.md`
- `?? docs/architecture/phase-c2-1-2-post-implementation-security-audit.md`
- `?? docs/architecture/phase-c2-authentication-integration-audit.md`
- `?? docs/architecture/phase-c2-medium-findings-independent-security-audit.md`
- `?? docs/architecture/platform-administration-portal-architecture.md`
- `?? docs/architecture/remediation-aud-h1-webauthn-configuration-report.md`
- `?? docs/architecture/remediation-aud-h3-recovery-token-hashing-report.md`
- `?? docs/architecture/remediation-aud-h4-webauthn-counter-report.md`
- `?? docs/architecture/remediation/aud-h1-h3-h4-independent-security-audit.md`
- `?? docs/architecture/remediation/aud-h2-independent-transaction-integrity-audit.md`
- `?? docs/architecture/remediation/aud-m1-final-cleanup-implementation-report.md`
- `?? docs/architecture/remediation/aud-m1-final-closure-verification.md`
- `?? docs/architecture/remediation/aud-m1-final-independent-security-verification.md`
- `?? docs/architecture/remediation/aud-m1-final-security-gap-remediation-report.md`
- `?? docs/architecture/remediation/aud-m1-final-targeted-security-verification.md`
- `?? docs/architecture/remediation/aud-m1-recovery-mfa-lifecycle-investigation.md`
- `?? docs/architecture/remediation/aud-m1-recovery-mfa-lifecycle-remediation-report.md`
- `?? docs/architecture/remediation/aud-m2-final-independent-security-verification.md`
- `?? docs/architecture/remediation/aud-m2-session-revocation-ownership-audit.md`
- `?? docs/architecture/remediation/aud-m2-session-revocation-ownership-remediation-report.md`
- `?? docs/architecture/remediation/aud-m4-cors-csrf-remediation-report.md`
- `?? docs/architecture/remediation/aud-m4-wildcard-origin-hardening-report.md`
- `?? docs/architecture/remediation/remediation-aud-h2-mfa-concurrency-report.md`
- `?? docs/deployment/cloud_deployment_guide.md`
- `?? docs/deployment/staging_deployment_runbook.md`
- `?? docs/platform/GITHUB-COMMIT-PLAN.md`
- `?? docs/platform/GITHUB-REMOTE-SYNC-AUDIT.md`
- `?? docs/platform/PHASE-7.1-ANDROID-COMPATIBILITY.md`
- `?? docs/platform/PHASE-7.2A-ANDROID-ENVIRONMENT.md`
- `?? docs/platform/PRE-GITHUB-UPDATE-AUDIT.md`
- `?? docs/reviews/FINAL-STABILITY-REVIEW.md`
- `?? docs/reviews/WAVE-6-SECURITY-REMEDIATION.md`
- `?? docs/reviews/WAVE-6.1-SECURITY-VERIFICATION.md`
- `?? docs/reviews/WAVE-6.2-SECURITY-GAP-CLOSURE.md`
- `?? docs/ui-audit/PHASE-1-COVERAGE.md`
- `?? docs/ui-audit/PHASE-1-UI-AUDIT.md`
- `?? docs/ui-audit/PHASE-2-FULL-UI-AUDIT.md`

---

## 4. Security & Deletion Review Results

- **Secrets & Credentials:** Zero `.env` files exist; only `.env.cloud.example` and `apps/admin-portal/.env.example` placeholder templates exist, and secret pattern scan found zero private keys or live API tokens.
- **Databases & Backups:** Zero `.db`, `.sqlite*`, or `.mosbackup` files exist inside the repository working tree; `%APPDATA%\com.merchantos.desktop\merchant_os.db` and `dev_merchant_os.db` remain outside the repo and unmodified.
- **Generated Binaries & Machine Files:** `apps/admin-portal/dist-test/`, `target/`, `dist/`, `node_modules/`, `WebView2Loader.dll`, `manifest.o`, and `.gradle/` caches are all ignored by `.gitignore`. Zero `.vscode/`, `.idea/`, `.apk`, `.aab`, or release `.exe` files are eligible for staging.
- **Incomplete Android Scaffold (`apps/desktop/src-tauri/gen/android/`):** Explicitly excluded from staging/committing until Phase 7.2B completes it.
- **Deleted Files (`core/README.md`, `domains/README.md`):** Intentional architectural cleanup. Neither `core/` nor `domains/` directories remain on disk (all domain/transaction engines live in `apps/desktop/src-tauri/src/`), and zero source code or tests reference `core/README.md` or `domains/README.md` (`FINAL-STABILITY-REVIEW.md` only notes their deletion in `STAB-GIT-01`).

---

## 5. Test Status & Verification Summary

### Verified Passing in This Preparation Run
- `npm run typecheck` (all 5 workspaces: `@merchant-os/shared`, `@merchant-os/database`, `@merchant-os/desktop`, `@merchant-os/admin-portal`, `@merchant-os/tests`): **PASSED (`exit 0`)**.
- `npm test --workspace=@merchant-os/tests`: **`24/24` PASSED**.
- `npm test --workspace=@merchant-os/admin-portal`: **`10/10` PASSED**.
- `node --test apps/desktop/tests/*.test.ts`: **`45/46` PASSED** (`1` known pre-existing stale CSS regex failure).

### Verified in Latest Wave 6.2 Backend Run (No Rust Edits Since)
- `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --no-fail-fast`: **`1,023` passed, `9` failed, `0` ignored**.

### Known Pre-Existing Failures (Documented in `FINAL-STABILITY-REVIEW.md`)
1. `apps/desktop/tests/stock-display.test.ts:479` (`ERR_ASSERTION`): regex expects ungrouped `.modal-dialog { ... background: #FFFFFF }` superseded by Phase 2.1 grouped modal selectors (`.modal-dialog, .modal-card, .modal-container, .modal-content`).
2. `5` Rust targets (`9` total failing tests): `--lib` (`db::tests::test_sqlite_migration_idempotency`, `test_sqlite_v1_migration_execution_all_tables`), `backup_restore_test` (`test_02_manual_backup_creation_and_integrity`), `business_schema_test` (`test_all_26_tables_exist`), `migration_compatibility_test` (`4` legacy V1 26-table assertions), and `reseller_protection_test` (`test_10_minor_backward_clock_adjustment_cannot_extend_expiration` hardcoded date fixture).

### Untested / Conditionally Verified Surfaces & Additional Pre-Commit Checks Recommended
- **`npm run build`** across workspaces was not re-run in this session (last run in Wave 6); run `npm run build` as a final non-mutating check before pushing.
- **`apps/desktop/src-tauri/gen/android/`** is untested/incomplete (intentionally excluded from commit plan).
- Live desktop Tauri window E2E (`dev_merchant_os.db`), physical printing, and live cloud Docker/PostgreSQL stack remain unverified end-to-end (`FINAL-STABILITY-REVIEW.md` Section 13), and Windows `symlink_file` runtime testing requires elevation or Developer Mode (`WAVE-6.2-SECURITY-GAP-CLOSURE.md`).

---

## 6. Recommended Commit Order & Remaining Concerns

1. **Commit in exact order:** **Group 1** (`.gitignore` + `Cargo.lock`) -> **Group 2** (schemas, migrations, shared contracts, `package.json`) -> **Group 3** (Rust backend & Wave 6/6.2 security) -> **Group 4** (Rust integration & security tests) -> **Group 5** (Desktop React UI modularization, Waves 1–5, frontend tests) -> **Group 6** (Admin Portal + cloud Docker configs) -> **Group 7** (scripts, docs, legacy README cleanup).
2. **Remaining Concerns Before Push:**
   - Ensure `apps/desktop/src-tauri/gen/android/` stays **excluded** during `git add` (stage explicit file paths rather than `git add -A` / `git add .`).
   - Run `npm run build` cleanly and confirm `git status` shows only `apps/desktop/src-tauri/gen/android/` remaining untracked before running `git push origin main`.
   - Keep `LF`/`CRLF` Git warnings in mind (`core.autocrlf` on Windows) — verify `git diff` after committing does not leave phantom newline modifications.
   - Note that the earlier final Phase 7.2A report (`PHASE-7.2A-FINAL-ENVIRONMENT-VERIFICATION.md`) was written outside the repository directory under `C:\Users\adity\Merchant%20OS\docs\platform\PHASE-7.2A-FINAL-ENVIRONMENT-VERIFICATION.md` (URL-encoded `%20` folder name) and is not currently inside `C:\Users\adity\Merchant OS\docs\platform\`; request explicit approval if you want it relocated into Group 7 before committing.

Stopped here with **zero files staged**. Awaiting explicit approval to begin staging and committing Group 1–7.

---

## 7. Pre-Commit Build & Safety Verification (2026-12-10)

### 1. Workspace Production Build (`npm run build`)
Executed `npm run build` (`npm run build --workspaces --if-present`), exiting cleanly with **`0`** across all 5 workspaces (`Duration: 46s`):

| Workspace | Build Command | Outcome | Output / Size | Warnings / Errors |
| :--- | :--- | :--- | :--- | :--- |
| `@merchant-os/shared` | `tsc` | **PASS** | TypeScript declarations/JS emitted cleanly | `0` errors, `0` warnings |
| `@merchant-os/database` | `tsc` | **PASS** | TypeScript build emitted cleanly | `0` errors, `0` warnings |
| `@merchant-os/desktop` | `tsc && vite build` | **PASS** | `99` modules (`dist/index.html` `0.72 kB`, CSS `97.02 kB`, JS `722.78 kB` / gzip `164.18 kB`, built in `4.05s`) | **Vite chunk-size warning:** `(!) Some chunks are larger than 500 kB after minification` (`index-CtEfw8JE.js` `722.78 kB`); `0` TS/compilation errors |
| `@merchant-os/admin-portal` | `tsc && vite build` | **PASS** | `37` modules (`dist/index.html` `0.56 kB`, CSS `7.22 kB`, JS `234.59 kB` / gzip `72.95 kB`, sourcemap `1,087.16 kB`, built in `2.12s`) | `0` errors, `0` warnings |
| `@merchant-os/tests` | `tsc` | **PASS** | Test contracts compiled cleanly | `0` errors, `0` warnings |

- **Source Files Modified by Build:** **None** (build outputs land exclusively inside `.gitignore`-excluded `dist/` directories).

### 2. Wave 6.2 Rust Verification Review
Reviewed `docs/reviews/WAVE-6.2-SECURITY-GAP-CLOSURE.md` (Section 4):
- Confirmed `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --no-fail-fast` reported **`1,023` passed, `9` failed, `0` ignored** (`0` new failures).
- Confirmed all `9` known failures remain accurately documented across the `5` pre-existing legacy targets: `--lib` (`db::tests::test_sqlite_migration_idempotency`, `test_sqlite_v1_migration_execution_all_tables`), `backup_restore_test` (`test_02_manual_backup_creation_and_integrity`), `business_schema_test` (`test_all_26_tables_exist`), `migration_compatibility_test` (`4` legacy V1 26-table assertions), and `reseller_protection_test` (`test_10_minor_backward_clock_adjustment_cannot_extend_expiration`).

### 3. Post-Build Git & Database Safety Check
- `git status --short`: **`111`** collapsed entries (`347` expanded `-uall` entries) — **identical** to pre-build state; zero existing source changes lost.
- `git diff --cached --name-only`: **`0`** staged files.
- `apps/desktop/src-tauri/gen/android/`: **`40`** untracked files preserved untouched.
- **Databases:** `C:\Users\adity\AppData\Roaming\com.merchantos.desktop\merchant_os.db` (`794,624` bytes, `12/01/2026 20:12:48`) and `dev_merchant_os.db` (`4,096` bytes, `09/20/2026 13:36:18`) remain untouched.

Stopped here with **zero files staged or committed** awaiting explicit user approval.
