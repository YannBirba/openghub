#!/usr/bin/env python3
"""Copie les ressources graphiques et la base d'appareils d'une installation G HUB dans assets/ghub.

Usage : python3 tools/import_ghub_assets.py <C:\\ProgramData\\LGHUB\\depots\\<build>> <assets/ghub>
- garde l'arborescence des depots (pipeline://<depot>/<chemin> -> assets/ghub/<depot>/<chemin>) ;
- ignore les fichiers chiffrés (en-tête 21 05 21 20) ;
- copie core_assets (vignettes), core_apps (jaquettes), chaque depot d'appareil (manifest.json avec "devices"),
  et les JSON lisibles de core/data/devices + receivers (base des modèles).
"""
import json, os, shutil, sys

MAGIC = b"\x21\x05\x21\x20"

def encrypted(path):
    with open(path, "rb") as fh:
        return fh.read(4) == MAGIC

def copy_tree(src, dst, stats, only_json=False):
    for root, _, files in os.walk(src):
        for f in files:
            if only_json and not f.endswith(".json"):
                continue
            s = os.path.join(root, f)
            if encrypted(s):
                stats["encrypted"] += 1
                continue
            if only_json:
                try:
                    json.load(open(s, encoding="utf-8-sig"))
                except Exception:
                    stats["unreadable"] += 1
                    continue
            d = os.path.join(dst, os.path.relpath(s, src))
            os.makedirs(os.path.dirname(d), exist_ok=True)
            shutil.copyfile(s, d)
            stats["copied"] += 1
            stats["bytes"] += os.path.getsize(s)

def is_device_depot(path):
    m = os.path.join(path, "manifest.json")
    try:
        return "devices" in json.load(open(m, encoding="utf-8-sig"))
    except Exception:
        return False

def main(src, dst):
    stats = {"copied": 0, "encrypted": 0, "unreadable": 0, "bytes": 0}
    depots = []
    for name in sorted(os.listdir(src)):
        p = os.path.join(src, name)
        if not os.path.isdir(p):
            continue
        if name in ("core_assets", "core_apps") or is_device_depot(p):
            copy_tree(p, os.path.join(dst, name), stats)
            depots.append(name)
    for sub in ("devices", "receivers"):
        copy_tree(os.path.join(src, "core", "data", sub), os.path.join(dst, "core", "data", sub), stats, only_json=True)
    for f in ("devices.json", "receivers.json"):
        s = os.path.join(src, "core", "data", f)
        if os.path.exists(s):
            shutil.copyfile(s, os.path.join(dst, "core", "data", f))
    json.dump({"source_build": os.path.basename(os.path.normpath(src)), "depots": depots, **stats},
              open(os.path.join(dst, "index.json"), "w"), indent=1)
    print(json.dumps({"depots": depots, **stats}))

if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
