#!/usr/bin/env bash
# Builds a Windows package of Open G HUB from WSL (or Linux with the mingw
# toolchain) and zips it under dist/.
#
#   scripts/package-windows.sh          release build (default)
#   DEBUG=1 scripts/package-windows.sh  debug build
# Both run on any Windows 10/11: the vendored GPUI backend compiles its
# DirectX shaders at runtime from the source embedded in ogh-ui.exe.
set -euo pipefail
cd "$(dirname "$0")/.."
target=x86_64-pc-windows-gnu
profile=release
flags=(--release)
if [[ "${DEBUG:-0}" == 1 ]]; then profile=debug; flags=(); fi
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

# One-file installer: the same program packed into ogh-setup.exe (per-user
# install, Start menu shortcut, Settings › Apps entry with uninstall).
payload=dist/setup-payload
rm -rf "$payload"
mkdir -p "$payload"
cp -r "$out/ogh-ui.exe" "$out/ogh-agent.exe" "$out/locales" "$out/README.txt" "$payload/"
OGH_SETUP_PAYLOAD="$PWD/$payload" cargo build "${flags[@]}" --target "$target" -p ogh-setup
cp "$CARGO_TARGET_DIR/$target/$profile/ogh-setup.exe" "dist/OpenGHUB-setup.exe"
echo "installer: dist/OpenGHUB-setup.exe ($(du -h dist/OpenGHUB-setup.exe | cut -f1))"
