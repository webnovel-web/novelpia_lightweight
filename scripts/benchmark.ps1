param(
    [string]$Url = "https://novelpia.com",
    [int]$WaitSeconds = 15,
    [int]$MinimizeWaitSeconds = 5
)

$ErrorActionPreference = "Stop"

Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class Win32Helper {
    [DllImport("user32.dll")]
    public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
}
"@

function Get-TreeMetrics([int]$RootPid) {
    $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name, WorkingSetSize, PrivatePageCount, KernelModeTime, UserModeTime
    $set = New-Object System.Collections.Generic.HashSet[int]
    $q = New-Object System.Collections.Generic.Queue[int]
    [void]$set.Add($RootPid)
    $q.Enqueue($RootPid)
    while ($q.Count -gt 0) {
        $curr = $q.Dequeue()
        foreach ($p in $all) {
            if ([int]$p.ParentProcessId -eq $curr -and $set.Add([int]$p.ProcessId)) {
                $q.Enqueue([int]$p.ProcessId)
            }
        }
    }
    $tree = @($all | Where-Object { $set.Contains([int]$_.ProcessId) })
    $privMb = (($tree | Measure-Object -Property PrivatePageCount -Sum).Sum) / 1MB
    $wsMb = (($tree | Measure-Object -Property WorkingSetSize -Sum).Sum) / 1MB
    # KernelModeTime + UserModeTime are in 100-nanosecond units
    $cpuSec = (($tree | ForEach-Object { ([double]$_.KernelModeTime + [double]$_.UserModeTime) } | Measure-Object -Sum).Sum) / 1e7
    return [PSCustomObject]@{
        Count     = $tree.Count
        PrivateMB = [Math]::Round($privMb, 1)
        WorkingMB = [Math]::Round($wsMb, 1)
        CpuSec    = [Math]::Round($cpuSec, 2)
        Pids      = @($tree | ForEach-Object { [int]$_.ProcessId })
    }
}

function Stop-ProcessTree([int]$RootPid) {
    $m = Get-TreeMetrics $RootPid
    foreach ($pidItem in $m.Pids) {
        try { Stop-Process -Id $pidItem -Force -ErrorAction SilentlyContinue } catch {}
    }
    try { Stop-Process -Id $RootPid -Force -ErrorAction SilentlyContinue } catch {}
    Start-Sleep -Seconds 2
}

$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$NvExe = Join-Path $RepoRoot.Path "dist\novelviewer.exe"
$ChromeExe = "C:\Program Files\Google\Chrome\Application\chrome.exe"

if (-not (Test-Path $NvExe)) { throw "Missing $NvExe. Run .\scripts\build-remote.ps1 first." }
if (-not (Test-Path $ChromeExe)) { throw "Missing $ChromeExe." }

$results = @()

# 1. Chrome Web App (isolated profile, same URL & window size)
Write-Host "`n[1/4] Benchmarking Chrome Web App (--app=$Url)..." -ForegroundColor Magenta
$tempChromeProfile = Join-Path $env:TEMP ("nv_bench_chrome_" + [Guid]::NewGuid().ToString("N").Substring(0, 8))
New-Item -ItemType Directory -Force -Path $tempChromeProfile | Out-Null
try {
    $chProc = Start-Process -FilePath $ChromeExe -ArgumentList @(
        "--app=$Url",
        "--user-data-dir=$tempChromeProfile",
        "--window-size=1120,820",
        "--no-first-run",
        "--no-default-browser-check"
    ) -PassThru
    Start-Sleep -Seconds $WaitSeconds
    $chMetrics = Get-TreeMetrics $chProc.Id
    $results += [PSCustomObject]@{
        Target    = "Chrome Web App"
        Procs     = $chMetrics.Count
        PrivateMB = $chMetrics.PrivateMB
        WorkingMB = $chMetrics.WorkingMB
        CpuSec    = $chMetrics.CpuSec
    }
    Stop-ProcessTree $chProc.Id
} finally {
    Remove-Item -Recurse -Force $tempChromeProfile -ErrorAction SilentlyContinue
}

# 2. Novelviewer Default (No GPU, RAM + CPU optimized) + Minimized Suspend
Write-Host "[2/4] Benchmarking Novelviewer (Default: No GPU + Minimized)..." -ForegroundColor Cyan
$nv1 = Start-Process -FilePath $NvExe -ArgumentList @("--debug", "--home", $Url) -PassThru
Start-Sleep -Seconds $WaitSeconds
$nv1Metrics = Get-TreeMetrics $nv1.Id
$results += [PSCustomObject]@{
    Target    = "Novelviewer (Default)"
    Procs     = $nv1Metrics.Count
    PrivateMB = $nv1Metrics.PrivateMB
    WorkingMB = $nv1Metrics.WorkingMB
    CpuSec    = $nv1Metrics.CpuSec
}

# Minimize and measure Suspend + Job-wide WorkingSet trim
$nv1.Refresh()
if ($nv1.MainWindowHandle -ne [IntPtr]::Zero) {
    [void][Win32Helper]::ShowWindow($nv1.MainWindowHandle, 6) # SW_MINIMIZE
    Start-Sleep -Seconds $MinimizeWaitSeconds
    $nvMinMetrics = Get-TreeMetrics $nv1.Id
    $results += [PSCustomObject]@{
        Target    = "Novelviewer (Minimized)"
        Procs     = $nvMinMetrics.Count
        PrivateMB = $nvMinMetrics.PrivateMB
        WorkingMB = $nvMinMetrics.WorkingMB
        CpuSec    = $nvMinMetrics.CpuSec
    }
}
Stop-ProcessTree $nv1.Id

# Capture debug log summary from default run
$debugLogPath = Join-Path $env:LOCALAPPDATA "Novelviewer\debug.log"
$debugSummary = if (Test-Path $debugLogPath) { Get-Content $debugLogPath } else { @() }

# 3. Novelviewer Combined Extreme Mode (Default No GPU + No Images)
Write-Host "[3/4] Benchmarking Novelviewer (No GPU + No Images)..." -ForegroundColor Cyan
$nv2 = Start-Process -FilePath $NvExe -ArgumentList @("--home", "--block-images", $Url) -PassThru
Start-Sleep -Seconds $WaitSeconds
$nv2Metrics = Get-TreeMetrics $nv2.Id
$results += [PSCustomObject]@{
    Target    = "Novelviewer (No Images)"
    Procs     = $nv2Metrics.Count
    PrivateMB = $nv2Metrics.PrivateMB
    WorkingMB = $nv2Metrics.WorkingMB
    CpuSec    = $nv2Metrics.CpuSec
}
Stop-ProcessTree $nv2.Id

# 4. Novelviewer With GPU (--enable-gpu)
Write-Host "[4/4] Benchmarking Novelviewer (With GPU)..." -ForegroundColor Cyan
$nv3 = Start-Process -FilePath $NvExe -ArgumentList @("--home", "--enable-gpu", $Url) -PassThru
Start-Sleep -Seconds $WaitSeconds
$nv3Metrics = Get-TreeMetrics $nv3.Id
$results += [PSCustomObject]@{
    Target    = "Novelviewer (With GPU)"
    Procs     = $nv3Metrics.Count
    PrivateMB = $nv3Metrics.PrivateMB
    WorkingMB = $nv3Metrics.WorkingMB
    CpuSec    = $nv3Metrics.CpuSec
}
Stop-ProcessTree $nv3.Id

Write-Host "`n=== Benchmark Results ($Url, ${WaitSeconds}s settle) ===" -ForegroundColor Green
$chromePriv = ($results | Where-Object { $_.Target -eq "Chrome Web App" }).PrivateMB
$chromeWs   = ($results | Where-Object { $_.Target -eq "Chrome Web App" }).WorkingMB

$results | ForEach-Object {
    $privDiff = if ($chromePriv -gt 0) { [Math]::Round((($_.PrivateMB - $chromePriv) / $chromePriv) * 100, 1) } else { 0 }
    $wsDiff   = if ($chromeWs -gt 0) { [Math]::Round((($_.WorkingMB - $chromeWs) / $chromeWs) * 100, 1) } else { 0 }
    [PSCustomObject]@{
        Target         = $_.Target
        Procs          = $_.Procs
        "Private(MB)"  = $_.PrivateMB
        "vsChrome(%)"  = "$privDiff%"
        "Working(MB)"  = $_.WorkingMB
        "WS_vsChr(%)"  = "$wsDiff%"
        "CPU(s)"       = $_.CpuSec
    }
} | Format-Table -AutoSize

if ($debugSummary.Count -gt 0) {
    Write-Host "`n=== Debug Log (Default Run) ===" -ForegroundColor Yellow
    $debugSummary | Select-Object -First 45 | ForEach-Object { Write-Host "  $_" }
    if ($debugSummary.Count -gt 45) {
        Write-Host ("  ... ({0} total lines in {1})" -f $debugSummary.Count, $debugLogPath)
    }
}
