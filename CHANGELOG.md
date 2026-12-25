# Changelog

All notable changes to Merchant OS are documented in this file based on verified repository history and completed phases.

---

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
