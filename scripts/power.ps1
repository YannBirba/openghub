# Simulates sleep then resume for the running agent: WM_POWERBROADCAST
# PBT_APMSUSPEND then PBT_APMRESUMEAUTOMATIC to its hidden session window.
Add-Type @"
using System; using System.Runtime.InteropServices;
public class P {
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string t);
  [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
}
"@
$h = [P]::FindWindowW("OpenGHubSession", "Open G HUB session")
if ($h -eq [IntPtr]::Zero) { "no session window"; exit 1 }
[P]::SendMessageW($h, 0x0218, [IntPtr]4, [IntPtr]::Zero) | Out-Null     # PBT_APMSUSPEND
Start-Sleep 1
[P]::SendMessageW($h, 0x0218, [IntPtr]0x12, [IntPtr]::Zero) | Out-Null  # PBT_APMRESUMEAUTOMATIC
"suspend + resume sent"
