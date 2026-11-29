#!/bin/bash
# Builds the macOS package of this Mac's architecture under dist/:
#   dist/OpenGHUB-macos-arm64.tar.gz    Apple silicon
#   dist/OpenGHUB-macos-x86_64.tar.gz   Intel
# (per-user install by install-macos.sh)
set -euo pipefail
cd "$(dirname "$0")/.."
arch=$(uname -m)
pkg="dist/OpenGHUB-macos-$arch.tar.gz"
cargo build --release -p ogh-agent -p ogh-ui
out=dist/OpenGHUB-macos
rm -rf "$out"
mkdir -p "$out/locales" "$out/assets"
cp target/release/ogh-ui target/release/ogh-agent "$out/"
cp assets/locales/*.json "$out/locales/"
cp -R assets/ghub "$out/assets/"
install -m 0755 packaging/macos/install-macos.sh "$out/"
tar -C dist -czf "$pkg" OpenGHUB-macos
echo "package: $pkg ($(du -h "$pkg" | cut -f1))"
