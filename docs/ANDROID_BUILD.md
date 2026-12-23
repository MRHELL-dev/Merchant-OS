# Merchant OS — Android Build Guide

Android ARM64 (`aarch64-linux-android`) is the primary target platform for Merchant OS.

---

## 1. Environment Requirements

| Component | Verified Requirement |
|---|---|
| **JDK** | Eclipse Temurin JDK 21 LTS (`JAVA_HOME`) |
| **Android SDK** | Platform `android-36`, Build Tools `36.0.0`, `platform-tools` (`adb`), `cmdline-tools` (`ANDROID_HOME` / `ANDROID_SDK_ROOT`) |
| **Android NDK** | `30.0.16248370` (`NDK_HOME`) |
| **Gradle** | Wrapper `8.14.3` (`apps/desktop/src-tauri/gen/android/gradlew.bat`) |
| **Rust Target** | `aarch64-linux-android` (`rustup target add aarch64-linux-android`) |
| **Tauri CLI** | `@tauri-apps/cli` ^2.2.4 |

---

## 2. Environment Variables (Windows)

```powershell
# Example session environment for Android cross-compilation & APK assembly
$winlibs = "C:\Users\adity\AppData\Local\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.UCRT_Microsoft.Winget.Source_8wekyb3d8bbwe\mingw64\bin"
$env:PATH = "$winlibs;$env:PATH"

$llvmBin = "$env:NDK_HOME\toolchains\llvm\prebuilt\windows-x86_64\bin"
$env:CC_aarch64_linux_android = "$llvmBin\aarch64-linux-android24-clang.cmd"
$env:CXX_aarch64_linux_android = "$llvmBin\aarch64-linux-android24-clang++.cmd"
$env:AR_aarch64_linux_android = "$llvmBin\llvm-ar.exe"
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = "$llvmBin\aarch64-linux-android24-clang.cmd"
```

Verify prerequisites:

```powershell
java -version
adb version
rustup target list --installed
apps\desktop\src-tauri\gen\android\gradlew.bat --version
```

---

## 3. Tauri Android Project Structure

```text
apps/desktop/src-tauri/gen/android/
├── app/
│   ├── build.gradle.kts
│   ├── proguard-rules.pro
│   └── src/main/
│       ├── AndroidManifest.xml
│       ├── java/com/merchantos/desktop/MainActivity.kt
│       └── res/
├── buildSrc/
├── gradle/wrapper/
├── build.gradle.kts
├── gradle.properties
├── gradlew / gradlew.bat
└── settings.gradle
```

Build outputs (`.gradle/`, `build/`, `jniLibs/**/*.so`, `*.apk`, `*.aab`) are gitignored and regenerated on build.

---

## 4. Rust Cross-Compile Check & Debug APK Build

```powershell
# 1. Verify Rust Android ARM64 library compiles
cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --lib --target aarch64-linux-android

# 2. Build the frontend + Rust Android shared library + Debug APK
npm --workspace=@merchant-os/desktop run tauri -- android build --debug --target aarch64 --apk --ci
```

### APK Output Location

```text
apps/desktop/src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk
```

---

## 5. Installing & Testing on Device or Emulator

### Connected Device / Running Emulator

```powershell
# Confirm target is online
adb devices -l

# Install or update debug APK
adb install -r apps/desktop/src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk

# Launch Merchant OS
adb shell am start -n com.merchantos.desktop/.MainActivity
```

### Offline Verification on Emulator

```powershell
# Disable emulator network interfaces to verify 100% offline SQLite execution
adb shell svc wifi disable
adb shell svc data disable

# Force-stop and relaunch to test restart persistence
adb shell am force-stop com.merchantos.desktop
adb shell am start -n com.merchantos.desktop/.MainActivity
```

---

## 6. Release Build Considerations

- Debug builds (`--debug`) use standard Android debug signing and are intended for development, emulator testing, and QA.
- A production-ready signed release APK/AAB is **not** configured in this repository; release builds require an external Android keystore (`*.jks` / `*.keystore` — excluded from Git via `.gitignore`) and Play Store / distribution signing configuration.
