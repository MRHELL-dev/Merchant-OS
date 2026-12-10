# Merchant OS — Phase 7.2A: Android Environment & SDK Verification Report

**Date:** 2026-12-10  
**Scope:** Read-only verification of Android Studio, Android SDK, NDK, Java, ADB, environment variables, Rust targets, and Gradle wrapper state.  
**Safety Compliance:** Zero source files, `Cargo.toml`, Gradle configs, installed packages, or SQLite databases were modified (`merchant_os.db` `794,624` bytes `12/01/2026 20:12:48`; `dev_merchant_os.db` `4,096` bytes `09/20/2026 13:36:18`; `git status --short` `109` lines unchanged).

---

## 1. Installed Android SDK Components (`C:\Users\adity\AppData\Local\Android\Sdk`)

| Component | Expected / Target | Actual State & Exact Version (`source.properties`) | Status |
| :--- | :--- | :--- | :--- |
| **SDK Platforms (`platforms/`)** | `platforms\android-36` (matches `compileSdk = 36` in `gen/android/app/build.gradle.kts`) | Only `platforms\android-37.0` (`Android SDK Platform 17`, `Platform.Version=17`, `AndroidVersion.ApiLevel=37.0`, `Pkg.Revision=2`) is installed. **`platforms\android-36` is NOT installed.** | **VERSION MISMATCH / MISSING `android-36`** |
| **Build Tools (`build-tools/`)** | Build Tools matching SDK | `build-tools\36.0.0` (`Pkg.Revision=36.0.0`) installed. | **INSTALLED** |
| **Platform Tools (`platform-tools/`)** | `adb.exe` + platform tools | `platform-tools` (`Pkg.Revision=37.0.3`, `adb.exe` present) installed. | **INSTALLED (not on `PATH`)** |
| **Command-line Tools (`cmdline-tools/`)** | SDK CLI (`sdkmanager`, `avdmanager`) | `cmdline-tools\latest` (`Pkg.Path=cmdline-tools;24.0`, `Pkg.Revision=24.0`) installed. | **INSTALLED** |
| **Other SDK Folders** | Optional/supporting | `emulator/`, `licenses/`, `sources/`, `system-images/` present. | **PRESENT** |

---

## 2. Exact Installed Tool & IDE Versions Summary

- **Android Studio:** Installed at `C:\Program Files\Android\Android Studio` (`bin/`, `jbr/`, `lib/`, `plugins/`, `build.txt`).
- **Rust / Cargo:** `rustc 1.98.1 (48a229cea 2026-09-01)`, `cargo 1.98.1 (797e8a9bc 2026-08-05)`.
- **Rust Installed Targets:** `aarch64-linux-android`, `x86_64-pc-windows-gnu`.
- **Android Platform (`platforms/`):** `android-37.0` (`ApiLevel=37.0`, `Pkg.Revision=2`).
- **Android Build Tools:** `36.0.0`.
- **Android Platform Tools / ADB:** `37.0.3` (`Android Debug Bridge version 1.0.41`, `Version 37.0.3-16887417`).
- **Android Command-line Tools:** `24.0` (`cmdline-tools\latest`).
- **Android NDK r30 (`30.0.16248370`):** Complete installation (`Pkg.ReleaseName = r30`).
- **Android NDK `26.1.10909125`:** Incomplete 53-byte stub (`source.properties` only — invalid).
- **Gradle Wrapper:** `Gradle 9.7.1` (`Kotlin 2.4.0`, `Groovy 4.0.32`, `Ant 1.10.17`).

---

## 3. JDK Status

- **`JAVA_HOME`:** **UNSET** in Process, User, and Machine environments.
- **`java -version` / `javac -version` (on `PATH` via `C:\Program Files\Common Files\Oracle\Java\javapath`):**
  - `java version "26.0.2" 2026-07-21`
  - `javac 26.0.2` (`C:\Program Files\Java\jdk-26.0.2`)
- **Android Studio Bundled JBR (`C:\Program Files\Android\Android Studio\jbr`):**
  - `openjdk version "25.0.4.1" 2026-08-18`
  - `javac 25.0.4.1`
- **JDK 21 LTS Availability:** **NOT INSTALLED** (`C:\Program Files\Eclipse Adoptium` and `C:\Program Files\Microsoft` do not exist; `C:\Program Files\Java` contains only `jdk-26.0.2` and `latest`).

---

## 4. Android NDK Completeness Verification

| NDK Directory | Version (`source.properties`) | `source.properties` | `toolchains\llvm` | `...\windows-x86_64\bin\clang.exe` | `build\cmake` | Verdict |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `C:\Users\adity\AppData\Local\Android\Sdk\ndk\26.1.10909125` | `26.1.10909125` | Yes | **No** | **No** | **No** | **INVALID / INCOMPLETE STUB** |
| `C:\Users\adity\AppData\Local\Android\Sdk\ndk\30.0.16248370` | `30.0.16248370` (`r30`) | Yes | **Yes** | **Yes** | **Yes** | **VALID / COMPLETE** |

**Important Risk Note:** Because the invalid stub directory `ndk\26.1.10909125` still sits alongside `ndk\30.0.16248370` and `NDK_HOME` is unset, build tools or Tauri scripts enumerating `ndk/` could resolve the broken stub unless `NDK_HOME` explicitly points to `ndk\30.0.16248370` and the `26.1.10909125` stub folder is removed.

---

## 5. ADB Status

- **`adb version` (bare shell command):** **FAILED** (`'adb' is not recognized as an internal or external command`).
- **Direct binary check (`C:\Users\adity\AppData\Local\Android\Sdk\platform-tools\adb.exe version`):** **PASSED**
  - `Android Debug Bridge version 1.0.41`
  - `Version 37.0.3-16887417`
- **Root Cause:** `C:\Users\adity\AppData\Local\Android\Sdk\platform-tools` is not listed in User, Machine, or Process `PATH`.

---

## 6. Environment Variable Status

| Variable | Process Value | User Value | Machine Value | Status |
| :--- | :--- | :--- | :--- | :--- |
| `ANDROID_HOME` | `C:\Users\adity\AppData\Local\Android\Sdk` | `C:\Users\adity\AppData\Local\Android\Sdk` | *(unset)* | **Configured** |
| `ANDROID_SDK_ROOT` | `C:\Users\adity\AppData\Local\Android\Sdk` | `C:\Users\adity\AppData\Local\Android\Sdk` | *(unset)* | **Configured** |
| `NDK_HOME` | *(unset)* | *(unset)* | *(unset)* | **MISSING** (must point to `...\ndk\30.0.16248370`) |
| `ANDROID_NDK_HOME` | *(unset)* | *(unset)* | *(unset)* | **UNSET** |
| `JAVA_HOME` | *(unset)* | *(unset)* | *(unset)* | **MISSING** |
| `PATH` (`platform-tools`) | *Not present* | *Not present* | *Not present* | **MISSING** |

*(Machine `PATH` contains `C:\Program Files\Common Files\Oracle\Java\javapath`.)*

---

## 7. Rust Android Target Status

- `rustup target list --installed`:
  - `aarch64-linux-android` (**installed**)
  - `x86_64-pc-windows-gnu` (**installed**)
- `rustc --version`: `rustc 1.98.1 (48a229cea 2026-09-01)`
- `cargo --version`: `cargo 1.98.1 (797e8a9bc 2026-08-05)`

---

## 8. Gradle Compatibility Verification

Running `apps\desktop\src-tauri\gen\android\gradlew.bat --version`:
- Executes **Gradle `9.7.1`** (`Build time: 2026-08-19 14:16:09 UTC`).
- **Actual JVM used by Gradle:** `C:\Program Files\Java\jdk-26.0.2` (`Launcher JVM: 26.0.2`, `Daemon JVM: C:\Program Files\Java\jdk-26.0.2 (no Daemon JVM specified, using current Java home)`).
- Emits Java 26 restricted-native-access warnings on `net.rubygrapefruit.platform.internal.NativeLibraryLoader`:
  `WARNING: A restricted method in java.lang.System has been called`
  `WARNING: Use --enable-native-access=ALL-UNNAMED to avoid a warning for callers in this module`
- **Compatibility Gaps:**
  - `JAVA_HOME` is unset, causing Gradle to launch on **Oracle JDK 26.0.2** instead of JDK 21 LTS (or Android Studio JBR `25.0.4.1`), risking Android Gradle Plugin `8.11.0` / Kotlin `1.9.25` toolchain incompatibilities.
  - Project `gen/android/app/build.gradle.kts` configures `compileSdk = 36` / `targetSdk = 36`, while only `platforms\android-37.0` (not `platforms\android-36`) is currently installed in `Sdk\platforms\`.

---

## 9. Remaining Blockers

1. **JDK / `JAVA_HOME` Blocker:** JDK 21 LTS is not installed; `JAVA_HOME` is unset; Gradle defaults to Oracle JDK `26.0.2`. *(Android Studio's JBR at `C:\Program Files\Android\Android Studio\jbr` is OpenJDK `25.0.4.1`, not JDK 21.)*
2. **`NDK_HOME` & Broken NDK Stub Blocker:** `NDK_HOME` is unset, and incomplete stub `Sdk\ndk\26.1.10909125` remains on disk alongside valid `Sdk\ndk\30.0.16248370`.
3. **`PATH` Blocker (`adb`):** `C:\Users\adity\AppData\Local\Android\Sdk\platform-tools` is not added to `PATH`, so `adb version` fails outside direct path invocation.
4. **SDK Platform `android-36` Gap:** `platforms\android-36` is not installed while `gen/android/app/build.gradle.kts` currently specifies `compileSdk = 36` and `targetSdk = 36` (only `android-37.0` is present).

---

## 10. Phase 7.2A Completion Verdict

**Phase 7.2A Status: INCOMPLETE — 4 Environment/Configuration Gaps Remain Before Phase 7.2B**

While Android Studio, `build-tools 36.0.0`, `platform-tools 37.0.3` (`adb.exe`), `cmdline-tools 24.0`, valid NDK `r30` (`30.0.16248370`), `ANDROID_HOME`/`ANDROID_SDK_ROOT`, and Rust `aarch64-linux-android` are verified present on disk, Phase 7.2A is **not** ready to hand off to Phase 7.2B until:
1. `NDK_HOME` is set to `C:\Users\adity\AppData\Local\Android\Sdk\ndk\30.0.16248370` (and invalid stub `ndk\26.1.10909125` is deleted/cleaned up).
2. `C:\Users\adity\AppData\Local\Android\Sdk\platform-tools` is added to User `PATH` so `adb version` succeeds globally.
3. A compatible JDK (`JDK 21 LTS` recommended; or verified `JAVA_HOME` pointing to JBR `25.0.4.1` if AGP/Gradle compatibility is confirmed) is installed and assigned to `JAVA_HOME` so `gradlew.bat` stops running on Oracle JDK `26.0.2`.
4. `platforms;android-36` is installed via Android Studio SDK Manager (or `compileSdk` alignment decided explicitly in Phase 7.2B).

Waiting for approval before installing or modifying any environment variables or starting Phase 7.2B.
