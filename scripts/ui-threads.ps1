# Which modules the UI's threads start in (thread pool, DirectX driver,
# DirectWrite…): starts ogh-ui.exe on a route, waits, groups its threads by
# the module containing their start address, then closes it (WM_CLOSE).
#   powershell -File ui-threads.ps1 -Exe <ogh-ui.exe> -Start <route> [-Wait 8]
param([string]$Exe, [string]$Start = "", [int]$Wait = 8)
$env:OGH_WINDOW_TITLE = "OGH-TEST"
if ($Start) { $env:OGH_START = $Start } else { Remove-Item Env:OGH_START -EA SilentlyContinue }
$p = Start-Process $Exe -PassThru
Start-Sleep $Wait
$p.Refresh()
$mods = $p.Modules | ForEach-Object {
  [pscustomobject]@{ Name = $_.ModuleName; Base = [int64]$_.BaseAddress; End = [int64]$_.BaseAddress + $_.ModuleMemorySize }
}
$p.Threads | ForEach-Object {
  $a = [int64]$_.StartAddress
  $m = $mods | Where-Object { $a -ge $_.Base -and $a -lt $_.End } | Select-Object -First 1
  if ($m) { $m.Name } else { "?" }
} | Group-Object | Sort-Object Count -Descending | ForEach-Object { '{0,3} {1}' -f $_.Count, $_.Name }
"total: $($p.Threads.Count)"
$null = $p.CloseMainWindow()
if (-not $p.WaitForExit(5000)) { Stop-Process -Id $p.Id -Force }
