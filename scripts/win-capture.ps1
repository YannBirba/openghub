# Captures the first top-level window whose title contains -Title (for
# example a WSLg window of the Linux UI) into -Out.
#   powershell -File win-capture.ps1 -Title OGH-LINUX -Out <png>
param([string]$Title, [string]$Out)
Add-Type @"
using System; using System.Text; using System.Runtime.InteropServices;
public class WC {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
}
"@
Add-Type -AssemblyName System.Drawing
$found = [IntPtr]::Zero
$cb = [WC+EnumProc]{ param($h, $l)
  if ([WC]::IsWindowVisible($h)) {
    $sb = New-Object System.Text.StringBuilder 256
    [void][WC]::GetWindowText($h, $sb, 256)
    if ($sb.ToString() -like "*$Title*") { $script:found = $h; return $false }
  }
  return $true }
[void][WC]::EnumWindows($cb, [IntPtr]::Zero)
if ($found -eq [IntPtr]::Zero) { "window '$Title' not found"; exit 1 }
[void][WC]::SetForegroundWindow($found)
Start-Sleep -Milliseconds 500
$r = New-Object WC+RECT; [void][WC]::GetWindowRect($found, [ref]$r)
$b = New-Object System.Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T)
[System.Drawing.Graphics]::FromImage($b).CopyFromScreen($r.L, $r.T, 0, 0, $b.Size)
$b.Save($Out)
"captured $($r.R - $r.L)x$($r.B - $r.T)"
