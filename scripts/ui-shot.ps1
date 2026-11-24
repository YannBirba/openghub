# UI test helper (Windows): starts a separate ogh-ui window on a screen
# (OGH_START route, connected to the running agent), optionally clicks
# window-relative points, and saves a screenshot of the window.
#   powershell -File ui-shot.ps1 -Exe <ogh-ui.exe> -Start <route> -Out <png>
#     [-View 1] [-Clicks "x,y;x,y"] [-Wait 7]
param([string]$Exe, [string]$Start = "", [string]$Out, [string]$View = "", [string]$Clicks = "", [int]$Wait = 7,
      [string]$Keys = "", [string]$After = "", [int]$Height = 820, [int]$SettleMs = -1, [int]$Burst = 1, [int]$BurstMs = 40, [string]$Region = "", [string]$Drag = "", [string]$Wheel = "", [string]$Hover = "")
# -Keys "0x41,0x5A": virtual keys typed after -Clicks; -After: clicks after the keys.
Add-Type @"
using System; using System.Runtime.InteropServices;
public class U {
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint dx, uint dy, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int hh, bool r);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int hh, uint f);
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint f, UIntPtr e);
  public struct RECT { public int L, T, R, B; }
}
"@
$env:OGH_WINDOW_TITLE = "OGH-TEST"
if ($Start) { $env:OGH_START = $Start } else { Remove-Item Env:OGH_START -EA SilentlyContinue }
if ($View) { $env:OGH_START_VIEW = $View } else { Remove-Item Env:OGH_START_VIEW -EA SilentlyContinue }
$p = Start-Process $Exe -PassThru
$h = [IntPtr]::Zero
for ($i = 0; $i -lt 40 -and $h -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 200; $p.Refresh(); $h = $p.MainWindowHandle }
[U]::MoveWindow($h, 40, 20, 1300, $Height, $true) | Out-Null
# Alt tap: Windows then lets this process take the foreground.
[U]::keybd_event(0x12, 0, 0, [UIntPtr]::Zero); [U]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero)
[U]::SetWindowPos($h, [IntPtr](-1), 0, 0, 0, 0, 0x0003) | Out-Null   # HWND_TOPMOST, no move / size
[U]::SetForegroundWindow($h) | Out-Null
Start-Sleep ($Wait - 3)
$r = New-Object U+RECT; [U]::GetWindowRect($h, [ref]$r) | Out-Null
Add-Type -AssemblyName System.Drawing   # loaded before clicking: captures follow clicks closely
$clickList = @($Clicks -split ";" | Where-Object { $_ })
for ($ci = 0; $ci -lt $clickList.Count; $ci++) {
  $xy = $clickList[$ci] -split ","
  [U]::SetCursorPos($r.L + [int]$xy[0], $r.T + [int]$xy[1]) | Out-Null
  Start-Sleep -Milliseconds 150
  [U]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); [U]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
  # -SettleMs: no pause after the last click (animation capture).
  if ($SettleMs -lt 0 -or $ci -lt $clickList.Count - 1 -or $Keys -or $After) { Start-Sleep -Milliseconds 900 }
}
function Click-All($list) {
  foreach ($c in ($list -split ";" | Where-Object { $_ })) {
    $xy = $c -split ","
    [U]::SetCursorPos($r.L + [int]$xy[0], $r.T + [int]$xy[1]) | Out-Null
    Start-Sleep -Milliseconds 150
    [U]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); [U]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 900
  }
}
foreach ($k in ($Keys -split "," | Where-Object { $_ })) {
  $vk = [byte][Convert]::ToInt32($k, 16)
  [U]::keybd_event($vk, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 120
  [U]::keybd_event($vk, 0, 2, [UIntPtr]::Zero); Start-Sleep -Milliseconds 300
}
# -Drag "x1,y1;x2,y2": press at the first point, move there in steps,
# release at the second (drag and drop).
if ($Drag) {
  $pts = $Drag -split ";"
  $a = $pts[0] -split ","; $b = $pts[1] -split ","
  $x1 = [int]$a[0]; $y1 = [int]$a[1]; $x2 = [int]$b[0]; $y2 = [int]$b[1]
  [U]::SetCursorPos($r.L + $x1, $r.T + $y1) | Out-Null
  Start-Sleep -Milliseconds 200
  [U]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
  for ($i = 1; $i -le 30; $i++) {
    [U]::SetCursorPos($r.L + $x1 + [int](($x2 - $x1) * $i / 30), $r.T + $y1 + [int](($y2 - $y1) * $i / 30)) | Out-Null
    Start-Sleep -Milliseconds 15
  }
  Start-Sleep -Milliseconds 150
  [U]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
  Start-Sleep -Milliseconds 900
}
# -Wheel "x,y,n": n wheel notches over x,y (negative scrolls down).
if ($Wheel) {
  $w = $Wheel -split ","
  [U]::SetCursorPos($r.L + [int]$w[0], $r.T + [int]$w[1]) | Out-Null
  Start-Sleep -Milliseconds 150
  $n = [int]$w[2]
  for ($i = 0; $i -lt [math]::Abs($n); $i++) {
    $d = if ($n -lt 0) { [uint32]4294967176 } else { [uint32]120 }   # -120 / +120
    [U]::mouse_event(0x0800, 0, 0, $d, [UIntPtr]::Zero); Start-Sleep -Milliseconds 60
  }
  Start-Sleep -Milliseconds 900
}
Click-All $After
# -Hover "x,y": rest the pointer there (tooltips, hover states).
if ($Hover) {
  $hv = $Hover -split ","
  [U]::SetCursorPos($r.L + [int]$hv[0] - 6, $r.T + [int]$hv[1]) | Out-Null
  Start-Sleep -Milliseconds 100
  [U]::SetCursorPos($r.L + [int]$hv[0], $r.T + [int]$hv[1]) | Out-Null
  Start-Sleep -Milliseconds 1200
}
# -SettleMs N: capture N ms after the last click (to see an animation in
# flight); default: wait for writes and refreshes to settle.
if ($SettleMs -ge 0) { Start-Sleep -Milliseconds $SettleMs }
elseif ($Clicks -or $Keys -or $After -or $Wheel) { Start-Sleep -Milliseconds 2500 }   # let writes and refreshes settle
# -Burst N: N captures every -BurstMs ms (name_0.png …), to see a motion.
$shots = [math]::Max(1, $Burst)
# -Region "x,y,w,h" (window coordinates): smaller captures, faster bursts.
$cx = 0; $cy = 0; $cw = $r.R - $r.L; $ch = $r.B - $r.T
if ($Region) { $q = $Region -split ","; $cx = [int]$q[0]; $cy = [int]$q[1]; $cw = [int]$q[2]; $ch = [int]$q[3] }
$frames = @()
$clock = [Diagnostics.Stopwatch]::StartNew()
for ($fi = 0; $fi -lt $shots; $fi++) {
  $b = New-Object System.Drawing.Bitmap $cw, $ch
  $g = [System.Drawing.Graphics]::FromImage($b); $g.CopyFromScreen($r.L + $cx, $r.T + $cy, 0, 0, $b.Size)
  if ($shots -gt 1) { "frame $fi at $($clock.ElapsedMilliseconds) ms" }
  $frames += $b
  if ($fi -lt $shots - 1) { Start-Sleep -Milliseconds $BurstMs }
}
if ($shots -eq 1) { $frames[0].Save($Out) }
else { for ($fi = 0; $fi -lt $shots; $fi++) { $frames[$fi].Save(($Out -replace '\.png$', "_$fi.png")) } }
Stop-Process -Id $p.Id -Force
