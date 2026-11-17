#!/usr/bin/env bash
# Builds a Windows package of Open G HUB from WSL (or Linux with the mingw
# toolchain) and zips it under dist/.
#
#   scripts/package-windows.sh            debug build (works from WSL)
#   RELEASE=1 scripts/package-windows.sh  release build (needs fxc.exe, so
#                                         build on Windows: scripts/build-windows.ps1)
set -euo pipefail
cd "$(dirname "$0")/.."
target=x86_64-pc-windows-gnu
profile=debug
flags=()
if [[ "${RELEASE:-0}" == 1 ]]; then profile=release; flags=(--release); fi
if [[ "$profile" == debug && "${FORCE_DEBUG:-0}" != 1 ]]; then
  echo "A debug build cannot run on another machine: GPUI loads its DirectX shaders" >&2
  echo "from the build machine's path (src/shaders.hlsl). Build on Windows with" >&2
  echo "scripts/build-windows.ps1 instead. FORCE_DEBUG=1 to package it anyway." >&2
  exit 1
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target/win}"
cargo build "${flags[@]}" --target "$target" -p ogh-ui -p ogh-agent

out=dist/OpenGHUB
rm -rf "$out"
mkdir -p "$out/locales"
cp "$CARGO_TARGET_DIR/$target/$profile/ogh-ui.exe" "$CARGO_TARGET_DIR/$target/$profile/ogh-agent.exe" "$out/"
cp assets/locales/*.json "$out/locales/"
cp scripts/install-windows.ps1 "$out/"
cp docs/windows-install.md "$out/README.txt"
(cd dist && rm -f OpenGHUB-windows-$profile.zip && zip -qr OpenGHUB-windows-$profile.zip OpenGHUB)
echo "package: dist/OpenGHUB-windows-$profile.zip ($(du -h dist/OpenGHUB-windows-$profile.zip | cut -f1))"
