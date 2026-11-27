param(
    [Parameter(Mandatory)][int] $AppProcessId,
    [ValidateRange(5, 86400)][int] $Seconds = 600
)
$ErrorActionPreference = 'Stop'
$app = Get-Process -Id $AppProcessId
if ($app.ProcessName -ne 'mytip') { throw 'Select the PID of the mytip desktop process.' }

$clock = [Diagnostics.Stopwatch]::StartNew()
$samples = [Collections.Generic.List[object]]::new()
$previous = @{}
$lastTime = 0.0
$cpuSeconds = 0.0
$cpuInterval = 0.0

while ($clock.Elapsed.TotalSeconds -lt $Seconds) {
    $processes = @(Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "Name LIKE 'mytip%' OR Name LIKE 'msedgewebview2%'")
    $root = $processes | Where-Object { $_.IDProcess -eq $AppProcessId }
    if (-not $root) { throw 'The application exited during sampling.' }
    $tree = @($root)
    $parents = @($AppProcessId)
    while ($parents.Count) {
        $children = @($processes | Where-Object { $parents -contains $_.CreatingProcessID })
        $tree += $children
        $parents = @($children | ForEach-Object IDProcess)
    }
    $time = $clock.Elapsed.TotalSeconds
    $current = @{}
    foreach ($process in $tree) {
        $id = [int]$process.IDProcess
        $ticks = [double]$process.PercentProcessorTime
        if ($previous.ContainsKey($id)) {
            $cpuSeconds += [Math]::Max(0.0, $ticks - $previous[$id]) / 1e7
        }
        $current[$id] = $ticks
    }
    if ($previous.Count) { $cpuInterval += $time - $lastTime }
    $previous = $current
    $lastTime = $time
    $samples.Add([pscustomobject]@{
        Time = $time
        WorkingMiB = ($tree | Measure-Object WorkingSetPrivate -Sum).Sum / 1MB
        CommitMiB = ($tree | Measure-Object PrivateBytes -Sum).Sum / 1MB
    })
    $delay = 1000 - ($clock.Elapsed.TotalSeconds - $time) * 1000
    if ($delay -gt 0) { Start-Sleep -Milliseconds ([int]$delay) }
}
function Median($values) {
    $values = @($values | Sort-Object)
    $middle = [int][Math]::Floor($values.Count / 2)
    if ($values.Count % 2) { return $values[$middle] }
    return ($values[$middle - 1] + $values[$middle]) / 2
}
$stable = @($samples | Where-Object { $_.Time -ge ($lastTime / 2) })
[pscustomobject]@{
    Samples = $samples.Count
    DurationSeconds = [Math]::Round($lastTime, 1)
    PrivateWorkingSetMedianMiB = [Math]::Round((Median $stable.WorkingMiB), 2)
    PrivateWorkingSetPeakMiB = [Math]::Round(($samples | Measure-Object WorkingMiB -Maximum).Maximum, 2)
    PrivateBytesMedianMiB = [Math]::Round((Median $stable.CommitMiB), 2)
    WholeMachineCpuPercent = if ($cpuInterval -gt 0) { [Math]::Round(100 * $cpuSeconds / $cpuInterval / [Environment]::ProcessorCount, 3) }
}
