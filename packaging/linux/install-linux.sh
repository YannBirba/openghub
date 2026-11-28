#!/usr/bin/env bash
# Installs Open G HUB for the current user (no root needed for the program):
#   ~/.local/lib/open-g-hub/        ogh-ui, ogh-agent, locales, assets
#   ~/.local/bin/ogh-ui, ogh-agent  links
#   ~/.local/share/applications/    launcher (also opens openghub:// links)
#   ~/.local/share/icons/           icon
# The udev rule (device access without root) needs root once:
#   ./install-linux.sh --udev     (runs sudo, then reloads udev)
# Uninstall: ./install-linux.sh --uninstall
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
lib="$HOME/.local/lib/open-g-hub"
bin="$HOME/.local/bin"
apps="$HOME/.local/share/applications"
icons="$HOME/.local/share/icons/hicolor/256x256/apps"
rule=/etc/udev/rules.d/70-open-g-hub.rules

case "${1:-}" in
--uninstall)
    pkill -x ogh-agent 2>/dev/null || true
    rm -rf "$lib" "$bin/ogh-ui" "$bin/ogh-agent" "$apps/open-g-hub.desktop" \
        "$icons/open-g-hub.png" "$HOME/.config/autostart/open-g-hub.desktop"
    command -v update-desktop-database >/dev/null && update-desktop-database "$apps" || true
    echo "Open G HUB removed (settings kept in ~/.local/share/OpenGHUB)."
    [[ -f $rule ]] && echo "The udev rule stays: sudo rm $rule"
    exit 0
    ;;
--udev)
    sudo install -m 0644 "$here/70-open-g-hub.rules" "$rule"
    sudo udevadm control --reload-rules
    sudo udevadm trigger --subsystem-match=hidraw --subsystem-match=misc
    echo "udev rule installed: $rule"
    exit 0
    ;;
esac

pkill -x ogh-agent 2>/dev/null || true
mkdir -p "$lib/locales" "$bin" "$apps" "$icons"
install -m 0755 "$here/ogh-ui" "$here/ogh-agent" "$lib/"
cp "$here"/locales/*.json "$lib/locales/"
rm -rf "$lib/assets" && cp -r "$here/assets" "$lib/assets"
ln -sf "$lib/ogh-ui" "$bin/ogh-ui"
ln -sf "$lib/ogh-agent" "$bin/ogh-agent"
sed "s|@BIN@|$lib|" "$here/open-g-hub.desktop" > "$apps/open-g-hub.desktop"
# openghub:// links open Open G HUB (F-DLK-01).
command -v update-desktop-database >/dev/null && update-desktop-database "$apps" || true
command -v xdg-mime >/dev/null && xdg-mime default open-g-hub.desktop x-scheme-handler/openghub || true
install -m 0644 "$here/open-g-hub.png" "$icons/open-g-hub.png"
echo "Installed in $lib"
if [[ ! -f $rule ]]; then
    echo "Device access: run once   $here/install-linux.sh --udev"
fi
