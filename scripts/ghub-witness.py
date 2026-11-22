#!/usr/bin/env python3
"""Checks that the G HUB settings (the witness) still hold the backed-up
content.

G HUB rewrites settings.db whenever it runs: it reorders `cards` and
refreshes `devices/known` timestamps, so a byte hash changes while the
settings do not. This compares the content instead: same cards by id with
the same values, same everything else except those timestamps.

Both databases are opened read-only (`mode=ro`); nothing is written.

    python3 -I scripts/ghub-witness.py <backup settings.db> <current settings.db>

Exit code 0: same settings; 1: the settings differ (listed).
"""

import json
import sqlite3
import sys


def load(path):
    con = sqlite3.connect(f"file:{path}?mode=ro", uri=True)
    try:
        (blob,) = con.execute("SELECT file FROM data ORDER BY _id DESC LIMIT 1").fetchone()
    finally:
        con.close()
    return json.loads(blob)


def normalize(doc):
    doc = dict(doc)
    cards = doc.pop("cards", {}).get("cards", [])
    known = doc.get("devices/known", {}).get("knownList", [])
    doc["devices/known"] = sorted(
        ({k: v for k, v in d.items() if k != "timestamp"} for d in known),
        key=lambda d: json.dumps(d, sort_keys=True),
    )
    return {c["id"]: c for c in cards}, doc


def main():
    old_cards, old_rest = normalize(load(sys.argv[1]))
    new_cards, new_rest = normalize(load(sys.argv[2]))
    problems = []
    for cid in sorted(set(old_cards) | set(new_cards)):
        if cid not in new_cards:
            problems.append(f"card removed: {cid} {old_cards[cid].get('name')}")
        elif cid not in old_cards:
            problems.append(f"card added: {cid} {new_cards[cid].get('name')}")
        elif old_cards[cid] != new_cards[cid]:
            problems.append(f"card changed: {cid} {old_cards[cid].get('name')}")
    for key in sorted(set(old_rest) | set(new_rest)):
        if old_rest.get(key) != new_rest.get(key):
            problems.append(f"setting changed: {key}")
    if problems:
        print("G HUB settings DIFFER from the backup:")
        print("\n".join(f"  {p}" for p in problems))
        return 1
    print(f"G HUB settings intact: {len(new_cards)} cards, {len(new_rest)} other settings")
    return 0


if __name__ == "__main__":
    sys.exit(main())
