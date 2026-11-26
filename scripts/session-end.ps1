# Simulates the end of the Windows session for the running agent: sends
# WM_QUERYENDSESSION then WM_ENDSESSION(TRUE) to its hidden session window,
# as Windows does on log off / shutdown (the agent is not stopped).
#   powershell -File session-end.ps1
Add-Type @"
using System; using System.Runtime.InteropServices;
public class S {
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string t);
  [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
}
"@
$h = [S]::FindWindowW("OpenGHubSession", "Open G HUB session")
if ($h -eq [IntPtr]::Zero) { "no session window"; exit 1 }
$q = [S]::SendMessageW($h, 0x0011, [IntPtr]::Zero, [IntPtr]::Zero)   # WM_QUERYENDSESSION
[S]::SendMessageW($h, 0x0016, [IntPtr]1, [IntPtr]::Zero) | Out-Null   # WM_ENDSESSION(TRUE)
"query answered $q, end session sent"
