#!/usr/bin/env bash
# Idle footprint of the agent (Linux): starts `ogh-agent --sim`, waits for it
# to settle, then samples RSS, CPU time and context switches (= wake-ups)
# from /proc over a window and prints a summary.
#
#   scripts/bench-idle.sh                 # 5 s warm-up, 60 s window
#   WARMUP=2 DURATION=10 scripts/bench-idle.sh
#   OGH_AGENT_BIN=path/to/ogh-agent scripts/bench-idle.sh
#
# Targets (docs/performance.md): RSS <= 15 MB, ~0 % CPU, <= 1 wake-up/s.
set -euo pipefail

cd "$(dirname "$0")/.."
WARMUP=${WARMUP:-5}
DURATION=${DURATION:-60}
BIN=${OGH_AGENT_BIN:-}
if [[ -z "$BIN" ]]; then
    TARGET_DIR=${CARGO_TARGET_DIR:-target}
    cargo build --release -p ogh-agent --quiet
    BIN="$TARGET_DIR/release/ogh-agent"
fi

TMP=$(mktemp -d)
trap 'kill "$PID" 2>/dev/null || true; wait "$PID" 2>/dev/null || true; rm -rf "$TMP"' EXIT

OGH_LOG=${OGH_LOG:-warn} "$BIN" --sim --db "$TMP/settings.db" --port 0 >"$TMP/agent.log" 2>&1 &
PID=$!
sleep "$WARMUP"
if ! kill -0 "$PID" 2>/dev/null; then
    echo "agent exited early:" >&2
    cat "$TMP/agent.log" >&2
    exit 1
fi

TCK=$(getconf CLK_TCK)

cpu_ticks() { awk '{print $14 + $15}' "/proc/$PID/stat"; }
switches() {
    # voluntary + involuntary context switches of every thread
    cat /proc/"$PID"/task/*/status 2>/dev/null |
        awk '/^(voluntary|nonvoluntary)_ctxt_switches/ {s += $2} END {print s + 0}'
}
status_kb() { awk -v k="$1" '$1 == k":" {print $2}' "/proc/$PID/status"; }

T0=$(cpu_ticks); S0=$(switches); RSS0=$(status_kb VmRSS)
sleep "$DURATION"
T1=$(cpu_ticks); S1=$(switches); RSS1=$(status_kb VmRSS); HWM=$(status_kb VmHWM)
THREADS=$(status_kb Threads)

awk -v t0="$T0" -v t1="$T1" -v s0="$S0" -v s1="$S1" -v tck="$TCK" -v d="$DURATION" \
    -v rss0="$RSS0" -v rss1="$RSS1" -v hwm="$HWM" -v th="$THREADS" -v bin="$BIN" 'BEGIN {
    cpu = (t1 - t0) / tck
    printf "ogh-agent idle footprint (%s, %d s window)\n", bin, d
    printf "  RSS          %.1f MB (start %.1f MB, peak %.1f MB)\n", rss1 / 1024, rss0 / 1024, hwm / 1024
    printf "  threads      %d\n", th
    printf "  CPU time     %.3f s  (%.3f %%)\n", cpu, 100 * cpu / d
    printf "  wake-ups     %d context switches  (%.2f /s)\n", s1 - s0, (s1 - s0) / d
}'
