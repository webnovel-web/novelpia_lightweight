<#
.SYNOPSIS
    Measures total RAM (Private Memory / Working Set) for Novelviewer + all child WebView2 processes,
    and optionally compares against running Chrome processes.
#>

$allProcs = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name, WorkingSetSize, PrivatePageCount

function Get-DescendantPids([int[]]$rootPids, $procs) {
    $set = New-Object System.Collections.Generic.HashSet[int]
    $queue = New-Object System.Collections.Generic.Queue[int]
    foreach ($p in $rootPids) {
        if ($set.Add($p)) { $queue.Enqueue($p) }
    }
    while ($queue.Count -gt 0) {
        $curr = $queue.Dequeue()
        foreach ($proc in $procs) {
            if ($proc.ParentProcessId -eq $curr -and $set.Add([int]$proc.ProcessId)) {
                $queue.Enqueue([int]$proc.ProcessId)
            }
        }
    }
    return $set
}

$nvRoots = @($allProcs | Where-Object { $_.Name -ieq "novelviewer.exe" } | ForEach-Object { [int]$_.ProcessId })
if ($nvRoots.Count -eq 0) {
    Write-Host "novelviewer.exe is not currently running." -ForegroundColor Yellow
} else {
    $nvPids = Get-DescendantPids $nvRoots $allProcs
    $nvProcs = @($allProcs | Where-Object { $nvPids.Contains([int]$_.ProcessId) })
    $nvWsMb = ($nvProcs | Measure-Object -Property WorkingSetSize -Sum).Sum / 1MB
    $nvPrivMb = ($nvProcs | Measure-Object -Property PrivatePageCount -Sum).Sum / 1MB
    Write-Host "=== Novelviewer Process Tree ===" -ForegroundColor Cyan
    Write-Host ("Processes : {0}" -f $nvProcs.Count)
    Write-Host ("Private   : {0:N1} MB" -f $nvPrivMb)
    Write-Host ("WorkingSet: {0:N1} MB" -f $nvWsMb)
    $nvProcs | ForEach-Object {
        Write-Host ("  - {0,-22} PID={1,-6} Priv={2,6:N1} MB  WS={3,6:N1} MB" -f $_.Name, $_.ProcessId, ($_.PrivatePageCount / 1MB), ($_.WorkingSetSize / 1MB))
    }
}

$chromeProcs = @($allProcs | Where-Object { $_.Name -ieq "chrome.exe" })
if ($chromeProcs.Count -gt 0) {
    $chWsMb = ($chromeProcs | Measure-Object -Property WorkingSetSize -Sum).Sum / 1MB
    $chPrivMb = ($chromeProcs | Measure-Object -Property PrivatePageCount -Sum).Sum / 1MB
    Write-Host "`n=== Chrome (All Running Processes) ===" -ForegroundColor Magenta
    Write-Host ("Processes : {0}" -f $chromeProcs.Count)
    Write-Host ("Private   : {0:N1} MB" -f $chPrivMb)
    Write-Host ("WorkingSet: {0:N1} MB" -f $chWsMb)
}
