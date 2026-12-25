# Merchant OS — Architecture

Merchant OS is an offline-first retail operating system built on **Tauri 2**, **React 19 + TypeScript**, **Rust**, and **SQLite**.

---

## 1. Core Architectural Principle

**Rust/Tauri is the sole runtime owner of the SQLite database.**

- The React frontend (`apps/desktop/src/`) **never** opens, reads, or writes SQLite directly.
- Every read and mutation crosses a typed Tauri IPC boundary defined in `shared/src/contracts/` (`@merchant-os/shared`) and implemented in `apps/desktop/src-tauri/src/commands.rs`.
- There is no secondary TypeScript runtime database layer.

---

## 2. Workspace Layers

### Frontend (`apps/desktop/src/`)
- **UI Components:** `apps/desktop/src/App.tsx` and modular domain views/components (`StockAdjustmentsAuditLog`, modals, formatting utilities in `apps/desktop/src/utils/`).
- **IPC Service Layer:** `apps/desktop/src/services/*.ts` (`sales.service.ts`, `purchases.service.ts`, `returns.service.ts`, `credits.service.ts`, `stock-corrections.service.ts`, `supplier-payments.service.ts`, `catalog.service.ts`, `dashboard.service.ts`, etc.).
- **Strict Formatting:** Quantity/unit display (`formatStockWithUnit`, `formatStockDeltaWithUnit`) and integer-cent currency formatting (`formatCurrencyInr`, `formatLineTotalInr`) avoid floating-point rounding drift in UI calculations.

### Shared Contracts (`shared/src/`)
- Exports canonical TypeScript interfaces for IPC payloads, quotes, receipts, and summaries (`@merchant-os/shared`).
- Must be compiled (`npm run build --workspace=@merchant-os/shared`) before running `@merchant-os/desktop` `typecheck` when contracts change.

### Rust Backend (`apps/desktop/src-tauri/src/`)
- **`commands.rs`:** Tauri IPC command wrappers (`#[tauri::command]`) delegating to pure `*_inner` functions that are directly unit/integration testable without a Tauri GUI window.
- **`engine/`:**
  - `business.rs` (`BusinessEngine`): Domain validation, quote calculation, and rules.
  - `transaction.rs` (`TransactionEngine`): Atomic SQLite transaction execution (`sales`, `purchases`, `returns`, `stock_corrections`, `customer_payments`, `supplier_payments`, `stock_movements`, `audit_logs`).
  - `commands.rs`: Typed `Prepared<T>` / `Confirmed<T>` state-machine wrappers enforcing preparation-to-confirmation lifecycle.
- **`db/`:** `DatabaseManager`, connection lifecycle, and embedded SQLite migration runner (`migrations/`).
- **`auth/`:** Argon2 password hashing, `AuthSession` identity state, and `AuthorizationService` RBAC permission checks.
- **`backup/`:** App-managed backup creation, path-traversal-safe resolution, validation, and atomic restore (`apps/desktop/src-tauri/src/backup/mod.rs`).

### Database Schema Tooling (`database/`)
- Drizzle ORM (`drizzle-orm` + `drizzle-kit`) defines the relational schema in `database/src/schema/` and generates SQL migrations.
- At runtime, the Rust backend owns and applies those SQL migrations directly to SQLite.

### Tauri 2 Shell & Platform Targets (`apps/desktop/src-tauri/`)
- **`tauri.conf.json`:** Shared Tauri 2 configuration (`com.merchantos.desktop`).
- **`tauri.windows.conf.json`:** Windows-specific bundle resources (such as `WebView2Loader.dll`), isolated from Android APK packaging.
- **`gen/android/`:** Tauri-generated Android Gradle project (`MainActivity.kt` with edge-to-edge inset handling, `AndroidManifest.xml`, `build.gradle.kts`).

---

## 3. Data Flow & Two-Stage Confirmation Boundary

All state-changing financial and inventory workflows follow a strict **Prepare → Confirm** pattern:

1. **Prepare (`prepare_*`):**
   - Authorizes the active session (`AuthSession` + `AuthorizationService`).
   - Validates inputs, counterparty status, active products, stock eligibility, and cumulative limits.
   - Computes authoritative totals in integer cents (`i64`) and milli-units (`i64`, `1 unit = 1000 milli`).
   - Stores an in-memory `Prepared*` entry keyed by `(user_id, preparation_token)` (session-bound, invalidated on logout) with **zero SQLite mutations**.
2. **Confirm (`confirm_*`):**
   - Atomically removes the single-use `preparation_token` from cache (anti-replay).
   - Opens an immediate/serialized SQLite transaction (`TransactionBehavior::Immediate` where cumulative or stock races apply).
   - **Revalidates live SQLite state** (live inventory `WHERE current_quantity >= ?`, live counterparty debt, live cumulative return quantities) before writing.
   - Executes all ledger, inventory, movement, and audit inserts atomically via `TransactionEngine`.

---

## 4. Security Boundaries

- **Session & RBAC Isolation:** Every IPC command checks `AuthSession::get_identity()` and `AuthorizationService::authorize()` against explicit `PermissionKey` grants.
- **Anti-Replay & Session Binding:** Preparation tokens cannot be reused or confirmed by a different user session, and the active session clears registered caches whenever its identity is replaced or removed. Prepare and confirm hold the session preparation guard until insertion or completion. Acquire the guard before the database lock and release the database lock before changing identity. Expense cancellation removes the user’s quote without writing to SQLite.
- **No Client-Trusted Totals:** Prices, totals, balances, and sequential voucher numbers are computed or revalidated authoritatively on the Rust backend.
- **Backup Path Containment:** Backup filenames are sanitized and canonicalized to prevent path traversal and symlink escapes.
