param(
  [switch]$CheckOnly,
  [string]$DbPath = ""
)

$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $RepoRoot

try {
  Write-Host "=== Merchant OS Development Mode Launcher ===" -ForegroundColor Cyan
  Write-Host "Repository : $RepoRoot"

  # 1. Verify required toolchain executables
  foreach ($cmdName in @("node", "npm.cmd", "cargo", "rustc")) {
    $cmd = Get-Command $cmdName -ErrorAction SilentlyContinue
    if (-not $cmd) {
      throw "Required tool '$cmdName' was not found on PATH."
    }
  }

  $nodeVer = (& node --version).Trim()
  $cargoVer = (& cargo --version).Trim()
  Write-Host "Toolchain  : Node $nodeVer | $cargoVer"

  # 2. Verify dependencies and workspace manifests
  $desktopPkg = Join-Path $RepoRoot "apps\desktop\package.json"
  $tauriConf = Join-Path $RepoRoot "apps\desktop\src-tauri\tauri.conf.json"
  if (-not (Test-Path $desktopPkg) -or -not (Test-Path $tauriConf)) {
    throw "Desktop workspace manifests missing under apps/desktop."
  }

  $tauriBin = Join-Path $RepoRoot "node_modules\.bin\tauri.cmd"
  $desktopTauriBin = Join-Path $RepoRoot "apps\desktop\node_modules\.bin\tauri.cmd"
  if (-not (Test-Path $tauriBin) -and -not (Test-Path $desktopTauriBin)) {
    throw "Tauri CLI not installed in node_modules. Run 'npm.cmd install' from the repository root first."
  }

  # 3. Ensure @merchant-os/shared dist is present and up-to-date
  $sharedDist = Join-Path $RepoRoot "shared\dist\index.js"
  $sharedSrcDir = Join-Path $RepoRoot "shared\src"
  $needsSharedBuild = -not (Test-Path $sharedDist)
  if (-not $needsSharedBuild -and (Test-Path $sharedSrcDir)) {
    $distTime = (Get-Item $sharedDist).LastWriteTimeUtc
    $newerSrc = Get-ChildItem $sharedSrcDir -Recurse -File -Filter "*.ts" |
      Where-Object { $_.LastWriteTimeUtc -gt $distTime } |
      Select-Object -First 1
    if ($newerSrc) {
      $needsSharedBuild = $true
    }
  }

  if ($needsSharedBuild) {
    Write-Host "Building @merchant-os/shared workspace (dist missing or older than src)..." -ForegroundColor Yellow
    if (-not $CheckOnly) {
      & npm.cmd --workspace=@merchant-os/shared run build
      if ($LASTEXITCODE -ne 0) {
        throw "@merchant-os/shared build failed with exit code $LASTEXITCODE."
      }
    }
  }

  # 4. Guard against port 1420 conflict (vite.config.ts strictPort: true)
  $portListeners = Get-NetTCPConnection -LocalPort 1420 -State Listen -ErrorAction SilentlyContinue
  if ($portListeners) {
    $ownerInfo = $portListeners | ForEach-Object {
      $procId = $_.OwningProcess
      $proc = Get-Process -Id $procId -ErrorAction SilentlyContinue
      if ($proc) { "$($proc.ProcessName) (PID $procId)" } else { "PID $procId" }
    } | Select-Object -Unique
    throw "Port 1420 is already in use by: $($ownerInfo -join ', '). Stop the existing dev server before launching Development Mode."
  }

  # 5. Guard against locked debug binary from an already-running dev instance
  $runningDesktop = Get-Process -Name "desktop" -ErrorAction SilentlyContinue
  if ($runningDesktop) {
    foreach ($proc in $runningDesktop) {
      $procPath = ""
      try { $procPath = $proc.Path } catch {}
      if ($procPath -and $procPath -like "*\debug\desktop.exe") {
        throw "A debug Merchant OS instance is already running (PID $($proc.Id) at $procPath). Close it normally before relaunching Development Mode."
      }
      if ($procPath -and $procPath -like "*\release\desktop.exe") {
        Write-Host "Notice     : Standalone release desktop.exe is running (PID $($proc.Id)); dev mode stays isolated." -ForegroundColor Yellow
      }
    }
  }

  # 6. Production SQLite isolation check (never allow dev mode to touch merchant_os.db)
  $appDataDir = Join-Path $env:APPDATA "com.merchantos.desktop"
  $prodDbPath = [System.IO.Path]::GetFullPath((Join-Path $appDataDir "merchant_os.db"))
  $defaultDevDbPath = [System.IO.Path]::GetFullPath((Join-Path $appDataDir "dev_merchant_os.db"))

  if ($DbPath -and $DbPath.Trim().Length -gt 0) {
    $resolvedCustom = [System.IO.Path]::GetFullPath($DbPath.Trim())
    if ($resolvedCustom.Equals($prodDbPath, [System.StringComparison]::OrdinalIgnoreCase)) {
      throw "Refusing to launch Development Mode against production database: $prodDbPath"
    }
    $env:MERCHANT_OS_DB_PATH = $resolvedCustom
    $activeDbPath = $resolvedCustom
  } elseif ($env:MERCHANT_OS_DB_PATH -and $env:MERCHANT_OS_DB_PATH.Trim().Length -gt 0) {
    $resolvedEnv = [System.IO.Path]::GetFullPath($env:MERCHANT_OS_DB_PATH.Trim())
    if ($resolvedEnv.Equals($prodDbPath, [System.StringComparison]::OrdinalIgnoreCase)) {
      throw "MERCHANT_OS_DB_PATH points to production database ($prodDbPath). Clear it or choose a separate dev path."
    }
    $activeDbPath = $resolvedEnv
  } else {
    $activeDbPath = $defaultDevDbPath
  }

  Write-Host "Dev URL    : http://localhost:1420 (Vite HMR)"
  Write-Host "Database   : $activeDbPath"
  Write-Host "Prod DB    : $prodDbPath (protected, untouched)"

  if ($CheckOnly) {
    Write-Host "Preflight  : PASSED (CheckOnly mode; Tauri dev not started)." -ForegroundColor Green
    exit 0
  }

  Write-Host "Starting Tauri Development Mode (Ctrl+C or close window to stop)..." -ForegroundColor Green
  & npm.cmd --workspace=@merchant-os/desktop run tauri -- dev -- --bin desktop
  exit $LASTEXITCODE
}
finally {
  Pop-Location
}
