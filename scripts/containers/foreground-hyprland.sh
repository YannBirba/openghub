#!/bin/bash
# Lancé dans le conteneur Hyprland (test-desktops.sh) : Hyprland tourne
# imbriqué dans Sway sans écran ; l'agent (IPC de Hyprland, .socket2.sock)
# doit voir au premier plan un terminal natif, un programme Wine et un jeu
# lancé avec les variables de Proton.
set -u
export XDG_RUNTIME_DIR=/tmp/xdg HOME=/tmp/home
mkdir -p -m700 "$XDG_RUNTIME_DIR" "$HOME/.config/hypr"
WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 sway -c /dev/null >/tmp/sway.log 2>&1 &
for _ in $(seq 50); do [ -S "$XDG_RUNTIME_DIR/wayland-1" ] && break; sleep 0.2; done
cat > "$HOME/.config/hypr/hyprland.conf" <<'CONF'
monitor = , 1280x720, auto, 1
misc {
    disable_hyprland_logo = true
    disable_splash_rendering = true
}
ecosystem {
    no_update_news = true
    no_donation_nag = true
}
CONF
# Hyprland comme client Wayland de Sway (backend Wayland d'Aquamarine).
WAYLAND_DISPLAY=wayland-1 LIBGL_ALWAYS_SOFTWARE=1 Hyprland >/tmp/hypr.log 2>&1 &
for _ in $(seq 100); do ls "$XDG_RUNTIME_DIR"/hypr/*/.socket2.sock >/dev/null 2>&1 && break; sleep 0.2; done
sig=$(basename "$(dirname "$(ls "$XDG_RUNTIME_DIR"/hypr/*/.socket2.sock | head -1)")")
export HYPRLAND_INSTANCE_SIGNATURE=$sig
sleep 2
export WAYLAND_DISPLAY=$(hyprctl -j instances 2>/dev/null | python3 -c 'import json,sys; print(json.load(sys.stdin)[0]["wl_socket"])' 2>/dev/null || echo wayland-2)
echo "Hyprland : $(hyprctl version -j 2>/dev/null | python3 -c 'import json,sys; print(json.load(sys.stdin)["tag"])' 2>/dev/null) sur $WAYLAND_DISPLAY"
/agent/ogh-agent --port 9111 --memory --no-hardware --no-tray --no-button-remap --no-ghub-import >/tmp/agent.log 2>&1 &
sleep 2
app() { python3 /t/ogh_ws.py 9111 SET /application "{\"name\": \"$1\", \"userPaths\": [\"$2\"]}" >/dev/null; }
app Foot /usr/bin/foot
app Notepad /tmp/pfx/drive_c/windows/system32/notepad.exe
app ProtonGame /tmp/game/Game.exe
log() { grep -ah "foreground application changed" "$HOME/.local/share/OpenGHUB/ogh-agent.log" /tmp/agent.log 2>/dev/null; }
check() {
    for _ in $(seq 40); do log | grep -q -- "$2" && { echo "OK  $1"; return; }; sleep 0.25; done
    echo "KO  $1 (attendu $2)"; log | tail -2; grep -ahi "foreground\|hypr" /tmp/agent.log "$HOME/.local/share/OpenGHUB/ogh-agent.log" | tail -3
}
foot >/dev/null 2>&1 &
check "Hyprland : terminal natif" 'exe=Some("/usr/bin/foot")'
export WINEPREFIX=/tmp/pfx WINEDEBUG=-all WINEDLLOVERRIDES="mscoree,mshtml=" DISPLAY=$(hyprctl -j instances >/dev/null 2>&1; echo :0)
timeout 120 wineboot -i >/dev/null 2>&1
wine notepad >/dev/null 2>&1 &
check "Hyprland + Wine (Xwayland) : notepad.exe" "drive_c/windows/system32/notepad.exe"
wineserver -k 2>/dev/null; sleep 1
mkdir -p /tmp/compat /tmp/game && ln -sfn /tmp/pfx /tmp/compat/pfx
cp /tmp/pfx/drive_c/windows/system32/notepad.exe /tmp/game/Game.exe
STEAM_COMPAT_DATA_PATH=/tmp/compat STEAM_COMPAT_INSTALL_PATH=/tmp/game WINEPREFIX=/tmp/compat/pfx wine 'Z:\tmp\game\Game.exe' >/dev/null 2>&1 &
check "Hyprland + Proton (variables Steam) : Game.exe" "/tmp/game/Game.exe"
