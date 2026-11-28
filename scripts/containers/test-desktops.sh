#!/bin/bash
# Vérifie la détection du jeu au premier plan sur d'autres bureaux que celui
# de l'utilisateur, dans des conteneurs podman jetables (rien ne s'affiche,
# priorité basse). Aucun dossier de l'hôte n'est monté : l'agent et les
# scripts sont copiés dans l'image (pas de réétiquetage SELinux).
#   scripts/containers/test-desktops.sh [sway ...]
set -eu
cd "$(dirname "$0")/../.."
[ -x target/release/ogh-agent ] || nice -n 19 cargo build -q --release -p ogh-agent
ctx=$(mktemp -d)
trap 'rm -rf "$ctx"' EXIT
cp target/release/ogh-agent scripts/containers/*.sh scripts/containers/ogh_ws.py "$ctx/"
for desk in "${@:-sway}"; do
    nice -n 19 podman build -q -t "ogh-test-$desk" -f "scripts/containers/Containerfile.$desk" scripts/containers >/dev/null
    printf 'FROM ogh-test-%s\nCOPY ogh-agent /agent/ogh-agent\nCOPY *.sh ogh_ws.py /t/\n' "$desk" > "$ctx/Containerfile"
    nice -n 19 podman build -q -t "ogh-test-$desk-run" "$ctx" >/dev/null
    echo "== $desk"
    # Hyprland a besoin du nœud de rendu du GPU (voir Containerfile.hyprland).
    gpu=()
    [ "$desk" = hyprland ] && [ -e /dev/dri/renderD128 ] && gpu=(--device /dev/dri/renderD128 --group-add keep-groups)
    timeout 300 nice -n 19 podman run --rm "${gpu[@]}" "ogh-test-$desk-run" timeout 280 "/t/foreground-$desk.sh"
done
