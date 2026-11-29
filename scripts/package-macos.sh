#!/bin/bash
# Builds the macOS package (Apple silicon) under dist/:
#   dist/OpenGHUB-macos-arm64.tar.gz   per-user install (install-macos.sh)
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release -p ogh-agent -p ogh-ui
out=dist/OpenGHUB-macos
rm -rf "$out"
mkdir -p "$out/locales" "$out/assets"
cp target/release/ogh-ui target/release/ogh-agent "$out/"
cp assets/locales/*.json "$out/locales/"
cp -R assets/ghub "$out/assets/"
install -m 0755 packaging/macos/install-macos.sh "$out/"
tar -C dist -czf dist/OpenGHUB-macos-arm64.tar.gz OpenGHUB-macos
echo "package: dist/OpenGHUB-macos-arm64.tar.gz ($(du -h dist/OpenGHUB-macos-arm64.tar.gz | cut -f1))"
