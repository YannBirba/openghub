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

# Synthetic input (CGEvent): keys typed into TextEdit, read back. macOS
# asks for the Accessibility permission; without it the events are dropped
# (reported, not a failure of the job).
# On the CI's throwaway machine, the Accessibility permission is granted to
# the test program in the system's TCC database (what a user does once in
# System Settings › Privacy & Security › Accessibility).
if [ -n "${CI:-}" ]; then
    # macOS checks the "responsible" process (the app that started the
    # chain), so the test program and every parent process get it.
    clients="$(pwd)/$bin/examples/type_keys /bin/bash /bin/sh /usr/bin/osascript"
    pid=$$
    while [ "$pid" -gt 1 ]; do
        exe=$(ps -o comm= -p "$pid" 2>/dev/null)
        case "$exe" in /*) clients="$clients $exe" ;; esac
        pid=$(ps -o ppid= -p "$pid" 2>/dev/null | tr -d ' ')
        [ -n "$pid" ] || break
    done
    echo "--  process chain: $clients"
    for client in $clients; do
        sudo sqlite3 "/Library/Application Support/com.apple.TCC/TCC.db" \
            "INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, flags, last_modified)
             VALUES ('kTCCServiceAccessibility', '$client', 1, 2, 4, 1, 0, $(date +%s));" 2>>"$out/tcc.log"
    done
    echo "--  Accessibility granted on the CI ($(sudo sqlite3 "/Library/Application Support/com.apple.TCC/TCC.db" "select count(*) from access where service='kTCCServiceAccessibility' and auth_value=2;" 2>/dev/null) entries)"
fi
# TextEdit starts on its Open panel: create an empty document to type into.
osascript -e 'tell application "TextEdit" to make new document' -e 'tell application "TextEdit" to activate' >/dev/null 2>&1
sleep 2
echo "--  front app: $(osascript -e 'tell application "System Events" to get name of first process whose frontmost is true' 2>/dev/null), documents: $(osascript -e 'tell application "TextEdit" to count documents' 2>/dev/null)"
"$bin/examples/type_keys" 2>>"$out/agent.log"; echo "--  type_keys exit $?"
sleep 1
screencapture -x "$out/after-typing.png" 2>/dev/null || true
typed=$(osascript -e 'tell application "TextEdit" to get text of document 1' 2>/dev/null)
case "$typed" in
    *ogh*) ok "keys injected with CGEvent reached TextEdit" ;;
    *) if [ -n "${CI:-}" ] && grep -q "kTCC" "$out/tcc.log" 2>/dev/null; then echo "--  injected keys not received: '$typed'"; else echo "--  injected keys not received (Accessibility permission?): '$typed'"; fi ;;
esac

# Start with the session (LaunchAgent): the setting writes the plist, and
# launchd starts the agent from it as at login.
python3 scripts/containers/ogh_ws.py 9111 SET /configuration '{"autolaunch": true}' >/dev/null
plist="$HOME/Library/LaunchAgents/io.github.yannbirba.openghub.plist"
if [ -f "$plist" ]; then
    ok "LaunchAgent written"
    cp "$plist" "$out/"
    before=$(pgrep -x ogh-agent | wc -l)
    launchctl bootstrap "gui/$(id -u)" "$plist" 2>>"$out/launchctl.log" || launchctl load "$plist" 2>>"$out/launchctl.log"
    sleep 4
    after=$(pgrep -x ogh-agent | wc -l)
    [ "$after" -gt "$before" ] && ok "launchd started the agent from the LaunchAgent" || ko "launchd did not start the agent"
    launchctl bootout "gui/$(id -u)/io.github.yannbirba.openghub" 2>/dev/null || launchctl unload "$plist" 2>/dev/null
else
    ko "LaunchAgent not written"
fi

# UI: opens on the agent above and keeps running.
OGH_AGENT_PORT=9111 "$bin/ogh-ui" >"$out/ui.log" 2>&1 &
ui=$!
sleep 12
if kill -0 "$ui" 2>/dev/null; then ok "UI running after 12 s"; else ko "UI exited: $(tail -5 "$out/ui.log")"; fi
screencapture -x "$out/screen.png" 2>/dev/null && ok "screenshot taken" || echo "--  no screenshot (screen recording not allowed)"

kill "$ui" "$agent" 2>/dev/null

# Package (OpenGHUB-macos-<arch>.tar.gz) and per-user install.
if scripts/package-macos.sh >"$out/package.log" 2>&1 \
    && tar -xzf "dist/OpenGHUB-macos-$(uname -m).tar.gz" -C "$out" \
    && "$out/OpenGHUB-macos/install-macos.sh" >>"$out/package.log" 2>&1 \
    && [ -x "$HOME/Applications/OpenGHUB/ogh-agent" ] && [ -d "$HOME/Applications/OpenGHUB/assets/ghub" ]; then
    ok "package built and installed in ~/Applications/OpenGHUB"
else
    ko "package or install failed: $(tail -3 "$out/package.log")"
fi
cp "$HOME/Library/Application Support/OpenGHUB/ogh-agent.log" "$out/agent-file.log" 2>/dev/null
exit $fail
