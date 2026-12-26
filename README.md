# Merchant OS

**Offline-first retail operating system built with Tauri 2, React, TypeScript, Rust, and SQLite.**

Merchant OS enables retail stores, kirana shops, and small-to-medium merchants to manage products, inventory, billing (POS), purchases, customer credits (Khata), supplier payables, and returns reliably **without requiring an active internet connection**.

- **Platform Priorities:**
  1. **Android APK** (primary mobile/tablet target)
  2. **Windows Desktop** (full desktop application)
  3. **iOS** (planned for a future phase)

---

## Why Merchant OS?

Small and medium retail businesses frequently operate in environments with unreliable internet connectivity. Cloud-only POS systems stall during network outages, risk duplicate or lost transactions, and expose sensitive store ledgers to third-party availability.

Merchant OS solves this by keeping **local SQLite on the merchant's device as the authoritative source of truth**, enforced through an atomic Rust transaction engine and strict type-safe IPC contracts.

---

## Core Capabilities

- **Product Catalog (`PACKAGED` & `LOOSE`):** Barcode support, cost/selling pricing, unit handling (`packet`, `kg`, `litre`, `pcs`), minimum stock alerts, and strict stock immutability on ordinary edits.
- **Inventory & Physical Stock Adjustments:** Physical Count (stocktake) and Manual Delta (`+ / -`) adjustments with mandatory audit notes, reason codes (`MISCOUNT`, `DAMAGED`, `EXPIRED`, `LOST`), negative-stock prevention, and immutable `stock_movements` history.
- **Point of Sale (POS) Checkout:** Barcode/name search, cart quantity & fractional loose-weight calculation, binary settlement (`PAID` via Cash/UPI/Card/Bank Transfer vs `CREDIT` Khata), zero-oversell atomic stock decrement, and duplicate-submission protection.
- **Purchase Management & Supplier Payables:** Multi-item inbound purchases (`PAID`, `PARTIAL`, `CREDIT`), inline supplier registration, automatic inventory restocking, supplier ledger tracking, and partial/full debt settlements.
- **Customer Credits (Khata):** Customer-wise outstanding balances, partial and full debt settlements, overpayment prevention, and deterministic append-only ledger audit trails.
- **Returns & Stock Reversals:** Standalone and **original-transaction-linked** Customer Returns and Supplier Returns with historical price/cost preservation and cumulative returnable quantity validation.
- **Operating Expenses:** Review and confirm vouchers offline, search by title, note or actor, and filter by category. Amounts are recorded in integer paise.
- **Unified Transaction History & Dashboard:** Chronological audit trail across sales, purchases, and returns, plus real-time KPIs and stockout alerts.
- **Cloud Control Center & Admin Portal (Infrastructure):** Optional multi-device pairing, encrypted cloud sync foundation, and separate `@merchant-os/admin-portal` workspace.

---

## Technology Stack

| Layer | Technology |
|---|---|
| **App Shell & Mobile Bridge** | Tauri 2 (`@tauri-apps/cli` ^2.2.4, `@tauri-apps/api` ^2.2.0) |
| **Frontend UI** | React 19, TypeScript 5.8, Vite 6 |
| **Backend & Transaction Engine** | Rust (2021 edition), `rusqlite` 0.32 (`bundled`, `backup`) |
| **Database** | Local SQLite (sole runtime ownership in Rust) |
| **Schema & Migrations** | Drizzle ORM 0.38 / Drizzle Kit 0.30 (`database/`), applied via Rust embedded migrations |
| **Cryptography & Auth** | `argon2`, `aes-gcm`, `ed25519-dalek`, `p256` (WebAuthn/MFA) |

---

## Architecture Overview & Offline-First Philosophy

1. **Authoritative SQLite Ownership:** The Rust backend (`apps/desktop/src-tauri/src/db/`) is the sole runtime owner of SQLite.
2. **UI Isolation:** The React UI (`apps/desktop/src/`) never accesses SQLite directly; all operations pass through typed Tauri IPC commands (`apps/desktop/src/services/` ↔ `apps/desktop/src-tauri/src/commands.rs`).
3. **Two-Stage Confirmation Boundary:** Financial and inventory mutations (`prepare_*` → `confirm_*`) generate a session-bound, single-use `preparationToken` and revalidate live SQLite state inside serialized atomic transactions (`TransactionEngine`).
4. **100% Offline Operation:** Product creation, stock adjustments, POS checkout, purchases, customer/supplier payments, and returns work completely offline.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for full details.

---

## Repository Structure

```text
Merchant OS/
├── apps/
│   ├── desktop/              # Tauri 2 + React + Rust application (Android & Windows)
│   │   ├── src/              # React UI, services, and formatting utilities
│   │   └── src-tauri/        # Rust backend, TransactionEngine, SQLite DB, gen/android/
│   └── admin-portal/         # Platform administration web portal
├── shared/                   # Shared TypeScript contracts (@merchant-os/shared)
├── database/                 # Drizzle ORM schemas and SQL migrations (@merchant-os/database)
├── tests/                    # Workspace contract tests (@merchant-os/tests)
├── scripts/                  # Development helper scripts (e.g. dev-desktop.ps1)
├── docs/                     # Architecture, build, database, roadmap, and audit docs
├── package.json              # Root npm workspaces manifest
└── tsconfig.base.json        # Strict shared TypeScript config
```

---

## Installation & Setup

### Prerequisites

- **Node.js** (LTS / v20+) & **npm**
- **Rust** (`rustup`, `cargo`, `rustc`) + Windows MinGW-w64 (WinLibs UCRT on Windows)
- **For Android builds:** JDK 21 (Temurin), Android Studio / Android SDK (Platform 36, Build Tools 36.0.0, Platform Tools, Command-line Tools), Android NDK (`30.0.16248370`), and Rust target `aarch64-linux-android`

### Install Dependencies

```bash
npm install
npm run build --workspace=@merchant-os/shared
```

---

## Common Commands

### Frontend Development & Checks

```bash
npm run dev                                        # Start Vite dev server for desktop UI
npm run typecheck --workspace=@merchant-os/desktop # TypeScript check
npm run build                                      # Build all workspaces (shared, database, desktop, admin-portal, tests)
```

### Desktop (Windows)

```bash
npm run dev:desktop                                # Launch Tauri Windows dev window (isolated dev DB)
cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml
```

### Android APK Build & Install

```bash
# Cross-compile check
cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --lib --target aarch64-linux-android

# Build debug APK
npm --workspace=@merchant-os/desktop run tauri -- android build --debug --target aarch64 --apk --ci

# Install on connected Android device or emulator
adb install -r apps/desktop/src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk
```

See [docs/ANDROID_BUILD.md](docs/ANDROID_BUILD.md) for environment variables (`JAVA_HOME`, `ANDROID_HOME`, `NDK_HOME`, NDK Clang linker env vars) and emulator instructions.

### Testing

```bash
npm run test:rust                                  # Run full Rust backend test suite
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test returns_ipc_test
```

---

## Current Development Status

| Phase | Feature Area | Status |
|---|---|---|
| 7.5A | Product Management | **Complete** |
| 7.5B | Inventory Management | **Complete** |
| 7.5C | Sales & Checkout | **Complete** |
| 7.5D | Purchase Management | **Complete** |
| 7.5E | Customer Credits | **Complete** |
| 7.6 (+ Follow-up) | Returns Management & Transaction Linking | **Complete** |
| 7.7 | [Expenses Management](docs/reviews/PHASE-7.7-EXPENSES-VERIFICATION.md) | **Complete** |
| 7.8 | [Reports & Analytics](docs/reviews/PHASE-7.8.4-INTERACTIVE-ACCEPTANCE-QA.md) | **Verified (Emulator + Windows)** |
| 7.9 | [Backup & Restore](docs/reviews/PHASE-7.9.2-RECOVERY-DURABILITY-VERIFICATION.md) | **Verified (Emulator + Windows + SAF + Durability)** |

---

## Documentation Index

- [Architecture Overview](docs/ARCHITECTURE.md)
- [Development Guide](docs/DEVELOPMENT_GUIDE.md)
- [Android Build Guide](docs/ANDROID_BUILD.md)
- [Database & Migration Guide](docs/DATABASE.md)
- [Feature Inventory](docs/FEATURES.md)
- [Development Roadmap](docs/ROADMAP.md)
- [AI Assistant Handover Guide](docs/AI_HANDOVER.md)
- [Contributing Guidelines](CONTRIBUTING.md)
- [Changelog](CHANGELOG.md)
