#!/bin/sh
# Checks the macOS code from Linux, for arm64 and x86_64, without a Mac:
#  - cargo check + clippy (-D warnings, tests included) of the crates with
#    no C code: ogh-model, ogh-protocol, ogh-input (with its tray), whose
#    macOS parts (CGEvent input, foreground app, status item) are checked;
#  - with cargo-zigbuild and zig installed: also builds them (and ogh-store,
#    whose bundled SQLite zig can compile).
# ogh-hid, ogh-agent and ogh-ui need Apple's SDK (hidapi: IOKit headers;
# gpui: Metal shaders via xcrun), which only a Mac (or the CI's macOS
# runner) has.
set -eu
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target/macos}"
for t in aarch64-apple-darwin x86_64-apple-darwin; do
    rustup target add "$t" >/dev/null 2>&1 || true
    cargo clippy -q --target "$t" -p ogh-model -p ogh-protocol -p ogh-input \
        --features ogh-input/tray --all-targets -- -D warnings
    if command -v zig >/dev/null && command -v cargo-zigbuild >/dev/null; then
        cargo zigbuild -q -p ogh-model -p ogh-protocol -p ogh-store --target "$t"
        cargo zigbuild -q -p ogh-input --lib --features tray --target "$t"
    fi
    echo "macos $t: ok"
done
