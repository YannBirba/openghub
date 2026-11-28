#!/usr/bin/env bash
# Publishes a release of Open G HUB on GitHub, the feed the agent's updater
# reads (F-UPD-01, crates/ogh-agent/src/updates.rs).
#
#   scripts/release.sh 0.3.0 [--beta] [--notes FILE]   build Linux, create the release
#   scripts/release.sh add 0.3.0 dist/OpenGHUB-setup.exe  add a package (Windows build)
#
# Every package is listed in SHA256SUMS: the updater refuses a package that
# is not, or whose digest differs. The version must be the workspace's
# (Cargo.toml), so the installed agent knows it is up to date afterwards.
# Packages: OpenGHUB-linux-x86_64.tar.gz (scripts/package-linux.sh, here),
# OpenGHUB-setup.exe (scripts/build-windows.ps1 then package step, on Windows).
set -euo pipefail
cd "$(dirname "$0")/.."

sums_add() { # $1 tag, $2.. files: merges their digests into the release's SHA256SUMS
    local tag=$1; shift
    local tmp; tmp=$(mktemp -d)
    gh release download "$tag" -p SHA256SUMS -D "$tmp" 2>/dev/null || touch "$tmp/SHA256SUMS"
    for f in "$@"; do
        local name; name=$(basename "$f")
        grep -v "  $name\$" "$tmp/SHA256SUMS" > "$tmp/s" || true
        (cd "$(dirname "$f")" && sha256sum "$name") >> "$tmp/s"
        mv "$tmp/s" "$tmp/SHA256SUMS"
    done
    gh release upload "$tag" "$@" "$tmp/SHA256SUMS" --clobber
    rm -rf "$tmp"
}

if [[ "${1:-}" == add ]]; then
    tag="v${2:?version}"; shift 2
    sums_add "$tag" "$@"
    exit 0
fi

version="${1:?usage: release.sh VERSION [--beta] [--notes FILE]}"; shift
beta=(); notes=()
while [[ $# -gt 0 ]]; do
    case "$1" in
    --beta) beta=(--prerelease) ;;
    --notes) notes=(--notes-file "$2"); shift ;;
    esac
    shift
done
workspace=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
if [[ "$version" != "$workspace" ]]; then
    echo "version $version is not the workspace's ($workspace): bump Cargo.toml first" >&2
    exit 1
fi
[[ ${#notes[@]} -gt 0 ]] || notes=(--generate-notes)
nice -n 19 scripts/package-linux.sh
gh release create "v$version" --title "Open G HUB $version" "${beta[@]}" "${notes[@]}"
sums_add "v$version" dist/OpenGHUB-linux-x86_64.tar.gz
echo "released v$version (add the Windows package: scripts/release.sh add $version dist/OpenGHUB-setup.exe)"
