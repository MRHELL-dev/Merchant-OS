# Merchant OS — Phase 7.1: Android Compatibility Assessment

**Date:** 2026-12-10  
**Scope:** Read-only architecture, dependency, toolchain, and runtime compatibility assessment for extending Merchant OS to Android while preserving the existing Windows desktop application, offline-first SQLite guarantees, and RBAC security model.  
**Git Baseline Verified:** Branch `main`, `HEAD` `ecfdd8a76e4f0a280b187dd795b6f24ae0048ce1` (`109` modified/untracked working-tree entries preserved; zero code, schema, or database changes performed).

---

## 1. Existing Architecture Assessment

Merchant OS is an NPM workspace monorepo (`shared`, `database`, `apps/desktop`, `apps/admin-portal`, `tests`) whose offline-first merchant terminal application (`@merchant-os/desktop`) pairs a React + TypeScript + Vite frontend with a Rust + SQLite Tauri v2 backend:

- **Frontend (`apps/desktop/`):** React `19.0.0`, TypeScript `5.8.2`, Vite `6.2.0`, `@tauri-apps/api` `2.11.1` (`invoke` from `@tauri-apps/api/core`), `@tauri-apps/plugin-opener` `2.5.5`, and `@merchant-os/shared`. Every business operation crosses Tauri IPC (`invoke`) rather than accessing SQLite directly from JavaScript (`apps/desktop/src/services/*.service.ts`). `vite.config.ts` already binds to `process.env.TAURI_DEV_HOST` for mobile dev HMR.
- **Backend Core (`apps/desktop/src-tauri/`):** Tauri `2.11.5`, `tauri-build` `2.6.3`, `tauri-plugin-opener` `2.5.5`, `rusqlite` `0.32.1` (`features = ["bundled", "backup"]` -> `libsqlite3-sys 0.30.1`), plus pure-Rust crypto crates (`argon2`, `sha2`, `hex`, `base64`, `ed25519-dalek`, `hmac`, `sha1`, `aes-gcm`, `p256`, `ciborium`, `coset`).
- **Database & Offline Engine (`src/db/`):** Authoritative local SQLite database opened via `app.path().app_data_dir()` (`resolve_db_path` in `src/lib.rs`), running WAL mode, foreign keys, compiled Rust migrations (`src/db/migration.rs`), atomic transactions (`src/engine/`), and SQLite `VACUUM INTO` + Online Backup API (`src/db/mod.rs`). No cloud connection is required for Products, Inventory, POS Sales, Purchases, Supplier Ledgers, Customer Credits, Expenses, Returns, Stock Corrections, Unified History, or Offline WhatsApp Ordering (`wa.me`).
- **Pre-Existing Mobile Scaffold (`apps/desktop/src-tauri/gen/android/`):** An untracked Tauri v2 Android Gradle skeleton already exists in the working tree (`compileSdk = 36`, `minSdk = 24`, `targetSdk = 36`, `applicationId = "com.merchantos.desktop"`, AGP `8.11.0`, Kotlin `1.9.25`, Gradle wrapper `9.7.1`, `MainActivity : TauriActivity()`). However, it is incomplete: `app/tauri.build.gradle.kts` (referenced by `app/build.gradle.kts:71`) does not exist on disk yet, `apps/desktop/src-tauri/capabilities/` does not exist, and `Cargo.toml` is missing the `"cdylib"` crate type needed to produce `libdesktop_lib.so`.

---

## 2. Android Compatibility Findings (Classification Matrix)

### A. Compatible Without Changes

| Component / Area | Verified Evidence | Assessment |
| :--- | :--- | :--- |
| **React + TypeScript + Vite SPA & Tauri IPC Services** | `apps/desktop/src/services/*.service.ts`, `vite.config.ts` | Uses standard `@tauri-apps/api/core` `invoke(...)` and `TAURI_DEV_HOST`. Compatible with Android WebView (`androidx.webkit:1.14.0`). |
| **SQLite Engine & Bundled C SQLite3** | `Cargo.toml:32`, `Cargo.lock`, `src/db/mod.rs` | `rusqlite` `0.32.1` uses `bundled` + `backup` features, compiling SQLite3 statically via NDK C compiler (`cc`), avoiding fragmented OEM Android SQLite versions and supporting `VACUUM INTO` / WAL / `PRAGMA foreign_keys = ON`. |
| **All Offline Merchant Business Modules & RBAC** | `src/engine/`, `src/identity/`, `src/auth/`, `src/auth_session/`, `src/device_auth/`, `src/subscription/`, `src/license/`, `src/notification/`, `src/ai/`, `src/control_center/` | Pure-Rust logic + SQLite queries + pure-Rust cryptography. No Win32 APIs, no cloud requirement, full Admin/Employee permission parity. |
| **Pure-Rust Cryptography Stack** | `Cargo.toml:33-43` | `argon2`, `ed25519-dalek`, `p256`, `aes-gcm`, `sha2`, `hmac`, `sha1`, `ciborium`, `coset` require no OpenSSL/MSVC/system native libraries. |
| **Android Build Scaffold Entrypoint Hook** | `src/lib.rs:183` | `#[cfg_attr(mobile, tauri::mobile_entry_point)] pub fn run()` is already annotated on `desktop_lib::run()`. |
| **In-Process Cloud Sync Outbox & Conflict Models** | `src/sync/`, `src/cloud/` | Outbox persistence, cursor tracking, and conflict state machine are SQLite-backed and platform-independent. (`merchant-os-cloud` binary is separate server code, not bundled in Android.) |

### B. Compatible with Minor Modifications

| Component / Area | Current Behavior / Location | Required Modification & Technical Reason |
| :--- | :--- | :--- |
| **`Cargo.toml` Library Target (`crate-type`)** | `apps/desktop/src-tauri/Cargo.toml:9`: `crate-type = ["staticlib", "rlib"]` | Add `"cdylib"` (`["staticlib", "cdylib", "rlib"]`). Tauri Android loads `libdesktop_lib.so` dynamically via JNI; without `cdylib`, Android APK linking/runtime fails. |
| **Feature Gating in `Cargo.toml` & `src/lib.rs`** | `Cargo.toml:21-22` (`default = ["desktop"]`), `src/lib.rs:4,20,182` (`#[cfg(feature = "desktop")]`) | Works only while default features stay enabled, which is fragile for mobile commands/CLI builds. Rename or introduce explicit Tauri runtime feature (or gate mobile/desktop uniformly) without breaking `merchant-os-cloud`. |
| **Temporary Paths in Backup & Rollback (`std::env::temp_dir()`)** | `src/backup/mod.rs:167,673,894`; `src/db/mod.rs:182` | `validate_and_extract_backup_content` and `restore_backup_file` write `val_sandbox_*.db` and `candidate_restore_*.db` to `std::env::temp_dir()`. **On Android, `std::env::temp_dir()` typically resolves to `/data/local/tmp`, which is non-writable (`PermissionDenied`) inside Android app sandboxes.** Route scratch paths through `app.path().app_cache_dir()` or `db_path.parent()` (app-private storage). |
| **Incomplete `gen/android/` & Missing `capabilities/`** | `gen/android/app/build.gradle.kts:71`, missing `apps/desktop/src-tauri/capabilities/` | Missing `app/tauri.build.gradle.kts`; `tauri.conf.json` bundles Windows-specific `WebView2Loader.dll` in `bundle.resources`. Regenerate `gen/android` cleanly after fixing `Cargo.toml`, add Tauri v2 capability ACL files for any mobile plugins, and guard desktop-only bundle resources if needed. |
| **Android Safe-Area / Edge-to-Edge & Narrow Phone UI** | `gen/android/.../MainActivity.kt:8` (`enableEdgeToEdge()`), `src/index.css:6576`, `src/App.tsx` | Responsive CSS and `@media (pointer: coarse)` 44px targets already exist, but `enableEdgeToEdge()` draws behind Android status/navigation bars unless `env(safe-area-inset-top/bottom)` padding is added; narrow phone viewports (`360px–412px`) and desktop keyboard labels (`Press F2`, `[Enter to add]`) need light polish. |
| **WebView `sessionStorage` Lifecycle** | `ControlCenterWorkspace.tsx:22,143`, `App.tsx:1320` | `localStorage` (`merchant_session_token`) persists across restarts, whereas Android OS memory reclamation kills the background Activity and wipes `sessionStorage` (`cc_admin_token`). Minor UX adjustment needed if admin session persistence across backgrounding is desired. |

### C. Requires Android-Specific Implementation

| Feature | Current Desktop Implementation | Why Android-Specific Work Is Required |
| :--- | :--- | :--- |
| **OS-Backed Device Keystore** | `src/keystore/provider.rs`, `src/keystore/service.rs:41-51` | On Windows, `DeviceKeystore::default_for_platform` uses `WindowsDpapiProvider` (`CryptProtectData`, OS-backed). On non-Windows targets (including Android), it falls back to `FileProtectedProvider` (plain unencrypted bytes + SHA-256 checksum at POSIX `0600`, `is_hardware_or_os_backed() == false`). Production Android security requires Android Keystore (`KeyStore` / TEE / StrongBox) or EncryptedFile JNI/plugin integration. |
| **Receipt, Invoice & Stock Slip Printing** | `App.tsx` calls `window.print()` at `9` locations (`L10449`..`L13738`); zero `@media print` CSS rules exist | Android `WebView` inside Tauri does not natively provide a desktop print dialog for `window.print()`. Requires an Android print bridge (`PrintManager` + `WebView.createPrintDocumentAdapter`), shareable PDF generation, and/or Bluetooth ESC/POS 58mm/80mm thermal printer support. |
| **Backup Archive Export / Import Beyond Sandbox** | `src/backup/mod.rs` (`<app_data_dir>/backups`), `backup.service.ts` | Internal `app_data_dir/backups` works offline for automatic retention/restore, but Android isolates `/data/data/<app_id>/files/backups` from user file managers and deletes it on uninstall. User-accessible export/import requires Android Storage Access Framework (`ACTION_CREATE_DOCUMENT` / `ACTION_OPEN_DOCUMENT` via `tauri-plugin-dialog` + Android `fs` / share sheet). |
| **Camera Barcode Scanning** | `App.tsx:6312,6705` (keyboard/USB-HID input + Enter submit) | External Bluetooth/USB HID scanners work via keyboard input, but phone/tablet camera scanning requires `@tauri-apps/plugin-barcode-scanner` (with runtime `CAMERA` permission prompt; `AndroidManifest.xml:5` already declares permission) or `getUserMedia` camera flow. |
| **External WhatsApp Link Dispatch (`wa.me`)** | `WhatsAppOrderingModal.tsx:144` copies `generatedLink.url` to clipboard; `tauri-plugin-opener` initialized in `lib.rs:186` but unused | Launching WhatsApp directly from Android requires calling `@tauri-apps/plugin-opener` `openUrl(...)` plus `<queries>` intent declarations in `AndroidManifest.xml` for Android 11+ (API 30+) package visibility. |

### D. Not Currently Compatible

| Component / Capability | Observed Blocker | Technical Explanation |
| :--- | :--- | :--- |
| **Current Build Host Execution** | Host only has `x86_64-pc-windows-gnu`, no Android SDK platforms/build-tools, no Android targets, no `ANDROID_HOME`/`NDK_HOME`/`JAVA_HOME` | `cargo` / Tauri CLI cannot cross-compile Android `.so` libraries or package an APK until missing Rust targets and Android SDK components are installed and env vars configured. |
| **Unsanitized `std::env::temp_dir()` Backup Validation/Restore** | `src/backup/mod.rs:673,894` | Writing temp SQLite sandboxes directly to `std::env::temp_dir()` fails at runtime inside Android's sandbox unless moved to `app_cache_dir()` / `app_data_dir()`. |
| **WebView `window.print()` Receipts (`App.tsx`)** | `App.tsx` (`9` call sites) | Invoking `window.print()` in Tauri's Android `WebView` fails or silently no-ops without a native Android print adapter or PDF/Bluetooth bridge. |
| **Desktop-Specific Packaging & Server Binaries (`desktop.exe`, `WebView2Loader.dll`, `merchant-os-cloud`, `build.rs` `windres`)** | `Cargo.toml:11-18`, `build.rs:135-196`, `tauri.conf.json:30-47` | Strictly Windows/desktop server artifacts (guarded cleanly by `target_os == "windows"` in `build.rs` / `#[cfg]`, excluded from Android builds). |

---

## 3. Android Toolchain Audit (Installed vs. Missing on Host)

Verified directly via `rustup`, `java`, `javac`, `npx tauri info`, filesystem checks, and Windows environment variables:

| Requirement | Installed / Current State | Required for Tauri v2 Android | Status |
| :--- | :--- | :--- | :--- |
| **Rust & Cargo** | `rustc 1.98.1`, `cargo 1.98.1`, `rustup 1.29.1` | Rust `>= 1.77` + `rustup` | **INSTALLED** |
| **Rust Android Targets** | Only `x86_64-pc-windows-gnu` installed | `aarch64-linux-android` (physical ARM64), `armv7-linux-androideabi`, `i686-linux-android`, `x86_64-linux-android` (emulator) | **MISSING (4 targets)** |
| **Tauri CLI & Core** | `@tauri-apps/cli 2.11.4`, `tauri 2.11.5`, `tauri-build 2.6.3` | Tauri `2.x` (`npx tauri android ...`) | **INSTALLED** |
| **Node.js / npm** | `node 24.19.0`, `npm 11.17.0` | LTS Node + npm | **INSTALLED** |
| **Android NDK** | Found `C:\Users\adity\AppData\Local\Android\Sdk\ndk\26.1.10909125` | NDK r26+ (`26.1.10909125` matches Tauri v2 expectations) | **PARTIAL** (installed on disk, `NDK_HOME` / `ANDROID_NDK_HOME` env vars **UNSET**) |
| **Android SDK Platforms & Tools** | Missing `platforms/`, `build-tools/`, `cmdline-tools/`, `platform-tools/` (`adb` not found); `ANDROID_HOME` & `ANDROID_SDK_ROOT` **UNSET** | `platforms;android-36` (matching `compileSdk = 36`), `build-tools;35/36.x`, `platform-tools` (`adb`), `cmdline-tools` | **MISSING** |
| **Android Studio / Emulator** | Missing at `C:\Program Files\Android\Android Studio` and `%LOCALAPPDATA%\Programs\Android Studio` | Recommended for SDK Manager, AVD Emulator, Logcat, JBR | **MISSING** |
| **Java / JDK** | Oracle JDK `26.0.2` (`java` / `javac 26.0.2`); `JAVA_HOME` **UNSET** | JDK `17` or `21` LTS (Android Gradle Plugin `8.11.0` & Kotlin `1.9.25` do **not** target JDK 26 cleanly) | **INCOMPATIBLE VERSION / `JAVA_HOME` UNSET** |
| **Gradle** | No global `gradle` in PATH; `gen/android/gradlew.bat` present (`gradle-9.7.1-bin.zip`); `C:\Users\adity\.gradle` exists | Gradle wrapper (`gradlew.bat`) + compatible JDK/AGP alignment | **PRESENT (untested offline; requires JDK 17/21 & SDK)** |

---

## 4. Compatible and Incompatible Dependencies

### Rust Dependencies (`apps/desktop/src-tauri/Cargo.toml` / `Cargo.lock`)
- **Android-Compatible:** `tauri` (`2.11.5`), `tauri-build` (`2.6.3`), `tauri-plugin-opener` (`2.5.5`), `serde`/`serde_json` (`1.0`), `rusqlite` (`0.32.1`, `bundled` + `backup`), `argon2` (`0.5.3`), `sha2` (`0.10`), `hex` (`0.4`), `base64` (`0.22`), `ed25519-dalek` (`3.0.0`), `hmac` (`0.12`), `sha1` (`0.10`), `aes-gcm` (`0.10`), `p256` (`0.13.2`), `ciborium` (`0.2`), `coset` (`0.4`).
- **Desktop / Build Configuration Adjustments:**
  - `[lib]` `crate-type` must include `"cdylib"`.
  - `[build-dependencies]` / `build.rs`: Windows manifest/WebView2 logic is already scoped inside `if target_os == "windows"`, with non-Windows calling `tauri_build::try_build(tauri_build::Attributes::new())` (`build.rs:197`).
  - `src/cloud/server.rs` (`std::net::TcpListener`): only invoked by desktop/cloud server binary `merchant-os-cloud`, not by Tauri commands.

### Frontend Dependencies (`apps/desktop/package.json`)
- **Android-Compatible:** `react` (`19.0.0`), `react-dom` (`19.0.0`), `@tauri-apps/api` (`^2.2.0` -> `2.11.1`), `@tauri-apps/plugin-opener` (`^2.2.5` -> `2.5.5`), `@merchant-os/shared`.
- **Expected Future Mobile Plugin Additions (for Phase 7.2+):** `@tauri-apps/plugin-dialog` / `@tauri-apps/plugin-fs` (external backup export/import), `@tauri-apps/plugin-barcode-scanner` (camera barcode scan, if desired), and custom/Kotlin plugin hooks for Android PrintManager / Keystore / Bluetooth ESC-POS printing.

---

## 5. Required Modifications Summary (For Future Phase 7.2+)

1. **Toolchain Provisioning (User/Environment Step):** Install Android SDK `platforms;android-36`, `build-tools`, `platform-tools` (`adb`), `cmdline-tools` (or Android Studio), install JDK 17 or 21 LTS, set `JAVA_HOME`, `ANDROID_HOME`, `NDK_HOME` (`C:\Users\adity\AppData\Local\Android\Sdk\ndk\26.1.10909125`), and run `rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android`.
2. **Rust Build & Sandbox Fixes:**
   - Update `apps/desktop/src-tauri/Cargo.toml` `[lib]` `crate-type = ["staticlib", "cdylib", "rlib"]`.
   - Replace `std::env::temp_dir()` scratch database paths in `src/backup/mod.rs` and fallback in `src/db/mod.rs` with `app_cache_dir()` / `app_data_dir()` passed from Tauri `AppHandle` (`app.path().app_cache_dir()`).
   - Regenerate `gen/android` cleanly via `npx tauri android init` (so `app/tauri.build.gradle.kts` exists and matches `tauri` `2.11.5`) and align AGP / Gradle / Kotlin compatibility with JDK 17/21.
   - Add `apps/desktop/src-tauri/capabilities/default.json` (plus Android-specific permissions when adding camera/dialog/opener calls).
3. **Android Native Hardware/OS Bridges (Phase 7.3+):**
   - Implement Android Keystore (`KeyStore` / `EncryptedFile`) provider behind `KeystoreProvider` trait in `src/keystore/provider.rs` instead of falling back to unencrypted `FileProtectedProvider` in production mobile builds.
   - Implement Android receipt printing (`PrintManager` PDF print/share and/or Bluetooth thermal printer) to replace raw `window.print()`.
   - Add Storage Access Framework export/import for `.mosbackup` archives outside app-private storage.
   - Add safe-area inset handling (`env(safe-area-inset-*)`) for `enableEdgeToEdge()`, phone-width polish (`360px–412px`), and mobile alternatives for `F2` shortcuts.

---

## 6. Expected Implementation Challenges

1. **AGP `8.11.0` + Gradle `9.7.1` + Kotlin `1.9.25` vs. JDK `26.0.2`:** The existing `gen/android/` files were generated with very recent Gradle (`9.7.1`) and `compileSdk = 36` alongside `kotlin-gradle-plugin:1.9.25`, while the host has JDK `26.0.2`. Expect Gradle sync/Kotlin compilation errors unless JDK 17/21 LTS is used and Gradle/AGP/Kotlin versions are aligned during `tauri android init`.
2. **`std::env::temp_dir()` Silent Failure on Real Android Devices:** Desktop unit tests and Windows runtimes succeed with `std::env::temp_dir()`, masking Android sandbox failures until a real APK/emulator validates or restores a backup.
3. **Edge-to-Edge System Bar Overlap:** `MainActivity.kt` calls `enableEdgeToEdge()`, which pushes WebView under Android's top status bar and bottom navigation gesture bar until safe-area CSS insets are added.
4. **Receipt Printing Expectations:** Retail POS merchants expect 1-tap thermal printing or WhatsApp/PDF sharing rather than desktop print-spooler dialogs. `window.print()` alone cannot satisfy Android POS receipt workflows.
5. **Dual Release Signing & Identity Consistency:** Desktop (`tauri.conf.json` `com.merchantos.desktop`) should decide whether Android shares `com.merchantos.desktop` or uses a distinct package ID (`com.merchantos.android` / keystore migration compatibility in `device_auth` + `sync`).

---

## 7. Recommended Android Implementation Approach

Proceed incrementally while keeping the Windows desktop build green at every step:

- **Phase 7.2 — Android Toolchain Setup & Minimal Bootable APK (Emulator/Dev):**
  1. Provision Android SDK (`android-36`, `build-tools`, `platform-tools`), JDK 17/21 LTS, env vars (`JAVA_HOME`, `ANDROID_HOME`, `NDK_HOME`), and Rust Android targets.
  2. Add `"cdylib"` to `Cargo.toml`, fix `std::env::temp_dir()` in `backup/mod.rs` & `db/mod.rs` to use `app_data_dir` / `app_cache_dir`, regenerate `gen/android` (`tauri.build.gradle.kts`), and add `capabilities/default.json`.
  3. Boot Merchant OS offline on an Android Emulator (`npx tauri android dev`) and verify first-run onboarding, SQLite migrations, POS sale, purchase, credit, return, stock adjustment, and internal backup/restore against a clean emulator DB.
- **Phase 7.3 — Android Security, Safe Areas & Mobile UX:**
  1. Implement Android Keystore hardware/OS-backed encryption for `DeviceKeystore`.
  2. Add CSS `env(safe-area-inset-*)` padding for `enableEdgeToEdge()`, mobile-width (`360px–412px`) layout verification, and touch alternatives for `F2` shortcuts.
  3. Wire `tauri-plugin-opener` (`wa.me` + Android `<queries>` intent) and external backup export/import via Android Storage Access Framework (`tauri-plugin-dialog` / `tauri-plugin-fs`).
- **Phase 7.4 — Printing & Hardware Peripherals (POS Readiness):**
  1. Replace raw `window.print()` with Android `PrintManager` PDF share/print and optional Bluetooth ESC/POS thermal receipt output.
  2. Optionally add `@tauri-apps/plugin-barcode-scanner` for camera scanning alongside existing keyboard-wedge/Bluetooth HID support.

---

## 8. Phase 7.2 Readiness Decision

**Status: CONDITIONAL GO — Safe to Begin Phase 7.2 Only After Prerequisite Toolchain & Sandbox Fixes**

- **Architecture Verdict:** The existing Tauri v2 + React + Rust + bundled `rusqlite` architecture **is fundamentally viable and well-suited** for an offline-first Android build without replacing SQLite or adding cloud dependencies.
- **Immediate Gate Before Phase 7.2 Compilation:** Phase 7.2 **cannot compile or run an Android APK as-is today** until (a) the missing Android SDK components, JDK 17/21 LTS, env vars, and Rust `*-linux-android` targets are installed, (b) `"cdylib"` is added to `Cargo.toml`, (c) `std::env::temp_dir()` backup/restore paths are moved into `app_cache_dir()`/`app_data_dir()`, and (d) `gen/android/` (`tauri.build.gradle.kts`) is cleanly regenerated.
- Phase 7.2 has **not** been started; awaiting user approval of this assessment before making any toolchain or code changes.
