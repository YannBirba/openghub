# Memory of the UI on a route: starts ogh-ui.exe (window 1300×820), waits,
# prints private working set / working set / private bytes, then closes it
# politely (WM_CLOSE, as the user's X button) and reports the exit.
#   powershell -File ui-mem.ps1 -Exe <ogh-ui.exe> -Start <route> [-Wait 8]
param([string]$Exe, [string]$Start = "", [int]$Wait = 8, [string]$View = "")
$env:OGH_WINDOW_TITLE = "OGH-TEST"
if ($Start) { $env:OGH_START = $Start } else { Remove-Item Env:OGH_START -EA SilentlyContinue }
if ($View) { $env:OGH_START_VIEW = $View } else { Remove-Item Env:OGH_START_VIEW -EA SilentlyContinue }
$p = Start-Process $Exe -PassThru
Start-Sleep $Wait
$c = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess=$($p.Id)"
$p.Refresh()
'ui privWS={0:N1} MB  WS={1:N1} MB  private={2:N1} MB  threads={3}' -f ($c.WorkingSetPrivate / 1MB), ($p.WorkingSet64 / 1MB), ($p.PrivateMemorySize64 / 1MB), $p.Threads.Count
$null = $p.CloseMainWindow()
if ($p.WaitForExit(5000)) { "closed (exit code $($p.ExitCode))" } else { "still running after WM_CLOSE"; Stop-Process -Id $p.Id -Force }
