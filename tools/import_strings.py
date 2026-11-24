#!/usr/bin/env python3
"""Importe les tables de chaînes de G HUB (YAML clé -> texte) en JSON pour Open G HUB.

Usage : python3 tools/import_strings.py <dossier strings/common de G HUB> <assets/locales>
Le nom de l'application est remplacé (G HUB -> Open G HUB). Les clés sont conservées telles
quelles car les données G HUB (profils, cards, applications) référencent ces clés.
"""
import json, os, re, sys

# Any space between the words: G HUB's tables also use non-breaking spaces
# (fr "G\u00a0HUB", ru "Logitech\u00a0G\u00a0HUB"); the space is kept.
_SP = "[ \u00a0\u202f]"
BRAND = [
    (re.compile(rf"LOGITECH({_SP})G({_SP})HUB"), r"OPEN\1G\2HUB"),
    (re.compile(rf"Logitech({_SP})G({_SP})HUB"), r"Open\1G\2HUB"),
    # Inflected forms keep their ending (fi "G HUBin" -> "Open G HUBin");
    # an upper-case ending is upper-case text ("G HUBIN" -> "OPEN G HUBIN").
    (
        re.compile(rf"(?<![A-Za-z])(?<!Open{_SP})(?<!OPEN{_SP})G({_SP})HUB(?=([A-Za-zÀ-ÿ]?))"),
        lambda m: ("OPEN " if m.group(2).isupper() else "Open ") + m.group(0),
    ),
]
OPEN_DUP = re.compile(rf"(Open|OPEN)({_SP})\1 ")

def rebrand(s: str) -> str:
    """Idempotent: already rebranded text is left as is."""
    for rx, rep in BRAND:
        s = rx.sub(rep, s)
    return OPEN_DUP.sub(r"\1\2", s)

def main(src, dst):
    import yaml

    os.makedirs(dst, exist_ok=True)
    total = {}
    for f in sorted(os.listdir(src)):
        if not f.endswith(".yaml"):
            continue
        with open(os.path.join(src, f), encoding="utf-8-sig") as fh:
            data = yaml.safe_load(fh) or {}
        out = {str(k): rebrand(str(v)) for k, v in data.items() if v is not None}
        lang = f[:-5]
        with open(os.path.join(dst, lang + ".json"), "w", encoding="utf-8") as fh:
            json.dump(out, fh, ensure_ascii=False, indent=0, sort_keys=True)
        total[lang] = len(out)
    print(json.dumps(total))

def rebrand_existing(dst):
    """Re-applies the rename to already imported tables (`--rebrand <dir>`)."""
    for f in sorted(os.listdir(dst)):
        if not f.endswith(".json"):
            continue
        path = os.path.join(dst, f)
        with open(path, encoding="utf-8") as fh:
            data = json.load(fh)
        out = {k: rebrand(v) for k, v in data.items()}
        changed = sum(1 for k in data if data[k] != out[k])
        if changed:
            with open(path, "w", encoding="utf-8") as fh:
                json.dump(out, fh, ensure_ascii=False, indent=0, sort_keys=True)
        print(f, changed)

if __name__ == "__main__":
    if sys.argv[1] == "--rebrand":
        rebrand_existing(sys.argv[2])
    else:
        main(sys.argv[1], sys.argv[2])
