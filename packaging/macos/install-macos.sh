#!/bin/bash
# Installs Open G HUB for the current user (no administrator rights):
#   ~/Applications/OpenGHUB/   ogh-ui, ogh-agent, locales, assets
# The agent starts at login once "Start with the session" is on (Settings),
# through ~/Library/LaunchAgents/io.github.yannbirba.openghub.plist.
# Uninstall: ./install-macos.sh --uninstall
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
lib="$HOME/Applications/OpenGHUB"
plist="$HOME/Library/LaunchAgents/io.github.yannbirba.openghub.plist"

if [[ "${1:-}" == --uninstall ]]; then
    launchctl bootout "gui/$(id -u)/io.github.yannbirba.openghub" 2>/dev/null || true
    pkill -x ogh-agent 2>/dev/null || true
    rm -rf "$lib" "$plist"
    echo "Open G HUB removed (settings kept in ~/Library/Application Support/OpenGHUB)."
    exit 0
fi

pkill -x ogh-agent 2>/dev/null || true
mkdir -p "$lib/locales"
install -m 0755 "$here/ogh-ui" "$here/ogh-agent" "$lib/"
cp "$here"/locales/*.json "$lib/locales/"
rm -rf "$lib/assets" && cp -R "$here/assets" "$lib/assets"
# Not notarized by Apple: files downloaded by a browser carry the quarantine
# flag, and Gatekeeper would refuse to start them.
xattr -dr com.apple.quarantine "$lib" 2>/dev/null || true
echo "Installed in $lib"
echo "Start: $lib/ogh-ui"
