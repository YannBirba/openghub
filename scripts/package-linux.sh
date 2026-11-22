#!/usr/bin/env bash
# Builds the Linux release and packs dist/OpenGHUB-linux-x86_64.tar.gz:
# ogh-ui, ogh-agent, locales, launcher, icon, udev rule, install script.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release -p ogh-ui -p ogh-agent
out=dist/OpenGHUB-linux
rm -rf "$out"
mkdir -p "$out/locales"
cp target/release/ogh-ui target/release/ogh-agent "$out/"
cp assets/locales/*.json "$out/locales/"
cp packaging/linux/70-open-g-hub.rules packaging/linux/open-g-hub.desktop \
    packaging/linux/open-g-hub.png "$out/"
install -m 0755 packaging/linux/install-linux.sh "$out/"
tar -C dist -czf dist/OpenGHUB-linux-x86_64.tar.gz OpenGHUB-linux
echo "package: dist/OpenGHUB-linux-x86_64.tar.gz ($(du -h dist/OpenGHUB-linux-x86_64.tar.gz | cut -f1))"
