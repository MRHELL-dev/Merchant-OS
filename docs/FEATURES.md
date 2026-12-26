# Merchant OS — Feature Inventory

Status legend:
- **Implemented & Tested:** Implemented in frontend + Rust backend + SQLite, with passing Rust IPC tests and offline Android emulator verification.
- **Implemented (Backend Tested / UI Audit Pending):** Existing code and/or Rust tests exist, but dedicated Phase 7.8+ Android UI verification has not been completed yet.
- **Partially Implemented / Infrastructure:** Foundation or backend/cloud scaffolding exists; end-to-end mobile/production workflow is incomplete.
- **Planned:** Future phase on the roadmap.

---

## 1. Core Merchant Workflows (Completed Phases 7.5A–7.8)

| Feature | Status | Details & Verification Evidence |
|---|---|---|
| **Product Management** | **Implemented & Tested** | Create/edit `PACKAGED` and `LOOSE` products, barcodes, cost/selling prices, minimum stock levels, and strict stock immutability on ordinary edits. Tested via `product_catalog_test` (25 tests), `products_inventory_test` (11 tests), and offline Android emulator (Phase 7.5A). |
| **Inventory & Stock Adjustments** | **Implemented & Tested** | Current stock display, `Physical Count (Stocktake)` & `Manual Adjustment (+ / -)` modes, reason codes (`MISCOUNT`, `DAMAGED`, `EXPIRED`, `LOST`), mandatory audit notes, negative-stock prevention, low-stock & out-of-stock alerts, and audit log. Tested via `stock_corrections_ipc_test` (19 tests), `dashboard_test` (13 tests), and offline Android emulator (Phase 7.5B). |
| **Sales & Checkout (POS)** | **Implemented & Tested** | Barcode/name search, cart management (`PACKAGED` integers + `LOOSE` fractional quantities), integer-cent billing, binary `PAID` (`CASH`/`UPI`/`CARD`/`BANK_TRANSFER`/`OTHER`) vs `CREDIT` settlement, zero-oversell atomic stock decrement, duplicate-checkout guard, and receipt modal. Tested via `sales_ipc_test` (13 tests), `pos_search_test` (6 tests), and offline Android emulator (Phase 7.5C). |
| **Purchase Management** | **Implemented & Tested** | Multi-item inbound purchases (`PAID`, `PARTIAL`, `CREDIT`), inline supplier registration, automatic inventory restock, overpayment rejection, and purchase vouchers. Tested via `purchase_ipc_test` (13 tests) and offline Android emulator (Phase 7.5D). |
| **Suppliers & Supplier Payments** | **Implemented & Tested** | Supplier directory, outstanding payables tracking, partial/full supplier debt settlements, overpayment prevention, and chronological `supplier_ledger` history. Tested via `supplier_payments_test` (16 tests) and offline Android emulator (Phase 7.5D). |
| **Customer Credits (Khata)** | **Implemented & Tested** | Credit sales to registered customers, customer-wise and store-wide outstanding dues, partial & full debt settlements, overpayment rejection, duplicate-submission guard, and append-only `customer_ledger` audit trail. Tested via `customer_credits_ipc_test` (24 tests), `pos_customer_sync_test` (10 tests), and offline Android emulator (Phase 7.5E). |
| **Returns & Stock Reversals** | **Implemented & Tested** | Standalone and **original-sale / original-purchase linked** Customer Returns & Supplier Returns; historical price/cost preservation; cumulative returnable quantity validation (`TransactionBehavior::Immediate`); atomic restock/deduction; and counterparty balance adjustments. Tested via `returns_ipc_test` (29 tests) and offline Android emulator (Phase 7.6 & Follow-up). |
| **[Expenses Management](reviews/PHASE-7.7-EXPENSES-VERIFICATION.md)** | **Implemented & Tested** | Decimal entry, category filters, cancellable review, audited vouchers and logout invalidation. Covered by 17 expense tests and Android emulator and Windows smoke tests. |
| **[Reports & Analytics](reviews/PHASE-7.8.4-INTERACTIVE-ACCEPTANCE-QA.md)** | **Implemented & Verified** | Date-range reporting with event-date payment recognition (F20), return header/item reconciliation (F21), per-line cumulative COGS allocation (F22), exact recognized-cost-pool allocation (F23), unit-safe quantities, Top by Profit ranking, and authorized expense drill-down (`REPORTS` + `EXPENSES`). Verified via `reports_analytics_test` (22 tests), `daily_report_test` (14 tests), full 1,062-test Rust suite, live offline Android emulator QA (F16), and live isolated Windows native Tauri QA (F17). Physical Android device test pending. |
| **Unified Transaction History** | **Implemented & Tested** | Chronological history across sales, purchases, and returns with sale/purchase/return detail views. Tested via `unified_history_test` (16 tests) and offline Android emulator. |
| **Dashboard & Stock Alerts** | **Implemented & Tested** | Today's sales, stock alerts (`Out of Stock` vs `Low Stock`), pending orders, Khata/supplier dues summary, and Morning Stock Alert ranking. Tested via `dashboard_test` (13 tests) and offline Android emulator. |

---

## 2. Pending & Future Workflows

| Feature | Status | Notes |
|---|---|---|
| **[Backup & Restore](reviews/PHASE-7.9.2-RECOVERY-DURABILITY-VERIFICATION.md)** | **Implemented & Verified** | WAL-consistent `.mosbackup` snapshots with ISO-8601 timestamps, distinct **complete archive** & **embedded SQLite snapshot** SHA-256 checksums, 20-table & future-schema validation, older-schema auto-upgrade on restore, mandatory `AuthSession` & prepared-cache invalidation (including partial-success outcomes), Admin-only **native Android SAF (`ACTION_CREATE_DOCUMENT`/`ACTION_OPEN_DOCUMENT`)** & Windows File System Access API portability with read-back SHA-256 verification, **fresh-device onboarding recovery**, durable **`.restore_recovery` journal** with explicit write/cleanup error handling, strict metadata validation (`B-16`), safe read-only no-create startup verification (`B-15`), handle-level write locking on unfinalized recovery (`B-14`), duplicate-safe on-demand auto-backup (7-snapshot retention), and Android `B-10` startup IPC retry fix. Verified via `1,094/1,094` Rust tests (`18/18` `backup_restore_test`, `24/24` `restore_recovery_test`, `6/6` `wave6_security_test`), `36/36` frontend tests, live offline Android emulator SAF dialog & fresh-recovery QA, and bidirectional Android ↔ Windows native Tauri recovery. Physical Android device test pending. |
| **Camera Barcode Scanning** | **Planned** | Hardware camera barcode scanning for Android is out of scope of Phases 7.5–7.6 and planned separately. |
| **Receipt Printing** | **Planned** | Native Android thermal/Bluetooth/system printing is planned separately. |
| **Cloud Sync & Admin Portal** | **Partially Implemented / Infrastructure** | `merchant-os-cloud` binary, sync outbox tests, and `@merchant-os/admin-portal` exist; Merchant OS core operates 100% offline. |
| **iOS Support** | **Planned** | Planned after Android APK and Windows desktop milestones are completed. |
