#!/usr/bin/env bash
# Mode dev : recompile et relance Open G HUB à chaque modification (UI, crates, assets).
# Usage : ./scripts/dev.sh   (Ctrl+C pour arrêter)
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target/ui}"
export RUST_LOG="${RUST_LOG:-info}"
# Sous WSL il n'y a pas de matériel : démo (G502 simulée) par défaut. OGH_DEMO=0 pour le vrai agent.
export OGH_DEMO="${OGH_DEMO:-1}"
# On ne surveille que ce dont l'UI dépend (src), pas les tests ni les autres crates en chantier.
exec cargo watch -q -c -d 1.5 \
  -w crates/ogh-ui -w crates/ogh-model/src -w crates/ogh-protocol/src -w assets -w Cargo.toml \
  -i '*.md' \
  -x 'run -p ogh-ui'
