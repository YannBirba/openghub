#!/usr/bin/env bash
# Mode dev : recompile et relance Open G HUB à chaque modification (UI, crates, assets).
# Usage : ./scripts/dev.sh   (Ctrl+C pour arrêter)
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target/ui}"
export RUST_LOG="${RUST_LOG:-info}"
exec cargo watch -q -c \
  -w crates -w assets -w Cargo.toml \
  -i '*.md' -i 'crates/*/tests/**' \
  -x 'run -p ogh-ui'
