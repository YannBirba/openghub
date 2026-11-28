#!/usr/bin/env bash
# Builds the portable Linux release (glibc 2.28+, via cargo-zigbuild when
# zig is installed) and packs:
#   dist/OpenGHUB-linux-x86_64.tar.gz   per-user install (install-linux.sh)
#   dist/open-g-hub-<ver>.x86_64.rpm    system package (cargo-generate-rpm)
set -euo pipefail
cd "$(dirname "$0")/.."
target=x86_64-unknown-linux-gnu
# Built one at a time: together, cargo would give the agent the UI's X11
# features (and a libxcb dependency it does not need).
if command -v zig >/dev/null && command -v cargo-zigbuild >/dev/null; then
    cargo zigbuild --release -p ogh-agent --target "$target.2.28"
    # The UI links the build host's libxkbcommon, made for a newer glibc:
    # only the target system's copy is loaded at run time.
    RUSTFLAGS="-C link-arg=-Wl,--allow-shlib-undefined" \
        cargo zigbuild --release -p ogh-ui --target "$target.2.28"
else
    echo "zig / cargo-zigbuild missing: binaries need this host's glibc" >&2
    cargo build --release -p ogh-agent --target "$target"
    cargo build --release -p ogh-ui --target "$target"
fi
bin=target/$target/release
out=dist/OpenGHUB-linux
rm -rf "$out"
mkdir -p "$out/locales"
cp "$bin/ogh-ui" "$bin/ogh-agent" "$out/"
cp assets/locales/*.json "$out/locales/"
# Device pictures and game posters, found next to the binary (depot.rs).
mkdir -p "$out/assets"
cp -r assets/ghub "$out/assets/"
cp packaging/linux/70-open-g-hub.rules packaging/linux/open-g-hub.desktop \
    packaging/linux/open-g-hub.png "$out/"
install -m 0755 packaging/linux/install-linux.sh "$out/"
tar -C dist -czf dist/OpenGHUB-linux-x86_64.tar.gz OpenGHUB-linux
echo "package: dist/OpenGHUB-linux-x86_64.tar.gz ($(du -h dist/OpenGHUB-linux-x86_64.tar.gz | cut -f1))"
if command -v cargo-generate-rpm >/dev/null; then
    mkdir -p dist/linux-rpm
    sed "s|@BIN@|/usr/bin|" packaging/linux/open-g-hub.desktop > dist/linux-rpm/open-g-hub.desktop
    cargo generate-rpm -p crates/ogh-ui --target "$target" -o dist/
    echo "package: $(ls dist/*.rpm)"
fi
