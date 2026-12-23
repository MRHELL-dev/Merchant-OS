# Merchant OS — Database Architecture & Safety

Merchant OS uses **SQLite** as its local, offline-first source of truth.

---

## 1. Ownership & Access Boundaries

- **Sole Runtime Owner:** `apps/desktop/src-tauri/src/db/` (`DatabaseManager`) using `rusqlite` (`bundled`, `backup` features).
- **No Frontend SQLite Access:** React components and TypeScript services never execute SQL or open database files directly. All reads and writes go through typed Tauri IPC commands.
- **No Separate Runtime DB:** Drizzle ORM in `database/` is used strictly for schema definitions and SQL migration generation, not as a parallel runtime connection layer.

---

## 2. Schema & Migration Management

- Canonical schema definitions live in `database/src/schema/` (`counterparties.ts`, products/inventory, sales, purchases, returns, stock_corrections, payments, audit_logs, etc.).
- Embedded SQL migrations are applied automatically on startup by the Rust backend (`DatabaseManager`).
- **Rule:** Never introduce database migrations unless explicitly required for an approved feature, and never modify historical migrations that have already shipped.

---

## 3. Core Tables Overview

| Domain | Tables |
|---|---|
| **Catalog & Stock** | `categories`, `products`, `inventory`, `stock_movements`, `stock_corrections` |
| **Sales & Checkout** | `sales`, `sale_items` |
| **Purchases & Suppliers** | `suppliers`, `purchases`, `purchase_items`, `supplier_ledger` |
| **Customer Credits (Khata)** | `customers`, `customer_ledger`, `payments` |
| **Returns** | `returns` (`reference_id` links to original sale/purchase when applicable), `return_items` |
| **Auth & Audit** | `users`, `user_permissions`, `audit_logs`, `businesses`, `subscriptions`, `sync_outbox` |

Quantities are stored as integer **milli-units** (`i64`, `1 unit = 1000 milli`) to support both whole-number `PACKAGED` items and fractional `LOOSE` weights without floating-point inaccuracy. Monetary amounts are stored as integer **cents/paise** (`i64`).

---

## 4. Transaction Safety Guarantees

- **Atomic Execution (`TransactionEngine`):** Multi-table updates (e.g., sale + items + inventory decrement + stock movement + customer ledger + audit log) execute inside a single SQLite transaction. Any failure rolls back all changes.
- **Zero-Oversell Conditional Updates:** Stock decrements use conditional `UPDATE inventory SET current_quantity = current_quantity - ?1 ... WHERE product_id = ? AND current_quantity >= ?1` to prevent negative inventory under concurrent requests.
- **Serialized Confirmation (`TransactionBehavior::Immediate`):** Linked return confirmations acquire immediate write locks so concurrent requests cannot exceed remaining returnable quantities.
- **Two-Stage Anti-Replay:** `prepare_*` is strictly read-only; `confirm_*` consumes a single-use, session-bound `preparationToken` and revalidates live SQLite state before committing.

---

## 5. Development vs. Production Database Separation

- **Desktop Windows:** Development mode uses `dev_merchant_os.db`, kept isolated from production `merchant_os.db`.
- **Android:** SQLite lives inside the application's private app-managed sandbox directory on the device/emulator.
- **Automated Tests:** Rust integration tests (`apps/desktop/src-tauri/tests/*.rs`) use `DatabaseManager::open_in_memory()` or disposable temporary files.
- **Mandatory Rule:** Never directly modify, delete, migrate, or run tests against production or local merchant SQLite database files.

---

## 6. Backup & Restore

- The Rust `backup` module (`apps/desktop/src-tauri/src/backup/mod.rs`) implements path-traversal-safe backup resolution, symlink rejection, validation, and atomic restoration using Tauri's app-managed directories (Android-compatible temporary storage, avoiding desktop `std::env::temp_dir()` assumptions).
- Local database files (`*.db`, `*.db-wal`, `*.db-shm`, `*.sqlite*`) and backup archives (`*.mosbackup`) are excluded from Git via `.gitignore`.
