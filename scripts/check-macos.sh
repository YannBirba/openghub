#!/bin/sh
# Builds the crates that need no Apple SDK for macOS (arm64 + x86_64)
# with cargo-zigbuild. ogh-hid, ogh-agent and ogh-ui need the SDK
# (hidapi: IOKit headers; gpui: Metal shaders via xcrun): a real Mac only.
set -eu
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target/macos}"
for t in aarch64-apple-darwin x86_64-apple-darwin; do
    rustup target add "$t" >/dev/null 2>&1 || true
    cargo zigbuild -q -p ogh-model -p ogh-protocol -p ogh-store --tests --no-run --target "$t" 2>/dev/null \
        || cargo zigbuild -q -p ogh-model -p ogh-protocol -p ogh-store --target "$t"
    cargo zigbuild -q -p ogh-input --lib --target "$t"
    cargo zigbuild -q -p ogh-input --lib --features tray --target "$t"
    echo "macos $t: ok"
done
