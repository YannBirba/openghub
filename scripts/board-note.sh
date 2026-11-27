#!/bin/sh
# Adds a line to the live board's journal (scripts/board-live.py).
mkdir -p "$(dirname "$0")/../target"
printf '%s\t%s\n' "$(date +%s)" "$*" >> "$(dirname "$0")/../target/board-activity.log"
