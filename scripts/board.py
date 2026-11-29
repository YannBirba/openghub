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
    ("Compilation et tests automatiques", "✅", "✅ Fedora 45 natif : tests OK (les 3 échecs d'environnement corrigés : locale, bus privé pour KWin)", "✅ CI GitHub macOS : tout compile, tests et clippy verts ; job macos-smoke dans une vraie session macOS : agent et icône de barre de menus, TextEdit détecté au premier plan, interface ouverte et stable, LaunchAgent chargé par launchd, paquet installé dans ~/Applications, sur Apple silicon et Intel ; CGEvent bloqué sans autorisation Accessibilité (issue #1)"),
    ("Paquet / installation", "✅ installeur .exe, publié par la CI à chaque tag (release.yml)", "✅ installé pour l'utilisateur (~/.local, sans root), version du jour avec images ; RPM retiré pendant le développement, règle udev posée dans /etc/udev/rules.d", "✅ paquets Apple silicon et Intel publiés par la CI (v0.3.3), install-macos.sh (~/Applications/OpenGHUB), mises à jour ; attestations de provenance"),
    ("Interface", "✅ vraie machine", "✅ vraie machine KDE Wayland : 0,45 s à froid ; le tray ramène la fenêtre ouverte (script KWin) ; GNOME non traité", "⬜"),
    ("Souris HID++ (G502)", "✅ vraie souris", "✅ vraie G502 (hidraw, udev) : DPI et luminosité écrits et relus, 5 profils intégrés lus, G7/G8 appuyés → DPI ± en 8 ms", "⬜"),
    ("Injection touches / souris", "✅", "✅ UinputSynth sur vrai Linux (appareil créé, mouvements envoyés) ; G6/G7/G8 physiques détectés ; macro « Couteau » sur G6 jouée dans le vrai CS2 (0,1 ms) ; clavier virtuel créé d'avance (premier appui perdu corrigé), recréé si une écriture échoue", "🟡 compilée et testée sur la CI macOS (enregistreur), jamais exécutée sur un vrai Mac"),
    ("Webcam (StreamCam)", "✅ vraie caméra", "✅ vraie caméra : 15 contrôles V4L2 lus, aperçu ouvert une fois par visite (rafale EBUSY du fondu corrigée) ; micro coupé par PipeWire expliqué dans l'UI ; couleur (graphite) lue sur la caméra, sans G HUB, vue à l'écran", "⬜"),
    ("Jeu au premier plan", "✅", "✅ KDE Plasma Wayland (script KWin) : bascule vers le profil CS2 (natif) et retour vérifiés ; vu à l'écran : onglet Commandes CS2 ; en conteneur (scripts/containers/test-desktops.sh) : Sway et GNOME 51 → terminal natif, Wine et Proton reconnus (3/3 chacun) ; extension GNOME refusée par GNOME 51 corrigée ; Hyprland : IPC testé contre un faux Hyprland, le vrai ne démarre pas sans GPU Mesa (NVIDIA ici) ; X11 abandonné", "⬜"),
    ("Son (couper sortie / micro)", "✅ vrai micro", "✅ commande de l'agent (pactl set-source-mute toggle) : micro coupé puis rétabli", "⬜"),
    ("Détection des jeux", "✅ (import G HUB + scan)", "✅ au démarrage + bouton : Steam (CS2, Esports Manager 2026), Heroic et Lutris (tests) ; affiches Steam téléchargées ; commandes de jeu sans G HUB : touches enregistrées par le jeu (Source 2 vérifié sur le vrai CS2 : 25 commandes), Source et Unreal (tests), catalogue maison CS2", "⬜"),
    ("Scripts Lua", "✅", "✅ (tests)", "⬜"),
]

DONE, PARTIAL, OUT, TODO = "Testé", "Partiel", "Hors périmètre", "À faire"


def read(name):
    with open(os.path.join(DOCS, name), encoding="utf-8") as f:
        return f.read()


# Domaines que Open G HUB ne reproduira jamais (services Logitech) :
# retirés du tableau de bord et du calcul.
DROPPED = {"Communauté et partage", "Compte Logitech"}


def catalogue():
    """[(id, nom, domaine, priorité)] dans l'ordre du catalogue."""
    out, domain = [], ""
    for line in read("features.md").splitlines():
        h = re.match(r"## \d+\. (.+)", line)
        if h:
            domain = h.group(1).strip()
            continue
        m = re.match(r"\| (F-[A-Z]+-\d+) \| ([^|]+) \|.*\| (P\d) \|\s*$", line)
        if m and domain not in DROPPED:
            out.append((m.group(1), m.group(2).strip(), domain, m.group(3)))
    return out


def statuses():
    """{id: (état, preuve)} des fichiers d'état."""
    out = {}
    for name in ("p0-status.md", "p1-status.md", "p2-status.md"):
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


def esc(t):
    return str(t).replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace('"', "&quot;")


def donut(pct, size=150, stroke=14, label="", color="#19E3C9"):
    """SVG ring showing `pct` %."""
    r = (size - stroke) / 2
    c = 2 * 3.14159265 * r
    dash = c * pct / 100
    return (
        f'<svg width="{size}" height="{size}" viewBox="0 0 {size} {size}" class="ring">'
        f'<circle cx="{size/2}" cy="{size/2}" r="{r}" fill="none" stroke="#1d2330" stroke-width="{stroke}"/>'
        f'<circle cx="{size/2}" cy="{size/2}" r="{r}" fill="none" stroke="{color}" stroke-width="{stroke}" '
        f'stroke-linecap="round" stroke-dasharray="{dash:.1f} {c:.1f}" transform="rotate(-90 {size/2} {size/2})"/>'
        f'<text x="50%" y="48%" text-anchor="middle" class="ring-pct">{pct:.0f}%</text>'
        f'<text x="50%" y="66%" text-anchor="middle" class="ring-label">{esc(label)}</text></svg>'
    )


def stacked(done, partial, out, todo):
    """Horizontal bar: tested / partial / out of scope / to do."""
    total = max(done + partial + out + todo, 1)
    seg = lambda n, cls: f'<span class="seg {cls}" style="width:{100*n/total:.2f}%"></span>' if n else ""
    return f'<div class="stack">{seg(done,"done")}{seg(partial,"partial")}{seg(out,"out")}{seg(todo,"todo")}</div>'


def render_html(total, count, by_pri, meaning, dom_rows, nxt, partial_rows, commits, n_features, running=()):
    run_html = (
        "<table><tr><th>ID</th><th>Fonction</th><th>Qui</th><th>Où en est</th></tr>"
        + "".join("<tr>" + "".join(f"<td>{esc(c)}</td>" for c in r) + "</tr>" for r in running)
        + "</table>"
        if running
        else '<p class="muted">Rien en cours.</p>'
    )
    pri_cards = []
    colors = {"P0": "#19E3C9", "P1": "#5B8CFF", "P2": "#B36BFF"}
    for pri in sorted(by_pri):
        s = by_pri[pri]
        pri_cards.append(
            f'<div class="card pri">{donut(score(s), label=pri, color=colors.get(pri, "#19E3C9"))}'
            f'<div><h3>{pri}</h3><p class="muted">{esc(meaning.get(pri, ""))}</p>'
            f'<p class="nums"><b>{s.count(DONE)}</b> testées · <b>{s.count(PARTIAL)}</b> partielles · '
            f'<b>{s.count(TODO)}</b> à faire</p>{stacked(s.count(DONE), s.count(PARTIAL), s.count(OUT), s.count(TODO))}</div></div>'
        )
    doms = "".join(
        f'<div class="dom"><span class="dname">{esc(d)}</span>'
        f'<span class="dbar"><span style="width:{p:.1f}%"></span></span>'
        f'<span class="dpct">{p:.0f}%</span><span class="dn muted">{dn}/{n}</span></div>'
        for d, n, p, dn, _ in sorted(dom_rows, key=lambda r: -r[2])
    )
    plat_head = "".join(f"<th>{h}</th>" for h in ("Élément", "Windows", "Linux", "macOS"))
    def cell(v):
        cls = "ok" if v.startswith("✅") else "warn" if v.startswith("🟡") else "no"
        return f'<td class="{cls}">{esc(v)}</td>'
    plat_rows = "".join(f"<tr><td>{esc(r[0])}</td>{''.join(cell(v) for v in r[1:])}</tr>" for r in PLATFORMS)
    nxt_html = "".join(f'<li><code>{fid}</code> {esc(name)} <span class="tag">{pri}</span></li>' for fid, name, pri in nxt)
    part_html = "".join(
        f'<li><code>{fid}</code> <b>{esc(name)}</b> <span class="tag">{pri}</span><br><span class="muted">{esc(rest[:220])}</span></li>'
        for fid, name, pri, rest in partial_rows
    )
    com_html = "".join(f'<li><code>{h}</code> <span class="muted">{d}</span> {esc(m[:120])}</li>' for h, d, m in commits)
    now = datetime.datetime.now().strftime("%d/%m/%Y %H:%M")
    return f"""<!doctype html><html lang="fr"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Open G HUB — avancement</title><style>
:root{{--bg:#07090D;--surface:#11151E;--surface2:#171c27;--border:#232a38;--text:#E8ECF3;--muted:#8A93A6;--accent:#19E3C9}}
*{{box-sizing:border-box}}body{{margin:0;background:radial-gradient(1200px 600px at 10% -10%,#0f2a2a 0,transparent 60%),var(--bg);
color:var(--text);font:15px/1.5 "Segoe UI",Inter,system-ui,sans-serif}}
.wrap{{max-width:1180px;margin:0 auto;padding:36px 28px 60px}}
header{{display:flex;align-items:center;gap:18px;margin-bottom:28px}}
.logo{{width:44px;height:44px;border-radius:12px;background:linear-gradient(135deg,#19E3C9,#0b7f74);display:grid;place-items:center;
font-weight:800;color:#06221f}}h1{{margin:0;font-size:26px}}.sub{{color:var(--muted);font-size:13px}}
.grid{{display:grid;gap:18px}}.hero{{grid-template-columns:300px 1fr}}.pris{{grid-template-columns:repeat(3,1fr)}}
.card{{background:linear-gradient(180deg,var(--surface2),var(--surface));border:1px solid var(--border);border-radius:16px;padding:22px}}
.card h2{{margin:0 0 14px;font-size:15px;letter-spacing:.04em;text-transform:uppercase;color:var(--muted)}}
.big{{display:flex;flex-direction:column;align-items:center;justify-content:center;gap:6px}}
.ring-pct{{fill:var(--text);font-size:30px;font-weight:800}}.ring-label{{fill:var(--muted);font-size:12px}}
.legend{{display:flex;flex-wrap:wrap;gap:14px;margin-top:14px;font-size:13px;color:var(--muted)}}
.legend i{{display:inline-block;width:10px;height:10px;border-radius:3px;margin-right:6px;vertical-align:-1px}}
.kpis{{display:grid;grid-template-columns:repeat(4,1fr);gap:12px}}.kpi{{background:var(--bg);border:1px solid var(--border);border-radius:12px;padding:14px}}
.kpi b{{display:block;font-size:28px}}.kpi span{{color:var(--muted);font-size:13px}}
.pri{{display:flex;gap:18px;align-items:center}}.pri h3{{margin:0;font-size:20px}}.nums{{margin:8px 0 10px;font-size:13px;color:var(--muted)}}
.nums b{{color:var(--text)}}.muted{{color:var(--muted)}}p{{margin:4px 0}}
.stack{{display:flex;height:10px;border-radius:6px;overflow:hidden;background:#1d2330}}.seg.done{{background:var(--accent)}}
.seg.partial{{background:#F5B942}}.seg.out{{background:#5b6475}}.seg.todo{{background:#1d2330}}
.dom{{display:grid;grid-template-columns:260px 1fr 48px 56px;align-items:center;gap:12px;padding:6px 0;border-bottom:1px solid #161b25}}
.dname{{font-size:14px}}.dbar{{height:8px;background:#1d2330;border-radius:6px;overflow:hidden}}
.dbar span{{display:block;height:100%;background:linear-gradient(90deg,#0f9e8d,var(--accent));border-radius:6px}}
.dpct{{text-align:right;font-weight:700}}.dn{{font-size:12px;text-align:right}}
table{{width:100%;border-collapse:collapse;font-size:14px}}th,td{{padding:10px;border-bottom:1px solid #161b25;text-align:left}}
th{{color:var(--muted);font-weight:600}}td.ok{{color:#5ef0a0}}td.warn{{color:#F5B942}}td.no{{color:#6b7385}}
ul{{list-style:none;margin:0;padding:0}}li{{padding:8px 0;border-bottom:1px solid #161b25}}
code{{background:#0b0e14;border:1px solid var(--border);border-radius:6px;padding:1px 6px;font-size:12px;color:var(--accent)}}
.tag{{font-size:11px;border:1px solid var(--border);border-radius:20px;padding:1px 8px;color:var(--muted)}}
.two{{grid-template-columns:1fr 1fr}}@media(max-width:900px){{.hero,.pris,.two{{grid-template-columns:1fr}}.dom{{grid-template-columns:1fr 80px 40px}}.dn{{display:none}}}}
footer{{margin-top:28px;color:var(--muted);font-size:12px;text-align:center}}
</style>
<script>/* The live board (scripts/board-live.py) replaces this copy when it runs. */
fetch("http://localhost:8765/ping").then(r=>{{if(r.ok)location.replace("http://localhost:8765/")}}).catch(()=>{{}});</script>
</head><body><div class="wrap">
<header><div class="logo">G</div><div><h1>Open G HUB — avancement</h1>
<div class="sub">Remplacement de Logitech G HUB · mis à jour le {now} · {n_features} fonctions au catalogue</div></div></header>
<div class="grid hero">
<div class="card big">{donut(total, 210, 18, "catalogue complet")}
<div class="legend"><span><i style="background:#19E3C9"></i>testé</span><span><i style="background:#F5B942"></i>partiel</span>
<span><i style="background:#5b6475"></i>hors périmètre</span><span><i style="background:#1d2330;border:1px solid #333"></i>à faire</span></div></div>
<div class="card"><h2>Vue d'ensemble</h2><div class="kpis">
<div class="kpi"><b style="color:#19E3C9">{count[DONE]}</b><span>testées</span></div>
<div class="kpi"><b style="color:#F5B942">{count[PARTIAL]}</b><span>partielles</span></div>
<div class="kpi"><b>{count[OUT]}</b><span>hors périmètre</span></div>
<div class="kpi"><b class="muted">{count[TODO]}</b><span>à faire</span></div></div>
<div style="margin-top:18px">{stacked(count[DONE], count[PARTIAL], count[OUT], count[TODO])}</div>
<p class="muted" style="margin-top:14px">Testé = 1, partiel = ½, hors périmètre exclu du calcul.
P0 : indispensable pour tes appareils · P1 : courant · P2 : cloud Logitech, matériel absent ou niche.</p></div></div>
<div class="card" style="margin-top:18px"><h2>En cours</h2>{run_html}</div>
<div class="grid pris" style="margin-top:18px">{''.join(pri_cards)}</div>
<div class="card" style="margin-top:18px"><h2>Par domaine</h2>{doms}</div>
<div class="card" style="margin-top:18px"><h2>Plateformes — ce qui a réellement tourné</h2>
<table><tr>{plat_head}</tr>{plat_rows}</table>
<p class="muted" style="margin-top:10px">✅ vérifié · 🟡 écrit mais jamais vérifié sur vrai matériel · ⬜ pas fait</p></div>
<div class="grid two" style="margin-top:18px">
<div class="card"><h2>Prochaines fonctions</h2><ul>{nxt_html}</ul></div>
<div class="card"><h2>Derniers commits</h2><ul>{com_html}</ul></div></div>
<div class="card" style="margin-top:18px"><h2>Partielles — ce qui reste</h2><ul>{part_html}</ul></div>
<footer>Généré par scripts/board.py depuis docs/features.md, docs/p0-status.md et docs/p1-status.md.</footer>
</div></body></html>"""


def in_progress():
    """Rows of docs/in-progress.md: (id, name, who, state)."""
    rows = []
    try:
        text = read("in-progress.md")
    except OSError:
        return rows
    for line in text.splitlines():
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if len(cells) == 4 and cells[0].startswith("F-"):
            rows.append(tuple(cells))
    return rows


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

    running = in_progress()
    w("## En cours")
    w("")
    if running:
        w("| ID | Fonction | Qui | Où en est |")
        w("|---|---|---|---|")
        for r in running:
            w("| " + " | ".join(r) + " |")
    else:
        w("Rien en cours.")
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

    dom_rows = []
    for dom in domains:
        ds = [state[fid] for fid, _, d, _ in cat if d == dom]
        dom_rows.append((dom, len(ds), score(ds), ds.count(DONE), ds.count(PARTIAL)))
    partial_rows = [(fid, name, pri, remaining(st[fid][1])) for fid, name, _, pri in cat if state[fid] == PARTIAL]
    commits = [c.split(" ", 2) for c in git("log", "-12", "--format=%h %ad %s", "--date=short").splitlines()]
    html_out = os.path.join(DOCS, "board.html")
    with open(html_out, "w", encoding="utf-8") as f:
        f.write(render_html(total, count, by_pri, meaning, dom_rows, nxt, partial_rows, commits, len(cat), running))

    out = os.path.join(DOCS, "BOARD.md")
    with open(out, "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    publish = os.environ.get("OGH_BOARD_COPY")
    if publish:
        import shutil
        shutil.copyfile(html_out, publish)
    print(f"{out}: {total:.0f} % ({count[DONE]} T, {count[PARTIAL]} P, {count[OUT]} hors, {count[TODO]} à faire)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
