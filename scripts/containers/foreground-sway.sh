#!/bin/bash
# Lancé dans le conteneur Sway (test-desktops.sh) : l'agent doit voir passer
# au premier plan un terminal natif, un programme Wine, puis le même sous
# les variables de Proton. Sortie : lignes OK / KO.
set -u
export XDG_RUNTIME_DIR=/tmp/xdg HOME=/tmp/home
mkdir -p -m700 "$XDG_RUNTIME_DIR" "$HOME"
printf 'xwayland enable\n' > /tmp/sway.conf
WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 sway -c /tmp/sway.conf >/tmp/sway.log 2>&1 &
for _ in $(seq 50); do ls "$XDG_RUNTIME_DIR"/sway-ipc.* >/dev/null 2>&1 && break; sleep 0.2; done
export SWAYSOCK=$(ls "$XDG_RUNTIME_DIR"/sway-ipc.* | head -1) WAYLAND_DISPLAY=wayland-1
export DISPLAY=$(swaymsg -t get_outputs >/dev/null; echo :0)
/agent/ogh-agent --port 9111 --memory --no-hardware --no-tray --no-button-remap --no-ghub-import >/tmp/agent.log 2>&1 &
sleep 2
# Applications déclarées : l'agent ne journalise un changement de premier
# plan que si l'exécutable correspond à une application connue.
app() { python3 /t/ogh_ws.py 9111 SET /application "{\"name\": \"$1\", \"userPaths\": [\"$2\"]}" >/dev/null; }
app Foot /usr/bin/foot
app Notepad /tmp/pfx/drive_c/windows/system32/notepad.exe
app ProtonGame /tmp/game/Game.exe
log() { grep -a "foreground application changed" "$HOME/.local/share/OpenGHUB/ogh-agent.log" /tmp/agent.log 2>/dev/null; }
check() { # $1 libellé, $2 motif attendu dans exe=
    for _ in $(seq 40); do log | grep -q -- "$2" && { echo "OK  $1"; return; }; sleep 0.25; done
    echo "KO  $1 (attendu $2)"; log | tail -3
}
foot >/dev/null 2>&1 &
check "Sway : terminal natif" 'exe=Some("/usr/bin/foot")'
# Sans Mono ni Gecko : sinon wineboot attend la fenêtre qui propose de
# les installer.
export WINEPREFIX=/tmp/pfx WINEDEBUG=-all WINEDLLOVERRIDES="mscoree,mshtml="
timeout 90 wineboot -i >/dev/null 2>&1
wine notepad >/dev/null 2>&1 &
check "Sway + Wine (Xwayland) : notepad.exe" 'drive_c/windows/system32/notepad.exe'
kill %3 2>/dev/null; wineserver -k 2>/dev/null; sleep 1
mkdir -p /tmp/compat && ln -sfn /tmp/pfx /tmp/compat/pfx
mkdir -p /tmp/game && cp /tmp/pfx/drive_c/windows/system32/notepad.exe /tmp/game/Game.exe
( unset WINEPREFIX; STEAM_COMPAT_DATA_PATH=/tmp/compat STEAM_COMPAT_INSTALL_PATH=/tmp/game WINEPREFIX=/tmp/compat/pfx wine Z:\\tmp\\game\\Game.exe >/dev/null 2>&1 & )
check "Sway + Proton (variables Steam) : Game.exe" '/tmp/game/Game.exe'
