param([Parameter(Mandatory)][int]$AppProcessId)
$ErrorActionPreference = 'Stop'
$processes = @(Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "Name LIKE 'mytip%' OR Name LIKE 'msedgewebview2%'")
$tree = @($processes | Where-Object IDProcess -eq $AppProcessId)
if (!$tree.Count) { throw 'QA application is not running' }
$parents = @($AppProcessId)
while ($parents.Count) {
  $children = @($processes | Where-Object { $parents -contains $_.CreatingProcessID })
  $tree += $children
  $parents = @($children | ForEach-Object IDProcess)
}
$owners = @($tree | ForEach-Object IDProcess)
function Owned($row) {
  return ($row.Name -match '^pid_(\d+)_') -and ($owners -contains [uint32]$Matches[1])
}
$memory = @(Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUProcessMemory | Where-Object { Owned $_ })
$engines = @(Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine | Where-Object { (Owned $_) -and $_.Name.EndsWith('_3D') })
[pscustomobject]@{
  processes = $tree.Count
  privateMiB = [Math]::Round(($tree | Measure-Object PrivateBytes -Sum).Sum / 1MB, 1)
  workingMiB = [Math]::Round(($tree | Measure-Object WorkingSetPrivate -Sum).Sum / 1MB, 1)
  gpuCommittedMiB = [Math]::Round(($memory | Measure-Object TotalCommitted -Sum).Sum / 1MB, 1)
  gpu3dPercent = ($engines | Measure-Object UtilizationPercentage -Maximum).Maximum
} | ConvertTo-Json -Compress
