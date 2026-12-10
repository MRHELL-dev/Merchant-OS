# Merchant OS — Pre-GitHub Update Audit Report

**Date:** 2026-12-10  
**Scope:** Strictly read-only pre-commit / pre-push Git, `.gitignore`, security, artifact, and remote synchronization audit.  
**Safety Confirmation:** Zero files staged, committed, pushed, fetched, pulled, reset, stashed, or altered (`docs/platform/PRE-GITHUB-UPDATE-AUDIT.md` is the only newly created file; production and development SQLite databases untouched).

---

## 1. Current Git State

| Check | Verified Value |
| :--- | :--- |
| **Current Branch** | `main` (`## main...origin/main`) |
| **Current `HEAD`** | `ecfdd8a76e4f0a280b187dd795b6f24ae0048ce1` (`style: refine UI to professional business aesthetic`) |
| **Tags** | `v0.1.0` |
| **Configured Remote** | `origin` -> `git@github.com:MRHELL-dev/Merchant-OS.git` (fetch & push) |
| **Local vs Remote Tracking (`HEAD...origin/main`)** | `0` ahead / `0` behind relative to last known `origin/main` ref (`git fetch` intentionally **not** run during audit) |
| **Staged Changes (`git diff --cached`)** | **None** (`0` staged files) |
| **Unstaged Tracked Diffs (`git diff --stat`)** | `26` tracked entries (`24` modified + `2` deleted): `12,848 insertions(+)`, `6,420 deletions(-)` |
| **Merge Conflicts** | **None** (zero unmerged entries; zero `<<<<<<<` / `=======` / `>>>>>>>` conflict markers) |
| **Line-Ending Warnings** | Git reports `LF will be replaced by CRLF` warnings across the `24` modified tracked files on Windows |

---

## 2. Explanation of the 109 `git status --short` Entries

Running `git status --short` collapses untracked subdirectories, yielding **109** entries (`26` tracked changes + `83` untracked collapsed entries). Expanding all untracked files (`git status --short -uall`) yields **353** total file-level entries (**26** tracked `M`/`D` + **327** individual untracked files):

### A. Tracked Modified (`24`) & Deleted (`2`) Files
- **Rust Backend & Tauri (`10 M`):** `apps/desktop/src-tauri/{Cargo.toml, build.rs}`, `src/{lib.rs, commands.rs, backup/mod.rs, engine/transaction.rs}`, `src/auth/{error.rs, service.rs}`, `src/db/{migration.rs, mod.rs}`.
- **Rust Integration Tests (`7 M`):** `apps/desktop/src-tauri/tests/{customer_orders_ipc_test.rs, daily_report_test.rs, hardening_stress_test.rs, purchase_ipc_test.rs, release_review_e2e_test.rs, sales_ipc_test.rs, stock_corrections_ipc_test.rs}`.
- **Desktop Frontend (`3 M`):** `apps/desktop/src/{App.tsx, index.css, main.tsx}`.
- **Workspace / Shared / Drizzle Schema (`4 M`):** `package.json`, `shared/src/index.ts`, `database/src/schema/{index.ts, orders.ts}`.
- **Deleted Placeholder Docs (`2 D`):** `core/README.md` (`-9` lines) and `domains/README.md` (`-8` lines) — legacy empty-module placeholder READMEs removed during architectural consolidation into `apps/desktop/src-tauri/`.

### B. Untracked Entries (`83` collapsed entries / `327` files prior to adding this report)
1. **Rust Backend Modules (`14` entries):** `src/db/time.rs` plus `13` module folders (`auth_session/`, `bin/`, `cloud/`, `control_center/`, `device_auth/`, `identity/`, `keystore/`, `license/`, `notification/`, `subscription/`, `sync/`, `whatsapp/`).
2. **Rust Security & Feature Tests (`28` files):** `tests/*_test.rs` covering Auth Session, Cloud API/Bootstrap/Deployment/Pairing/Security, Control Center, Cross-Platform Mobile, Device Auth/Keystore, Offline Startup, History Timestamps, Identity, License, Notifications, POS Search/Customer Sync, Reseller Protection, Subscription, Sync Foundation/Worker, `wave6_security_test.rs`, and WhatsApp Ordering.
3. **Desktop Frontend Refactoring & Vitest/TS Suites (`5` dirs = `54` files):** `apps/desktop/src/{components, services, utils, workspaces}/` (`44` files) + `apps/desktop/tests/` (`10` `.test.ts` files).
4. **Shared Contracts & Database Schema/Migrations (`29` entries):** `shared/src/contracts/` (`23` files), `database/src/schema/` (`9` new schema modules), `database/migrations/0002`–`0020` (`19` SQL migration files).
5. **Cloud Deployment & Admin Portal (`5` entries):** `apps/admin-portal/` (`src/`, config, **plus `11` compiled files in `apps/admin-portal/dist-test/`**), `.dockerignore`, `.env.cloud.example`, `Dockerfile.cloud`, `docker-compose.cloud.yml`.
6. **Android Tauri Scaffold (`1` entry = `40` files):** `apps/desktop/src-tauri/gen/android/` (Gradle wrapper, `AndroidManifest.xml`, `build.gradle.kts`, icons/resources, `MainActivity.kt`, `buildSrc/` Kotlin files).
7. **Scripts & Documentation (`2` dirs):** `scripts/{dev-desktop.ps1, dev-desktop.cmd}` and `docs/` (`architecture/`, `deployment/`, `ui-audit/`, `reviews/`, `platform/`).

---

## 3. Important Changes Worth Preserving vs. Unfinished Work

### Must Preserve
- **Merchant OS 2.0 Backend & Offline-First Core:** All new Rust backend engines (`identity`, `auth_session`, `device_auth`, `subscription`, `license`, `keystore`, `sync`, `whatsapp`, `notification`, `control_center`), migrations `0002`–`0020`, `src/db/time.rs`, and atomic transaction guarantees.
- **UI Audit Remediation (Waves 1–5) & Stock/POS Fixes:** `apps/desktop/src/{components,services,utils,workspaces}/`, `App.tsx`, `index.css`, and regression tests in `apps/desktop/tests/`.
- **Wave 6 / 6.2 Security Hardening:** Backup RBAC, path-traversal/junction rejection, single-read restore TOCTOU fix, strict session validation without token auto-elevation or token reflection in errors (`wave6_security_test.rs`).
- **Platform Admin Portal & Cloud Infrastructure:** `apps/admin-portal/src/`, Docker/deployment configs, and dev scripts (`scripts/dev-desktop.*`).
- **Audit & Platform Docs:** `docs/{architecture,deployment,ui-audit,reviews,platform}/`.

### Unfinished / Unexpected Work Identified
1. **`apps/admin-portal/dist-test/` (`11` untracked compiled `.js` files):** Generated test build output that should **not** be committed (`dist/` is ignored, `dist-test/` was missed by `.gitignore`).
2. **`apps/desktop/src-tauri/gen/android/` (`40` untracked files):** Incomplete Tauri Android scaffold (references missing `app/tauri.build.gradle.kts`; Phase 7.2B code changes such as `"cdylib"` in `Cargo.toml` and `temp_dir()` backup fixes are not applied yet). Either keep unstaged until Phase 7.2B completes it cleanly, or commit only intentionally if tracking Android scaffold WIP.
3. **`core/README.md` & `domains/README.md` (`D`):** Verify intentional removal (confirm no remaining doc/test requires them; `architecture_test.rs` did not fail in Wave 6.2 full Rust run).
4. **Pre-existing Failing Tests Documented in `FINAL-STABILITY-REVIEW.md`:** `9` Rust tests across `5` targets (legacy V1 26-table assertions & clock-date test in `reseller_protection_test`) and stale regex check `stock-display.test.ts:479` remain pending cleanup (not introduced by Wave 6/7 work).

---

## 4. Security, Secret, Binary & Data Protection Audit

| Category | Inspection Result | Risk |
| :--- | :--- | :--- |
| **`.env` & Credentials** | Only template files exist: `.env.cloud.example` (`3,501` B) and `apps/admin-portal/.env.example` (`641` B). Verified both contain placeholder examples only (no live secrets). | **CLEAN** |
| **Private Keys / API Secrets** | Non-test/non-doc scan for `BEGIN .* PRIVATE KEY`, `AKIA*`, `ghp_*`, `xox*`, `sk_live_`/`sk_test_` returned **0** matches. | **CLEAN** |
| **SQLite Databases & Backups** | `0` `.db`, `.sqlite*`, or `.mosbackup` files exist inside the repo working tree. Merchant & dev DBs remain isolated in `%APPDATA%\com.merchantos.desktop\`. | **CLEAN** |
| **Compiled Binaries / APKs / Keystores** | `0` `.apk`, `.aab`, `.jks`, `.keystore`, `.p12`, `.pfx`, or release `.exe` files exist in the repo. `WebView2Loader.dll` (`160,320` B), `manifest.o` (`644` B), `target/`, `dist/`, `node_modules/`, and `gen/android/**/.gradle/` are properly ignored (`!!`). *(Note: `gen/android/gradle/wrapper/gradle-wrapper.jar` (`59,203` B) is standard wrapper JAR; `apps/admin-portal/dist-test/` compiled JS files are NOT ignored yet.)* | **LOW RISK (`dist-test/` leak)** |
| **IDE / Machine Files** | `.vscode/` and `.idea/` directories are absent. `apps/desktop/src-tauri/gen/android/.gitignore` ignores `local.properties`, `key.properties`, `keystore.properties`, `.gradle`, `.idea`, `.cxx`. | **CLEAN** |

---

## 5. `.gitignore` Review

Root `.gitignore` (`44` lines) currently ignores `node_modules/`, `dist/`, `build/`, `out/`, `target/`, `Cargo.lock`, `*.o`, `WebView2Loader.dll`, `.tauri/`, `*.db*`, `*.sqlite*`, `.env`, `.env.local`, `.env.*.local`, `.vscode/*`, `.idea/`.

**Missing Protections to Add Before Staging/Committing:**
1. **`dist-test/`** — Needed immediately so `apps/admin-portal/dist-test/` compiled `.js` output is excluded.
2. **Broader `.env` rules** (e.g., `.env.*` with `!.env*.example`) — `.env.cloud` (explicitly referenced in `.env.cloud.example:6`!) does **not** end in `.local`, so `.env.cloud` would NOT be ignored today!
3. **Backup & Mobile Signing/Artifact Patterns:** `*.mosbackup`, `*.apk`, `*.aab`, `*.jks`, `*.keystore`, `*.p12`, `*.pfx`, `*.pem`, `*.key` — prevents accidental future commits of merchant backup exports, Android APKs, or release signing keys.
4. **Advisory Note on `Cargo.lock`:** Root `.gitignore:13` ignores `Cargo.lock` (`137,958` bytes present on disk). For binary/application Rust projects (`desktop`, `merchant-os-cloud`, Android `cdylib`), teams commonly track `Cargo.lock` for deterministic builds; confirm whether to keep ignoring or start tracking it explicitly.

---

## 6. Recommended Commit Grouping

After updating `.gitignore` first (and deciding whether to hold `gen/android/` until Phase 7.2B), organize changes into focused commits rather than a single monolithic commit:

1. **`chore: update .gitignore for dist-test, .env variants, backups, and mobile artifacts`**
   - `.gitignore` (plus untrack/clean `apps/admin-portal/dist-test/`).
2. **`feat(schema,shared): add Merchant OS 2.0 contracts, Drizzle schemas, and migrations 0002–0020`**
   - `package.json`, `shared/src/`, `database/src/schema/`, `database/migrations/`.
3. **`feat(backend): add identity, auth session, device auth, keystore, license, subscription, cloud sync, whatsapp, and notifications`**
   - `apps/desktop/src-tauri/{Cargo.toml,build.rs,src/}` (incl. `db/time.rs`, Wave 6/6.2 security fixes).
4. **`feat(desktop): modularize POS/workspace UI, responsive modal system, and formatting utilities`**
   - `apps/desktop/src/{App.tsx,index.css,main.tsx,components/,services/,utils/,workspaces/}`.
5. **`feat(admin-portal,cloud): add Platform Admin Portal and cloud container deployment configuration`**
   - `apps/admin-portal/` (excluding `dist-test/`), `Dockerfile.cloud`, `docker-compose.cloud.yml`, `.dockerignore`, `.env.cloud.example`.
6. **`test,docs,scripts: add backend/frontend test suites, dev scripts, and audit/platform docs`**
   - `apps/desktop/src-tauri/tests/*`, `apps/desktop/tests/*`, `scripts/*`, `docs/*`, `core/README.md`, `domains/README.md`.
7. **Hold or Isolate (`apps/desktop/src-tauri/gen/android/`):** Keep out of `main` until Phase 7.2B completes `tauri.build.gradle.kts`, `"cdylib"`, and APK build verification, or commit separately with a clear `[wip]` scope.

---

## 7. Local / Remote Synchronization Status & Next Steps

- **Current Sync:** `main` -> `origin/main` (`git@github.com:MRHELL-dev/Merchant-OS.git`) shows `0` ahead / `0` behind locally; remote state was **not** fetched per audit-only constraints.
- **Exact Recommended Next Steps (Upon User Approval):**
  1. Update `.gitignore` to ignore `dist-test/`, `.env.*` (except `!.env*.example`), `*.mosbackup`, and Android signing/package extensions (`*.apk`, `*.aab`, `*.jks`, `*.keystore`, `*.p12`, `*.pfx`, `*.pem`, `*.key`), plus decide on `Cargo.lock` & `gen/android/`.
  2. Delete or exclude stale generated files in `apps/admin-portal/dist-test/` if already generated locally.
  3. Run `git fetch origin` and check `git log HEAD..origin/main` to ensure GitHub `main` has no unpulled commits.
  4. Verify key checks (`npm run typecheck`, `npm run build`, Rust targeted tests) cleanly.
  5. Stage and commit in the logical groups above, verify `git status` is clean of untracked sensitive/build files, and only then `git push origin main`.

Stopped here awaiting explicit user approval before modifying `.gitignore`, staging, committing, or pushing.
