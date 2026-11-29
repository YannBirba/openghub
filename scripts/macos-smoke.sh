#!/bin/bash
# Smoke test of Open G HUB on a real macOS session (the CI's macOS runner):
# the agent (with its menu bar item) must see the frontmost application
# through NSWorkspace, and the UI must open its window and keep running.
# Leaves smoke/ (logs, a screenshot of the screen) for the CI artifact.
set -u
cd "$(dirname "$0")/.."
out=smoke; rm -rf "$out"; mkdir -p "$out"
bin=target/release
fail=0
ok() { echo "OK  $1"; }
ko() { echo "KO  $1"; fail=1; }

"$bin/ogh-agent" --port 9111 --memory --no-hardware --no-button-remap --no-ghub-import >"$out/agent.log" 2>&1 &
agent=$!
for _ in $(seq 50); do nc -z 127.0.0.1 9111 2>/dev/null && break; sleep 0.2; done
kill -0 "$agent" 2>/dev/null && ok "agent started (menu bar item included)" || ko "agent did not start"

# Foreground application (F-PRO-08): TextEdit declared as a game, then opened.
python3 scripts/containers/ogh_ws.py 9111 SET /application \
    '{"name": "TextEdit", "userPaths": ["/System/Applications/TextEdit.app/Contents/MacOS/TextEdit"]}' >/dev/null
open -a TextEdit
found=0
for _ in $(seq 30); do
    if grep -h "foreground application changed" "$out/agent.log" "$HOME/Library/Application Support/OpenGHUB/ogh-agent.log" 2>/dev/null | grep -q "TextEdit"; then found=1; break; fi
    sleep 0.5
done
[ $found = 1 ] && ok "TextEdit seen in the foreground (NSWorkspace)" || ko "foreground application not seen"

# UI: opens on the agent above and keeps running.
OGH_AGENT_PORT=9111 "$bin/ogh-ui" >"$out/ui.log" 2>&1 &
ui=$!
sleep 12
if kill -0 "$ui" 2>/dev/null; then ok "UI running after 12 s"; else ko "UI exited: $(tail -5 "$out/ui.log")"; fi
screencapture -x "$out/screen.png" 2>/dev/null && ok "screenshot taken" || echo "--  no screenshot (screen recording not allowed)"

kill "$ui" "$agent" 2>/dev/null
cp "$HOME/Library/Application Support/OpenGHUB/ogh-agent.log" "$out/agent-file.log" 2>/dev/null
exit $fail
