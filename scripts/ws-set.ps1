# Sends one request to the local agent: ws-set.ps1 -Delay <s> -Verb SET -Path /profile/active -Body '{"id":"..."}'
param([int]$Delay = 0, [string]$Verb = "SET", [string]$Path, [string]$Body = "{}")
Start-Sleep $Delay
$ws = New-Object System.Net.WebSockets.ClientWebSocket
$ws.Options.AddSubProtocol("json")
$ws.ConnectAsync([Uri]"ws://127.0.0.1:9110", [Threading.CancellationToken]::None).Wait()
$msg = '{"msg_id":"x1","verb":"' + $Verb + '","path":"' + $Path + '","payload":' + $Body + '}'
$bytes = [Text.Encoding]::UTF8.GetBytes($msg)
$ws.SendAsync([ArraySegment[byte]]$bytes, 'Text', $true, [Threading.CancellationToken]::None).Wait()
$buf = New-Object byte[] 65536
for ($i = 0; $i -lt 10; $i++) {
  $r = $ws.ReceiveAsync([ArraySegment[byte]]$buf, [Threading.CancellationToken]::None).Result
  $text = [Text.Encoding]::UTF8.GetString($buf, 0, $r.Count)
  if ($text -match '"msgId":"x1"') { $text.Substring(0, [Math]::Min(300, $text.Length)); break }
}
