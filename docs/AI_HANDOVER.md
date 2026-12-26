# Merchant OS — AI Assistant Handover Guide

This document provides complete onboarding context for future AI assistants and contributors working on **Merchant OS**.

---

## 1. What Merchant OS Is

Merchant OS is an **offline-first retail operating system** built with **Tauri 2, React 19, TypeScript, Rust, and SQLite**. It enables merchants to manage products, inventory, POS billing, purchases, supplier payables, customer credits (Khata), and returns reliably without internet connectivity.

- **Repository:** `MRHELL-dev/Merchant-OS` (`main` branch)
- **Platform Priority:**
  1. **Android APK** (primary)
  2. **Windows Desktop** (must remain regression-free)
  3. **iOS** (future)

---

## 2. Repository Structure & Architecture

- `apps/desktop/src/` — React 19 + TypeScript UI (`App.tsx`, `index.css`, `services/*.ts`, `utils/*.ts`).
- `apps/desktop/src-tauri/` — Rust backend & sole runtime owner of SQLite (`commands.rs`, `engine/`, `db/`, `auth/`, `backup/`, `gen/android/`).
- `shared/src/` — Canonical TypeScript contracts (`@merchant-os/shared`). Always rebuild `@merchant-os/shared` after editing contracts before running desktop `typecheck`.
- `database/src/schema/` — Drizzle ORM schema definitions & SQL migrations (`@merchant-os/database`).
- `apps/admin-portal/` — Separate platform administration portal.
- `apps/desktop/src-tauri/tests/` — Rust integration test suites (`returns_ipc_test.rs`, `sales_ipc_test.rs`, `purchase_ipc_test.rs`, `stock_corrections_ipc_test.rs`, `customer_credits_ipc_test.rs`, `supplier_payments_test.rs`, `products_inventory_test.rs`, `product_catalog_test.rs`, `unified_history_test.rs`, `database_test.rs`, etc.).

**Critical Architectural Rules:**
1. Rust/Tauri (`apps/desktop/src-tauri/src/db/`) is the sole runtime owner of SQLite.
2. React UI never accesses SQLite directly; all communication goes through typed Tauri IPC.
3. All financial/inventory mutations use a two-stage **Prepare → Confirm** boundary with single-use session-bound `preparationToken` and atomic SQLite transactions (`TransactionEngine`).
4. Monetary values use integer cents/paise (`i64`); quantities use integer milli-units (`i64`, `1 unit = 1000 milli`).

---

## 3. Completed Phases & Current Roadmap

- **Completed:** 7.1–7.2E (Android setup/scaffold), **7.5A** (Product Management), **7.5B** (Inventory Management), **7.5C** (Sales & Checkout), **7.5D** (Purchase Management & Supplier Payments), **7.5E** (Customer Credits), **7.6 + Follow-up** (Returns Management with original sale/purchase linking and cumulative returnable quantity validation), **7.7** ([Expenses Management](reviews/PHASE-7.7-EXPENSES-VERIFICATION.md)), **7.8** ([Reports & Analytics](reviews/PHASE-7.8.4-INTERACTIVE-ACCEPTANCE-QA.md) — emulator & Windows native Tauri verified; physical device pending), **7.9 / 7.9.1 / 7.9.2** ([Backup & Restore + SAF Portability + Durable Recovery Journal](reviews/PHASE-7.9.2-RECOVERY-DURABILITY-VERIFICATION.md) — emulator SAF dialogs, fresh-device recovery, bidirectional Android ↔ Windows portability, explicit journal durability & cleanup safety `B-14..B-16`, and `B-10` startup race fix verified; physical device pending).
- **Pending:** Physical-device Android testing, camera barcode scanning, receipt printing, release signing, and iOS.

---

## 4. Build & Test Environments

### Windows Build & Rust Tests
- Prepend WinLibs MinGW-w64 `mingw64/bin` to `PATH` before running `cargo` on Windows.
- Use `npm.cmd` instead of `npm` in PowerShell if script execution policy blocks `.ps1`.
- Desktop Windows dev window uses isolated `dev_merchant_os.db`.

### Android Build & Emulator Testing
- **JDK:** Temurin JDK 21 (`JAVA_HOME`).
- **SDK:** Platform `android-36`, Build Tools `36.0.0`, `adb`, `cmdline-tools`.
- **NDK:** `30.0.16248370` (`NDK_HOME`), with `CC_aarch64_linux_android`, `CXX_aarch64_linux_android`, `AR_aarch64_linux_android`, and `CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER` set to NDK Clang/ar.
- **Debug APK Output:** `apps/desktop/src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk`.
- See [ANDROID_BUILD.md](ANDROID_BUILD.md) for exact commands.

---

## 5. Known Limitations

- **Emulator vs. Physical Device:** Phases 7.5A–7.6 Follow-up were verified offline on the `Medium_Phone_API_37.0` Android emulator because no physical Android device was connected via ADB. Phase 7.7 used a separate offline `MerchantOS77_QA` emulator with the API 37 image. Physical verification is still pending.
- **Standalone Historical Returns:** Returns created before Phase 7.6 Follow-up have `reference_id = NULL` and remain preserved as standalone returns.
- **Narrow Portrait Tables:** On `360dp` portrait screens, multi-column draft/ledger tables scroll horizontally inside `.items-table-container`.
- **Release Signing:** Only debug APKs are configured; release keystores are not stored in the repo.

---

## 6. Permanent Mandatory Instructions for AI Assistants

1. **Inspect existing code before modifying it.** Never rely on old line numbers or assumptions.
2. **Preserve existing working functionality.** Make minimal, incremental, targeted changes.
3. **Do not introduce unnecessary architectural changes.** Do not create duplicate services, state machines, or migrations.
4. **Do not directly manipulate production or development databases.** Never run tests against `merchant_os.db` or `dev_merchant_os.db`.
5. **Never discard existing user changes.** Do not run `git reset`, `git clean`, `git checkout --`, or `git stash` without explicit permission.
6. **Do not commit or push without explicit authorization.**
7. **Android is the first development priority** (while keeping Windows desktop regression-free).
8. **Test each feature thoroughly before moving to the next.** Run `typecheck`, `npm run build`, Rust tests, Windows `cargo check`, Android ARM64 `cargo check`, and rebuild/test the APK when code changes.
9. **Never claim a test passed unless it actually ran successfully** after your final edit.
10. **Distinguish emulator testing from physical-device testing** honestly in every report.
