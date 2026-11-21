# Endurance: opens the UI on a route and closes it (WM_CLOSE) -Count times;
# after each cycle prints the UI's exit code and the agent's private working
# set, handles and threads (a leak shows as a steady climb).
#   powershell -File ui-cycles.ps1 -Exe <ogh-ui.exe> [-Count 20] [-Wait 4]
param([string]$Exe, [string]$Start = "device/dev00000000/assignments", [int]$Count = 20, [int]$Wait = 4)
$env:OGH_WINDOW_TITLE = "OGH-TEST"
$env:OGH_START = $Start
for ($i = 1; $i -le $Count; $i++) {
  $p = Start-Process $Exe -PassThru
  Start-Sleep $Wait
  $null = $p.CloseMainWindow()
  $exit = if ($p.WaitForExit(5000)) { $p.ExitCode } else { Stop-Process -Id $p.Id -Force; "killed" }
  $a = Get-Process ogh-agent -EA SilentlyContinue | Select-Object -First 1
  $c = if ($a) { Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess=$($a.Id)" }
  if ($a) {
    '{0,2}: ui exit={1}  agent pid={2} privWS={3:N2} MB private={4:N1} MB handles={5} threads={6}' -f `
      $i, $exit, $a.Id, ($c.WorkingSetPrivate / 1MB), ($a.PrivateMemorySize64 / 1MB), $a.HandleCount, $a.Threads.Count
  } else { '{0,2}: ui exit={1}  agent missing' -f $i, $exit }
}
