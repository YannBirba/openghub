# Device states on the home screen (F-HOM-02): with the UI open on the home
# page, restarts the installed agent and captures the window every -EveryMs
# (name_N.png) while the devices come back (INITIALIZING, then ACTIVE).
#   powershell -File ui-agent-replug.ps1 -Exe <ogh-ui.exe> -Agent <ogh-agent.exe> -Out <png>
param([string]$Exe, [string]$Agent, [string]$Out, [int]$Shots = 30, [int]$EveryMs = 100)
$env:OGH_WINDOW_TITLE = "OGH-TEST"
Remove-Item Env:OGH_START -EA SilentlyContinue
Add-Type @"
using System; using System.Runtime.InteropServices;
public class W { [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int hh, bool r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int cx, int cy, uint f);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r); }
"@
Add-Type -AssemblyName System.Drawing
$p = Start-Process $Exe -PassThru
$h = [IntPtr]::Zero
for ($i = 0; $i -lt 40 -and $h -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 200; $p.Refresh(); $h = $p.MainWindowHandle }
[W]::MoveWindow($h, 40, 20, 1300, 820, $true) | Out-Null
[W]::SetWindowPos($h, [IntPtr](-1), 0, 0, 0, 0, 0x0003) | Out-Null
[W]::SetForegroundWindow($h) | Out-Null
Start-Sleep 5
Get-Process ogh-agent -EA SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 300
Start-Process $Agent
$r = New-Object W+RECT; [W]::GetWindowRect($h, [ref]$r) | Out-Null
$clock = [Diagnostics.Stopwatch]::StartNew()
$frames = @()
for ($i = 0; $i -lt $Shots; $i++) {
  $b = New-Object System.Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T)
  [System.Drawing.Graphics]::FromImage($b).CopyFromScreen($r.L, $r.T, 0, 0, $b.Size)
  $frames += $b
  "frame $i at $($clock.ElapsedMilliseconds) ms"
  Start-Sleep -Milliseconds $EveryMs
}
for ($i = 0; $i -lt $Shots; $i++) { $frames[$i].Save(($Out -replace '\.png$', "_$i.png")) }
$null = $p.CloseMainWindow()
if (-not $p.WaitForExit(5000)) { Stop-Process -Id $p.Id -Force }
