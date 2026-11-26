#!/usr/bin/env python3
"""Génère docs/BOARD.md, le tableau de bord de l'avancement d'Open G HUB.

Sources (rien d'autre n'est à tenir à jour à la main) :
  * docs/features.md   : le catalogue (identifiant, nom, domaine, priorité) ;
  * docs/p0-status.md, docs/p1-status.md : l'état de chaque fonction
    (T testé, P partiel, « hors périmètre ») et sa preuve ;
  * git log : les derniers commits.

Usage : python3 -I scripts/board.py   (depuis la racine du dépôt)
"""
import datetime
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DOCS = os.path.join(ROOT, "docs")

# Ce qui a réellement tourné sur chaque plateforme (mis à jour à la main
# quand une vérification change ; voir docs/linux-install.md).
PLATFORMS = [
    # (élément, Windows, Linux, macOS)
    ("Compilation et tests automatiques", "✅", "✅", "⬜ jamais compilé"),
    ("Paquet / installation", "✅", "✅ (WSL)", "⬜"),
    ("Interface", "✅ vraie machine", "✅ WSLg", "⬜"),
    ("Souris HID++ (G502)", "✅ vraie souris", "🟡 code prêt, jamais sur vrai Linux", "⬜"),
    ("Injection touches / souris", "✅", "🟡 uinput, jamais sur vrai Linux", "🟡 écrite, jamais compilée"),
    ("Webcam (StreamCam)", "✅ vraie caméra", "🟡 V4L2, jamais sur vraie caméra", "⬜"),
    ("Jeu au premier plan", "✅", "🟡 X11 seulement", "⬜"),
    ("Son (couper sortie / micro)", "✅ vrai micro", "🟡 pactl/wpctl, jamais lancé", "⬜"),
    ("Scripts Lua", "✅", "✅ (tests)", "⬜"),
]

DONE, PARTIAL, OUT, TODO = "Testé", "Partiel", "Hors périmètre", "À faire"


def read(name):
    with open(os.path.join(DOCS, name), encoding="utf-8") as f:
        return f.read()


def catalogue():
    """[(id, nom, domaine, priorité)] dans l'ordre du catalogue."""
    out, domain = [], ""
    for line in read("features.md").splitlines():
        h = re.match(r"## \d+\. (.+)", line)
        if h:
            domain = h.group(1).strip()
            continue
        m = re.match(r"\| (F-[A-Z]+-\d+) \| ([^|]+) \|.*\| (P\d) \|\s*$", line)
        if m:
            out.append((m.group(1), m.group(2).strip(), domain, m.group(3)))
    return out


def statuses():
    """{id: (état, preuve)} des fichiers d'état."""
    out = {}
    for name in ("p0-status.md", "p1-status.md"):
        for line in read(name).splitlines():
            m = re.match(r"\| (F-[A-Z]+-\d+) \|[^|]*\| ([^|]+) \| (.*) \|\s*$", line)
            if not m:
                continue
            raw = m.group(2).strip()
            state = {"T": DONE, "P": PARTIAL, "N": TODO}.get(raw, OUT if "hors" in raw.lower() else TODO)
            out[m.group(1)] = (state, m.group(3).strip())
    return out


def remaining(proof):
    """Ce qui reste d'après la preuve (« Non fait… », « Reste… »)."""
    m = re.search(r"(Non faits?|Reste)\s*:?\s*(.+)$", proof)
    return m.group(2).strip().rstrip(".") if m else "voir la preuve dans le fichier d'état"


def bar(pct, width=20):
    full = round(pct / 100 * width)
    return "█" * full + "░" * (width - full)


def score(states):
    """% d'avancement : testé = 1, partiel = ½ ; hors périmètre exclu."""
    counted = [s for s in states if s != OUT]
    if not counted:
        return 100.0
    return 100.0 * sum(1 if s == DONE else 0.5 if s == PARTIAL else 0 for s in counted) / len(counted)


def git(*args):
    try:
        return subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True, check=True).stdout.strip()
    except (OSError, subprocess.CalledProcessError):
        return ""


def main():
    cat = catalogue()
    st = statuses()
    state = {fid: st.get(fid, (TODO, ""))[0] for fid, _, _, _ in cat}
    by_pri = {}
    for fid, _, _, pri in cat:
        by_pri.setdefault(pri, []).append(state[fid])
    allstates = list(state.values())
    count = {k: allstates.count(k) for k in (DONE, PARTIAL, OUT, TODO)}
    total = score(allstates)

    lines = []
    w = lines.append
    w("# Tableau de bord Open G HUB")
    w("")
    w(f"Généré le {datetime.date.today().isoformat()} par `scripts/board.py` — dernier commit : "
      f"`{git('log', '-1', '--format=%h %s')[:90]}`.")
    w("")
    w("## Vue d'ensemble")
    w("")
    w(f"**Catalogue G HUB complet : {total:.0f} %** `{bar(total, 30)}`  ")
    w(f"{len(cat)} fonctions : {count[DONE]} testées, {count[PARTIAL]} partielles, "
      f"{count[OUT]} hors périmètre, {count[TODO]} à faire.")
    w("")
    w("| Priorité | Sens | Avancement | | Testées | Partielles | Hors pér. | À faire |")
    w("|---|---|---|---|---|---|---|---|")
    meaning = {
        "P0": "indispensable pour tes appareils (G502, StreamCam) et les profils",
        "P1": "courant / utile au plus grand nombre",
        "P2": "cloud Logitech, matériel absent ou usage de niche",
    }
    for pri in sorted(by_pri):
        s = by_pri[pri]
        p = score(s)
        w(f"| **{pri}** | {meaning.get(pri, '')} | {p:.0f} % | `{bar(p)}` | {s.count(DONE)} | "
          f"{s.count(PARTIAL)} | {s.count(OUT)} | {s.count(TODO)} |")
    w("")
    w("```mermaid")
    w("pie showData title Fonctions du catalogue")
    for k in (DONE, PARTIAL, OUT, TODO):
        if count[k]:
            w(f'    "{k}" : {count[k]}')
    w("```")
    w("")
    pris = sorted(by_pri)
    w("```mermaid")
    w("xychart-beta")
    w('    title "Avancement par priorité (%)"')
    w("    x-axis [" + ", ".join(f'"{p}"' for p in pris) + "]")
    w('    y-axis "%" 0 --> 100')
    w("    bar [" + ", ".join(f"{score(by_pri[p]):.0f}" for p in pris) + "]")
    w("```")
    w("")

    w("## Par domaine")
    w("")
    w("| Domaine | Fonctions | Avancement | |")
    w("|---|---|---|---|")
    domains = []
    for fid, _, dom, _ in cat:
        if dom not in domains:
            domains.append(dom)
    for dom in domains:
        s = [state[fid] for fid, _, d, _ in cat if d == dom]
        p = score(s)
        w(f"| {dom} | {len(s)} | {p:.0f} % | `{bar(p, 15)}` |")
    w("")

    w("## Plateformes (ce qui a réellement tourné)")
    w("")
    w("| Élément | Windows | Linux | macOS |")
    w("|---|---|---|---|")
    for row in PLATFORMS:
        w("| " + " | ".join(row) + " |")
    w("")
    w("✅ vérifié · 🟡 écrit mais pas vérifié sur vrai matériel · ⬜ pas fait")
    w("")

    w("## Prochaines fonctions (ordre du catalogue)")
    w("")
    nxt = [(fid, name, pri) for fid, name, _, pri in cat if state[fid] == TODO and pri in ("P0", "P1")][:10]
    for fid, name, pri in nxt:
        w(f"- [ ] `{fid}` {name} ({pri})")
    w("")

    w("## Partielles : ce qui reste")
    w("")
    for fid, name, _, pri in cat:
        if state[fid] == PARTIAL:
            w(f"- `{fid}` {name} ({pri}) — {remaining(st[fid][1])}")
    w("")

    w("## Derniers commits")
    w("")
    for c in git("log", "-10", "--format=%h %ad %s", "--date=short").splitlines():
        h, d, msg = c.split(" ", 2)
        w(f"- `{h}` {d} — {msg[:110]}")
    w("")
    w("Détail et preuves : `docs/p0-status.md`, `docs/p1-status.md` ; catalogue : `docs/features.md`.")

    out = os.path.join(DOCS, "BOARD.md")
    with open(out, "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    print(f"{out}: {total:.0f} % ({count[DONE]} T, {count[PARTIAL]} P, {count[OUT]} hors, {count[TODO]} à faire)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
