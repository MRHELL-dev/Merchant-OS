# Merchant OS — Development Guide

This guide covers setting up the local development environment and running checks, builds, and tests for both **Android** and **Windows**.

---

## 1. Required Software

- **Node.js:** v20 LTS or newer (verified with v24.x) and **npm**
- **Rust:** `rustup`, `rustc`, `cargo` (2021 edition)
- **Windows C/C++ Toolchain (for Windows builds & Rust tests):** WinLibs MinGW-w64 POSIX UCRT (`gcc` / `ld` in `PATH`)
- **Android Toolchain (for Android builds):**
  - **JDK 21 LTS** (e.g., Eclipse Temurin 21)
  - **Android Studio / Android SDK:** Platform `android-36`, Build Tools `36.0.0`, Platform Tools (`adb`), Command-line Tools
  - **Android NDK:** `30.0.16248370`
  - **Rust Android target:** `rustup target add aarch64-linux-android`

---

## 2. Project Installation

```bash
git clone git@github.com:MRHELL-dev/Merchant-OS.git
cd "Merchant OS"
npm install
npm run build --workspace=@merchant-os/shared
```

---

## 3. Development Commands

### Frontend & Workspaces

```bash
# Desktop Vite dev server (UI only)
npm run dev

# Admin portal dev server
npm run portal:dev

# Typecheck desktop workspace (build @merchant-os/shared first if contracts changed)
npm run build --workspace=@merchant-os/shared
npm --workspace=@merchant-os/desktop run typecheck

# Build all workspaces (shared, database, desktop, admin-portal, tests)
npm run build
```

### Windows Desktop Development

```powershell
# Preflight environment check
npm run dev:desktop:check

# Launch Tauri Windows desktop dev window (uses isolated dev database)
npm run dev:desktop
```

> **Note:** On Windows PowerShell where execution policy restricts `npm.ps1`, invoke `npm.cmd` instead of `npm`.

---

## 4. Rust Compilation & Testing

Ensure WinLibs `mingw64/bin` is ahead of any legacy 32-bit MinGW in `PATH` on Windows:

```powershell
# Windows Rust compilation check
cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml

# Run all Rust backend tests
npm run test:rust

# Run focused feature integration suites
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test product_catalog_test
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test products_inventory_test
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test stock_corrections_ipc_test
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test sales_ipc_test
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test purchase_ipc_test
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test supplier_payments_test
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test customer_credits_ipc_test
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test returns_ipc_test
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test unified_history_test
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test database_test
```

---

## 5. Production Builds

### Frontend Production Bundle

```bash
npm run build
```

### Android Debug APK

See [docs/ANDROID_BUILD.md](ANDROID_BUILD.md) for full environment setup and APK build commands.

### Windows Desktop Installer

```bash
npm --workspace=@merchant-os/desktop run tauri -- build --config apps/desktop/src-tauri/tauri.windows.conf.json
```

---

## 6. Troubleshooting

- **`Property '...' does not exist` in `@merchant-os/desktop` typecheck after editing `shared/`:** Rebuild `@merchant-os/shared` (`npm run build --workspace=@merchant-os/shared`) before running `typecheck`.
- **Windows linker errors (`ld.exe` / MinGW32):** Prepend WinLibs `mingw64/bin` to `$env:PATH` in the active shell before running `cargo`.
- **Android Gradle JDK mismatch:** Verify `JAVA_HOME` points to JDK 21 and `apps/desktop/src-tauri/gen/android/gradlew.bat --version` reports JVM 21 and Gradle `8.14.3`.
- **PowerShell `npm.ps1` execution policy block:** Use `npm.cmd` in Windows PowerShell.
