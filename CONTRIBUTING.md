# Contributing to Merchant OS

Thank you for contributing to Merchant OS. Please follow these standards to keep the offline-first architecture, SQLite integrity, and multi-platform builds reliable.

---

## 1. Architecture Rules

- **SQLite Ownership:** All runtime SQLite queries and mutations must live in the Rust backend (`apps/desktop/src-tauri/src/`). Never access SQLite from React or TypeScript.
- **Typed IPC:** Define shared request/response contracts in `shared/src/contracts/` (`@merchant-os/shared`) with matching `#[serde(rename_all = "camelCase")]` Rust structs.
- **Two-Stage Mutations:** Inventory and financial operations must use `prepare_*` (read-only quote + single-use token) followed by `confirm_*` (atomic SQLite transaction with live revalidation).
- **Integer Precision:** Store and calculate monetary values in integer cents/paise (`i64`) and quantities in integer milli-units (`i64`, `1000 = 1 unit`).

---

## 2. Database Safety

- Never modify, delete, or run automated tests against local production (`merchant_os.db`) or development (`dev_merchant_os.db`) database files.
- Automated Rust tests must use `DatabaseManager::open_in_memory()` or isolated temporary directories.
- Do not introduce schema migrations unless explicitly required for an approved feature.

---

## 3. Testing & Verification Expectations

Before submitting changes, run and report actual results for:

1. `npm run build --workspace=@merchant-os/shared` (if `shared/` changed)
2. `npm --workspace=@merchant-os/desktop run typecheck`
3. `npm run build`
4. `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml`
5. Relevant Rust `cargo test` suites (and add regression tests for any new validation or bug fix)
6. `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --lib --target aarch64-linux-android` and Android debug APK build when modifying desktop/backend code

---

## 4. Git & Documentation Workflow

- Keep commits focused and descriptive; never commit `.db`, `.mosbackup`, `.apk`, `.keystore`, or `.env` files containing secrets.
- Update relevant documentation in `docs/` when adding workflows, commands, or architectural changes.
- In pull requests and reports, clearly distinguish emulator testing from physical-device testing.
