# Open G HUB conformance: read-only request sender for the real G HUB agent.
# Used by tools/record_ghub_corpus.py and `ogh-conformance diff --ghub-via-powershell`.
#
# Input: one request per line, "<msg id>`t<timeout ms>`t<exact JSON text>". Every line is
# checked BEFORE connecting: exactly one "verb" member whose value is GET,
# SUBSCRIBE or UNSUBSCRIBE, otherwise nothing at all is sent.
# Output: "#### ogh-req <id>" before each request, followed by every message
# received until the answer carrying that msgId (or the timeout).
param([string]$RequestsFile, [string]$OutFile, [int]$TimeoutMs = 3000, [string]$Url = "ws://localhost:9010")
$ErrorActionPreference = 'Stop'
$lines = [IO.File]::ReadAllLines($RequestsFile, [Text.Encoding]::UTF8) | Where-Object { $_.Length -gt 0 }
foreach ($l in $lines) {
  $text = ($l -split "`t", 3)[2]
  $verbs = [regex]::Matches($text, '"verb"\s*:\s*"([^"]*)"')
  if ($verbs.Count -ne 1) { throw "refused (verb count): $text" }
  $v = $verbs[0].Groups[1].Value
  if (@('GET', 'SUBSCRIBE', 'UNSUBSCRIBE') -cnotcontains $v) { throw "refused verb ${v}: $text" }
}
$ws = New-Object System.Net.WebSockets.ClientWebSocket
$ws.Options.AddSubProtocol("json")
$ct = [Threading.CancellationToken]::None
if (-not $ws.ConnectAsync([Uri]$Url, $ct).Wait(5000)) { throw "cannot connect to $Url" }
$sw = New-Object IO.StreamWriter($OutFile, $false, (New-Object Text.UTF8Encoding($false)))
$buf = New-Object byte[] 4194304
$script:pending = $null
$script:acc = New-Object IO.MemoryStream
function Receive-One([datetime]$deadline) {
  # One complete text message, or $null once the deadline passes (the
  # pending read is kept for the next call: ClientWebSocket allows one).
  while ($true) {
    if ($null -eq $script:pending) { $script:pending = $ws.ReceiveAsync([ArraySegment[byte]]$buf, $ct) }
    $left = [int](($deadline - (Get-Date)).TotalMilliseconds)
    if ($left -lt 1) { return $null }
    if (-not $script:pending.Wait($left)) { return $null }
    $r = $script:pending.Result
    $script:pending = $null
    if ($r.MessageType -eq 'Close') { throw "agent closed the connection" }
    $script:acc.Write($buf, 0, $r.Count)
    if ($r.EndOfMessage) {
      $t = [Text.Encoding]::UTF8.GetString($script:acc.ToArray())
      $script:acc = New-Object IO.MemoryStream
      return $t
    }
  }
}
$sw.WriteLine("#### ogh-greeting")
$g = Receive-One ((Get-Date).AddMilliseconds(2000))
if ($null -ne $g) { $sw.WriteLine($g) }
$n = 0
foreach ($l in $lines) {
  $parts = $l -split "`t", 3
  $id = $parts[0]; $text = $parts[2]
  $timeout = [int]$parts[1]; if ($timeout -le 0) { $timeout = $TimeoutMs }
  $sw.WriteLine("#### ogh-req $id")
  $b = [Text.Encoding]::UTF8.GetBytes($text)
  if (-not $ws.SendAsync([ArraySegment[byte]]$b, 'Text', $true, $ct).Wait(5000)) { throw "send timeout ($id)" }
  $deadline = (Get-Date).AddMilliseconds($timeout)
  $pattern = '"msgId"\s*:\s*"' + [regex]::Escape($id) + '"'
  while ($true) {
    $m = Receive-One $deadline
    if ($null -eq $m) { break }
    $sw.WriteLine($m)
    if ($m -match $pattern) { break }
  }
  $sw.Flush()
  $n++
  if ($n % 50 -eq 0) { [Console]::Error.WriteLine("sent $n / $($lines.Count)") }
}
$sw.WriteLine("#### ogh-drain")
while ($true) { $m = Receive-One ((Get-Date).AddMilliseconds(1000)); if ($null -eq $m) { break }; $sw.WriteLine($m) }
$sw.Close()
try { $ws.CloseAsync('NormalClosure', 'done', $ct).Wait(2000) | Out-Null } catch {}
"done $n"
