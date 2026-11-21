# Stability check: the agent dies while the UI is open. Starts ogh-ui.exe on
# a route, kills ogh-agent after -Wait s, waits -After s, captures the window
# (-Out) and reports whether an agent runs again, then closes the UI (WM_CLOSE).
#   powershell -File ui-agent-restart.ps1 -Exe <ogh-ui.exe> -Start <route> -Out <png>
param([string]$Exe, [string]$Start = "", [string]$Out, [int]$Wait = 6, [int]$After = 10)
$env:OGH_WINDOW_TITLE = "OGH-TEST"
if ($Start) { $env:OGH_START = $Start } else { Remove-Item Env:OGH_START -EA SilentlyContinue }
Add-Type @"
using System; using System.Runtime.InteropServices;
public class R { [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int hh, bool r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r); }
"@
Add-Type -AssemblyName System.Drawing
$p = Start-Process $Exe -PassThru
$h = [IntPtr]::Zero
for ($i = 0; $i -lt 40 -and $h -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 200; $p.Refresh(); $h = $p.MainWindowHandle }
[R]::MoveWindow($h, 40, 20, 1300, 820, $true) | Out-Null
[R]::SetForegroundWindow($h) | Out-Null
Start-Sleep $Wait
$before = @(Get-Process ogh-agent -EA SilentlyContinue)
"agent before: $($before.Count) pid=$($before.Id -join ',')"
$before | Stop-Process -Force
"agent killed at $(Get-Date -Format HH:mm:ss.fff)"
Start-Sleep $After
$now = @(Get-Process ogh-agent -EA SilentlyContinue)
"agent after: $($now.Count) pid=$($now.Id -join ',')"
$p.Refresh(); "ui alive: $(-not $p.HasExited)"
$r = New-Object R+RECT; [R]::GetWindowRect($h, [ref]$r) | Out-Null
$b = New-Object System.Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T)
[System.Drawing.Graphics]::FromImage($b).CopyFromScreen($r.L, $r.T, 0, 0, $b.Size); $b.Save($Out)
$null = $p.CloseMainWindow()
if ($p.WaitForExit(5000)) { "ui closed (exit code $($p.ExitCode))" } else { "ui still running"; Stop-Process -Id $p.Id -Force }
