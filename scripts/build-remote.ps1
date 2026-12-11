param(
    [int]$CargoJobs = 0,
    [switch]$SkipSync,
    [switch]$SkipTest,
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"

$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$ConfigPath = Join-Path $PSScriptRoot "build-env.json"
if (-not (Test-Path $ConfigPath)) {
    throw "Missing scripts\build-env.json. Copy scripts\build-env.example.json to scripts\build-env.json and configure your remote host."
}
$Config = Get-Content -Raw -Path $ConfigPath | ConvertFrom-Json

$RemoteHost = $Config.remoteHost
$RemotePort = [int]$Config.remotePort
$RemotePath = $Config.remotePath
$Jobs = if ($CargoJobs -gt 0) { $CargoJobs } else { [int]$Config.cargoBuildJobs }

Write-Host "=== Novelviewer Remote Cross-Build ===" -ForegroundColor Cyan
Write-Host ("Remote: {0}:{1} ({2}) | Cargo jobs: {3}" -f $RemoteHost, $RemotePort, $RemotePath, $Jobs)

if (-not $SkipSync) {
    Write-Host "`n[1/4] Syncing source files to remote via SSH tar stream..." -ForegroundColor Yellow
    $swSync = [System.Diagnostics.Stopwatch]::StartNew()
    $excludeFlags = ($Config.syncExcludes | ForEach-Object { "--exclude=$_" }) -join " "
    $remoteExtract = "mkdir -p '$RemotePath' && tar --no-same-owner --no-overwrite-dir -m -xf - -C '$RemotePath'"
    $cmdLine = "tar $excludeFlags -cf - -C `"$($RepoRoot.Path)`" . | ssh -o BatchMode=yes -p $RemotePort $RemoteHost `"$remoteExtract`""
    & cmd.exe /d /c $cmdLine
    if ($LASTEXITCODE -ne 0) {
        throw "Source sync failed (exit $LASTEXITCODE)."
    }
    $swSync.Stop()
    Write-Host ("Sync completed in {0:N1}s" -f $swSync.Elapsed.TotalSeconds) -ForegroundColor Green
}

if (-not $SkipTest) {
    Write-Host "`n[2/4] Running remote cargo fmt & unit tests..." -ForegroundColor Yellow
    $swTest = [System.Diagnostics.Stopwatch]::StartNew()
    $remoteTestCmd = "source `"`$HOME/.cargo/env`" && cd '$RemotePath' && cargo fmt -- --check && CARGO_BUILD_JOBS=$Jobs cargo test"
    & ssh -o BatchMode=yes -p $RemotePort $RemoteHost $remoteTestCmd
    if ($LASTEXITCODE -ne 0) {
        throw "Remote cargo test failed (exit $LASTEXITCODE)."
    }
    $swTest.Stop()
    Write-Host ("Unit tests passed in {0:N1}s" -f $swTest.Elapsed.TotalSeconds) -ForegroundColor Green
}

if (-not $SkipBuild) {
    Write-Host "`n[3/4] Cross-compiling Windows release binary (x86_64-pc-windows-gnu)..." -ForegroundColor Yellow
    $swBuild = [System.Diagnostics.Stopwatch]::StartNew()
    $remoteBuildCmd = "source `"`$HOME/.cargo/env`" && cd '$RemotePath' && echo '--- MEM BEFORE ---' && free -m && CARGO_BUILD_JOBS=$Jobs cargo build --release --target x86_64-pc-windows-gnu && echo '--- MEM AFTER ---' && free -m"
    & ssh -o BatchMode=yes -p $RemotePort $RemoteHost $remoteBuildCmd
    if ($LASTEXITCODE -ne 0) {
        throw "Remote Windows cross-build failed (exit $LASTEXITCODE)."
    }
    $swBuild.Stop()
    Write-Host ("Cross-build completed in {0:N1}s" -f $swBuild.Elapsed.TotalSeconds) -ForegroundColor Green

    Write-Host "`n[4/4] Fetching Windows binary to dist\..." -ForegroundColor Yellow
    $distDir = Join-Path $RepoRoot.Path "dist"
    New-Item -ItemType Directory -Force -Path $distDir | Out-Null

    & scp -o BatchMode=yes -P $RemotePort "${RemoteHost}:${RemotePath}/target/x86_64-pc-windows-gnu/release/novelviewer.exe" (Join-Path $distDir "novelviewer.exe")
    if ($LASTEXITCODE -ne 0) {
        throw "Failed to fetch novelviewer.exe."
    }

    # Copy x64 WebView2Loader.dll (avoiding arm64/x86 copies in webview2-com-sys out dir)
    $dllPath = & ssh -o BatchMode=yes -p $RemotePort $RemoteHost "find '$RemotePath/target/x86_64-pc-windows-gnu/release' -path '*/x64/WebView2Loader.dll' | head -n 1"
    if ($dllPath -and $dllPath.Trim() -ne "") {
        $trimmed = $dllPath.Trim()
        & scp -o BatchMode=yes -P $RemotePort "${RemoteHost}:${trimmed}" (Join-Path $distDir "WebView2Loader.dll")
    }

    $exeInfo = Get-Item (Join-Path $distDir "novelviewer.exe")
    Write-Host ("Ready: {0} ({1:N0} KB)" -f $exeInfo.FullName, ($exeInfo.Length / 1KB)) -ForegroundColor Green
}
