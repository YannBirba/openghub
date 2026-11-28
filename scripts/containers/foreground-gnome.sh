#!/bin/bash
# Lancé dans le conteneur GNOME (test-desktops.sh) : l'agent installe son
# extension, GNOME Shell sans écran la charge, puis l'agent doit voir au
# premier plan un terminal natif, un programme Wine et un jeu « Proton ».
set -u
export XDG_RUNTIME_DIR=/tmp/xdg HOME=/tmp/home XDG_CURRENT_DESKTOP=GNOME XDG_SESSION_TYPE=wayland
mkdir -p -m700 "$XDG_RUNTIME_DIR" "$HOME"
# GNOME Shell 51 se connecte au bus système au démarrage.
# Sans systemd dans le conteneur, logind est simulé (python-dbusmock),
# comme dans les tests de GNOME.
mkdir -p /run/dbus && dbus-daemon --system --fork
python3 -m dbusmock --template logind --system >/tmp/logind.log 2>&1 &
sleep 1
exec dbus-run-session -- bash -c '
set -u
/agent/ogh-agent --port 9111 --memory --no-hardware --no-tray --no-button-remap --no-ghub-import >/tmp/agent.log 2>&1 &
for _ in $(seq 40); do [ -f "$HOME/.local/share/gnome-shell/extensions/openghub-focus@openghub/extension.js" ] && break; sleep 0.25; done
echo "extensions activées : $(gsettings get org.gnome.shell enabled-extensions)"
# Sans clavier ni souris, GNOME ne donne le focus à aucune fenêtre : une
# extension de test active chaque nouvelle fenêtre, comme un clic.
d="$HOME/.local/share/gnome-shell/extensions/focus-new@test"; mkdir -p "$d"
v=$(gnome-shell --version | grep -o "[0-9]*" | head -1)
printf "{\"uuid\": \"focus-new@test\", \"name\": \"focus-new\", \"description\": \"test\", \"shell-version\": [\"%s\"]}" "$v" > "$d/metadata.json"
cat > "$d/extension.js" <<"JS"
import GLib from "gi://GLib";
export default class FocusNew {
    enable() {
        this._id = global.display.connect("window-created", (_d, w) => {
            GLib.timeout_add(GLib.PRIORITY_DEFAULT, 300, () => { w.activate(global.get_current_time()); return GLib.SOURCE_REMOVE; });
        });
    }
    disable() { global.display.disconnect(this._id); }
}
JS
gsettings set org.gnome.shell enabled-extensions "['"'"'openghub-focus@openghub'"'"', '"'"'focus-new@test'"'"']"
# Comme à la connexion suivante : GNOME charge l extension, l agent repart.
pkill -x ogh-agent; sleep 1
gnome-shell --headless --wayland --virtual-monitor 1280x720 >/tmp/shell.log 2>&1 &
for _ in $(seq 60); do [ -S "$XDG_RUNTIME_DIR/wayland-0" ] && break; sleep 0.5; done
export WAYLAND_DISPLAY=wayland-0
sleep 4
/agent/ogh-agent --port 9111 --memory --no-hardware --no-tray --no-button-remap --no-ghub-import >>/tmp/agent.log 2>&1 &
sleep 2
gdbus call --session --dest org.gnome.Shell.Extensions --object-path /org/gnome/Shell/Extensions \
    --method org.gnome.Shell.Extensions.GetExtensionInfo openghub-focus@openghub 2>&1 | grep -o "'"'"'state'"'"': <[^>]*>\|'"'"'error'"'"': <[^>]*>" | sed "s/^/extension : /"
app() { python3 /t/ogh_ws.py 9111 SET /application "{\"name\": \"$1\", \"userPaths\": [\"$2\"]}" >/dev/null; }
app Foot /usr/bin/foot
app Notepad /tmp/pfx/drive_c/windows/system32/notepad.exe
app ProtonGame /tmp/game/Game.exe
log() { grep -a "foreground application changed" "$HOME/.local/share/OpenGHUB/ogh-agent.log" /tmp/agent.log 2>/dev/null; }
check() {
    for _ in $(seq 40); do log | grep -q -- "$2" && { echo "OK  $1"; return; }; sleep 0.25; done
    echo "KO  $1 (attendu $2)"; log | tail -2
}
foot >/dev/null 2>&1 &
check "GNOME : terminal natif" "exe=Some(\"/usr/bin/foot\")"
export WINEPREFIX=/tmp/pfx WINEDEBUG=-all WINEDLLOVERRIDES="mscoree,mshtml=" DISPLAY=:0
timeout 90 wineboot -i >/dev/null 2>&1
wine notepad >/dev/null 2>&1 &
check "GNOME + Wine (Xwayland) : notepad.exe" "drive_c/windows/system32/notepad.exe"
wineserver -k 2>/dev/null; sleep 1
mkdir -p /tmp/compat /tmp/game && ln -sfn /tmp/pfx /tmp/compat/pfx
cp /tmp/pfx/drive_c/windows/system32/notepad.exe /tmp/game/Game.exe
STEAM_COMPAT_DATA_PATH=/tmp/compat STEAM_COMPAT_INSTALL_PATH=/tmp/game WINEPREFIX=/tmp/compat/pfx wine "Z:\\tmp\\game\\Game.exe" >/dev/null 2>&1 &
check "GNOME + Proton (variables Steam) : Game.exe" "/tmp/game/Game.exe"
echo "--- agent"; grep -ahi "foreground\|gnome\|focus\|started" /tmp/agent.log "$HOME/.local/share/OpenGHUB/ogh-agent.log" | cut -c1-220 | tail -12
echo "--- shell"; grep -ai "openghub\|JS ERROR" /tmp/shell.log | head -8
'
