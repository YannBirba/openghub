#!/usr/bin/env python3
"""Importe les tables de chaînes de G HUB (YAML clé -> texte) en JSON pour Open G HUB.

Usage : python3 tools/import_strings.py <dossier strings/common de G HUB> <assets/locales>
Le nom de l'application est remplacé (G HUB -> Open G HUB). Les clés sont conservées telles
quelles car les données G HUB (profils, cards, applications) référencent ces clés.
"""
import json, os, re, sys
import yaml

BRAND = [
    (re.compile(r"LOGITECH G HUB"), "OPEN G HUB"),
    (re.compile(r"Logitech G HUB"), "Open G HUB"),
    (re.compile(r"(?<![A-Za-z])G HUB(?![A-Za-z])"), "Open G HUB"),
]
OPEN_DUP = re.compile(r"(Open |OPEN )\1")

def rebrand(s: str) -> str:
    for rx, rep in BRAND:
        s = rx.sub(rep, s)
    return OPEN_DUP.sub(r"\1", s)

def main(src, dst):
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

if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
