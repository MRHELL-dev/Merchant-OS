# Changelog

All notable changes to Merchant OS are documented in this file based on verified repository history and completed phases.

---

## [Unreleased] — Phase 7.8 Reports & Analytics (7.8.1 / 7.8.2 / 7.8.3 Hardening)

- Fixed fractional multi-sale-line COGS rounding discrepancy (F23) by preserving `total_recognized_cost_cents` in `SaleProductCostPool::Uniform` and allocating returned COGS via pure `i128` `allocate_cumulative_cost`.
- Fixed cross-date payment recognition (F20), return header/line-item total reconciliation (F21), and split return line COGS overcounting (F22) in `apps/desktop/src-tauri/src/reports.rs`.
- Completed interactive acceptance QA on offline Android emulator (F16) and isolated Windows native Tauri (F17) with exact cross-platform financial parity, RBAC denial, session invalidation, and restart persistence; see [Phase 7.8.4 report](docs/reviews/PHASE-7.8.4-INTERACTIVE-ACCEPTANCE-QA.md).
- See [Phase 7.8.3 report](docs/reviews/PHASE-7.8.3-ROUNDING-AND-ACCEPTANCE-QA.md).

- Added date-range `ReportsAnalyticsDto` (`get_reports_analytics` Tauri IPC command in `apps/desktop/src-tauri/src/reports.rs`) with presets, custom date ranges, period comparison, and daily trend breakdown.
- Reconciled Gross/Net Sales, Collections by payment method, Khata recoveries, Purchases, Supplier returns & settlements, Phase 7.7 Operating Expenses, Historical COGS (with missing-cost detection), Operating Profit, Recorded Cash Movement, and Product Performance in integer paise / milli-units.
- Fixed leap-day underflow in `days_to_ymd` (`src/db/time.rs`) and enforced strict Gregorian calendar validation (`parse_and_validate_ymd`) across daily and range reports.
- Added `ReportsAnalyticsWorkspace` (`Reports` tab in `App.tsx`) with stale-request cancellation and logout/session-switch cache clearing.
- See [Phase 7.8 verification](docs/reviews/PHASE-7.8-REPORTS-ANALYTICS-VERIFICATION.md).

## [Unreleased] — Phase 7.7 Expenses

- Expense entry now parses decimal rupees and Indian grouping directly into paise. The ledger distinguishes loading from a confirmed zero balance.
- Cancelling a review discards its server-side quote. Signing out or switching users invalidates pending quotes across all eight transaction caches.
- Android expense dialogs support a reduced keyboard viewport and landscape scrolling. Receipts use the stored actor.
- See [Phase 7.7 verification](docs/reviews/PHASE-7.7-EXPENSES-VERIFICATION.md).

## [Unreleased] — Android Compatibility & Core Merchant Workflows (Phases 7.1–7.6)

### Added & Improved
- **Android Platform Support (Phases 7.1–7.2E):**
  - Added `cdylib` crate type in `apps/desktop/src-tauri/Cargo.toml` and completed the Tauri 2 Android Gradle scaffold (`apps/desktop/src-tauri/gen/android/`).
  - Configured edge-to-edge safe-area inset handling in `MainActivity.kt` and `index.html`.
  - Isolated Windows-only `WebView2Loader.dll` into `apps/desktop/src-tauri/tauri.windows.conf.json` so it is excluded from Android APKs.
  - Updated Rust backup temporary storage (`apps/desktop/src-tauri/src/backup/mod.rs`) to use app-managed directories compatible with Android.
  - Fixed Android portrait responsive layout in Product Catalog and Stock Adjustments (`apps/desktop/src/index.css`).
- **Inventory & Dashboard Integration (Phase 7.5B):**
  - Fixed Android portrait card overlap in `.stock-corrections-layout-grid` (`apps/desktop/src/index.css`).
  - Added `loadCorrectionsData()` refresh when navigating via Dashboard `Manage Stock ->` (`apps/desktop/src/App.tsx`).
- **Customer Credits Reliability (Phase 7.5E):**
  - Added duplicate-submission guard (`confirmingPayment` + `activeConfirmTokensRef`) to `handleConfirmPayment` (`apps/desktop/src/App.tsx`).
- **Returns Transaction Linking & Cumulative Validation (Phase 7.6 Follow-up):**
  - Extended `ReturnsFormData` (`commands.rs`, `shared/src/contracts/returns.ts`) with recent `sales` and `purchases` and per-item remaining returnable quantities.
  - Enforced backend validation and historical `sale_items.unit_price_cents` / `purchase_items.unit_cost_cents` pricing for linked returns in `prepare_*_return_inner` and `confirm_*_return_inner` using `TransactionBehavior::Immediate`.
  - Added Original Sale / Original Purchase selectors in Customer Return and Supplier Return modals (`apps/desktop/src/App.tsx`).
  - Added `test_27`, `test_28`, and `test_29` to `apps/desktop/src-tauri/tests/returns_ipc_test.rs`.
- **Repository Documentation:**
  - Updated `README.md` and added `docs/ARCHITECTURE.md`, `docs/DEVELOPMENT_GUIDE.md`, `docs/ANDROID_BUILD.md`, `docs/DATABASE.md`, `docs/FEATURES.md`, `docs/ROADMAP.md`, `docs/AI_HANDOVER.md`, `CONTRIBUTING.md`, and `CHANGELOG.md`.

---

## [0.1.0 Foundation & Workspace Modularization] — Prior Commits on `main`

- `b6f36e4` — `docs: add project documentation and development scripts`
- `3df89a8` — `feat: add cloud infrastructure and admin portal`
- `893084a` — `refactor: modularize desktop frontend`
- `d33f7b0` — `test: add Rust backend coverage`
- `03df53f` — `refactor: organize Rust backend modules`
- `c295803` — `feat: organize database schema and shared contracts`
- `ffe2571` — `chore: prepare repository for Android development`
- `ecfdd8a` — `style: refine UI to professional business aesthetic`
- `c076a24` — `fix: make migrations compatible with existing databases`
- `f75bd71` — `feat: add daily sales report`
