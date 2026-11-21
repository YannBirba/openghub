# Which modules the UI's threads start in (thread pool, DirectX driver,
# DirectWrite…): starts ogh-ui.exe on a route, waits, groups its threads by
# the module holding their real Win32 start address (NtQueryInformationThread,
# ThreadQuerySetWin32StartAddress), then closes it (WM_CLOSE).
#   powershell -File ui-threads.ps1 -Exe <ogh-ui.exe> -Start <route> [-Wait 8]
param([string]$Exe, [string]$Start = "", [int]$Wait = 8)
Add-Type @"
using System; using System.Runtime.InteropServices;
public class TS {
  [DllImport("kernel32.dll")] public static extern IntPtr OpenThread(int access, bool inherit, int id);
  [DllImport("kernel32.dll")] public static extern bool CloseHandle(IntPtr h);
  [DllImport("ntdll.dll")] public static extern int NtQueryInformationThread(IntPtr h, int cls, out IntPtr info, int len, IntPtr ret);
  public static long Start(int tid) {
    IntPtr h = OpenThread(0x0040, false, tid); // THREAD_QUERY_INFORMATION
    if (h == IntPtr.Zero) return 0;
    IntPtr a; int st = NtQueryInformationThread(h, 9, out a, IntPtr.Size, IntPtr.Zero);
    CloseHandle(h);
    return st == 0 ? a.ToInt64() : 0;
  }
}
"@
$env:OGH_WINDOW_TITLE = "OGH-TEST"
if ($Start) { $env:OGH_START = $Start } else { Remove-Item Env:OGH_START -EA SilentlyContinue }
$p = Start-Process $Exe -PassThru
Start-Sleep $Wait
$p.Refresh()
$mods = $p.Modules | ForEach-Object {
  [pscustomobject]@{ Name = $_.ModuleName; Base = [int64]$_.BaseAddress; End = [int64]$_.BaseAddress + $_.ModuleMemorySize }
}
$p.Threads | ForEach-Object {
  $a = [TS]::Start($_.Id)
  $m = $mods | Where-Object { $a -ge $_.Base -and $a -lt $_.End } | Select-Object -First 1
  if ($m) { '{0}+0x{1:x}' -f $m.Name, ($a - $m.Base) } else { '?' }
} | Group-Object | Sort-Object Count -Descending | ForEach-Object { '{0,3} {1}' -f $_.Count, $_.Name }
"total: $($p.Threads.Count)"
$null = $p.CloseMainWindow()
if (-not $p.WaitForExit(5000)) { Stop-Process -Id $p.Id -Force }
