#!/usr/bin/env python3
"""Linux check of an installed Open G HUB (agent running on 127.0.0.1:9110).

Reads only what belongs to the app: its devices through the agent API, its
processes, its D-Bus names, its logs and its installed files. Nothing is
changed unless --write is given (DPI and lighting brightness are then
written, read back and restored).

    python3 -I scripts/linux-check.py [--write] [--port 9110]

Each line is OK / KO / -- (not applicable) with what was seen; the exit
code is the number of KO lines. Needs python3-websockets.
"""
import argparse
import asyncio
import glob
import json
import os
import re
import subprocess
import sys
import time

try:
    import websockets
except ImportError:
    sys.exit("python3-websockets missing (dnf install python3-websockets)")

RESULTS = []


def report(ok, what, detail=""):
    tag = {True: "OK", False: "KO", None: "--"}[ok]
    RESULTS.append(ok)
    print(f"{tag:2}  {what}" + (f" : {detail}" if detail else ""))


def run(*cmd):
    try:
        return subprocess.run(cmd, capture_output=True, text=True, timeout=10).stdout
    except (OSError, subprocess.TimeoutExpired):
        return ""


class Agent:
    def __init__(self, ws):
        self.ws, self.n = ws, 0

    async def call(self, verb, path, payload=None):
        self.n += 1
        msg = {"msg_id": str(self.n), "verb": verb, "path": path}
        if payload is not None:
            msg["payload"] = payload
        t = time.monotonic()
        await self.ws.send(json.dumps(msg))
        while True:
            r = json.loads(await asyncio.wait_for(self.ws.recv(), 10))
            if r.get("msgId") == str(self.n):
                code = r.get("result", {}).get("code")
                return code, r.get("payload"), (time.monotonic() - t) * 1000


# ------------------------------------------------------------ system side


def check_udev():
    rule = "/usr/lib/udev/rules.d/70-open-g-hub.rules"
    local = "/etc/udev/rules.d/70-open-g-hub.rules"
    report(os.path.isfile(rule) or os.path.isfile(local), "règle udev installée")
    report(os.access("/dev/uinput", os.W_OK), "/dev/uinput accessible en écriture", "touches, souris et macros injectées")
    logi = []
    for dev in sorted(glob.glob("/sys/class/hidraw/hidraw*")):
        try:
            uevent = open(os.path.join(dev, "device/uevent")).read()
        except OSError:
            continue
        if re.search(r"HID_ID=\w+:0000046D:", uevent, re.I):
            node = "/dev/" + os.path.basename(dev)
            logi.append((node, os.access(node, os.R_OK | os.W_OK)))
    if not logi:
        report(None, "hidraw Logitech", "aucun branché")
    else:
        bad = [n for n, ok in logi if not ok]
        report(not bad, "hidraw Logitech accessibles", ", ".join(n for n, _ in logi) + (f" ; refusés : {bad}" if bad else ""))


def pids(name):
    return [int(p) for p in run("pgrep", "-x", name).split()]


def check_processes():
    agents = pids("ogh-agent")
    report(len(agents) == 1, "un seul ogh-agent", f"pid {agents}")
    zombies = [l for l in run("ps", "-eo", "pid,ppid,stat,comm").splitlines() if " Z" in l and "ogh-" in l]
    report(not zombies, "pas de processus zombie", "; ".join(z.split()[0] for z in zombies) and f"{len(zombies)} zombies ogh-*")
    for pid in agents:
        try:
            status = open(f"/proc/{pid}/status").read()
            rss = int(re.search(r"VmRSS:\s+(\d+)", status).group(1)) // 1024
            report(rss < 64, "mémoire de l'agent", f"{rss} Mo RSS")
            leaked = []
            for fd in os.listdir(f"/proc/{pid}/fd"):
                target = os.readlink(f"/proc/{pid}/fd/{fd}")
                if target.startswith("/dev/dri") or "udmabuf" in target:
                    leaked.append(target)
            report(not leaked, "agent sans descripteur graphique hérité de l'UI", ", ".join(sorted(set(leaked))))
        except OSError as e:
            report(None, "agent /proc", str(e))


def check_dbus():
    names = run("busctl", "--user", "list", "--no-pager", "--no-legend")
    if not names:
        report(None, "D-Bus de session", "busctl indisponible")
        return
    agents = pids("ogh-agent")
    mine = lambda n: any(re.search(rf"^{re.escape(n)}\s+(\d+)", names, re.M) and int(re.search(rf"^{re.escape(n)}\s+(\d+)", names, re.M).group(1)) == p for p in agents)
    report(mine("org.openghub.Focus"), "nom D-Bus org.openghub.Focus tenu par l'agent", "bascule de profil par jeu sous KWin")
    sni = [l.split()[0] for l in names.splitlines() if l.startswith("org.kde.StatusNotifierItem-")]
    ours = [n for n in sni if any(n.startswith(f"org.kde.StatusNotifierItem-{p}-") for p in agents)]
    report(bool(ours), "icône de zone de notification (SNI) enregistrée", ", ".join(ours))
    for name in ours:
        out = run("busctl", "--user", "--json=short", "call", name, "/MenuBar", "com.canonical.dbusmenu", "GetLayout", "iias", "--", "0", "-1", "0")
        try:
            labels = []

            def walk(node):
                _id, props, kids = node
                label = props.get("label", {}).get("data", "")
                if label:
                    labels.append(label)
                for k in kids:
                    walk(k["data"])

            walk(json.loads(out)["data"][1])
        except (ValueError, KeyError, IndexError, TypeError):
            report(False, "menu du tray lisible (dbusmenu)", "réponse illisible")
            continue
        report(len(labels) >= 3, "menu du tray lisible (dbusmenu)", f"{len(labels)} entrées : " + ", ".join(labels[:6]) + ("…" if len(labels) > 6 else ""))


def check_files():
    roots = ["/usr/share/open-g-hub/assets/ghub", os.path.expanduser("~/.local/lib/open-g-hub/assets/ghub")]
    found = [r for r in roots if os.path.isdir(r)]
    report(bool(found), "images d'appareils installées", ", ".join(found) or "ni RPM ni archive : pas d'images")
    for r in found:
        report(os.path.isfile(os.path.join(r, "core_assets/thumbnails/g502_hero.png")), "vignette G502 présente", r)
    cache = os.path.expanduser("~/.cache/OpenGHUB/posters")
    if os.path.isdir(cache):
        got = [f for f in os.listdir(cache) if f.endswith(".jpg")]
        miss = [f for f in os.listdir(cache) if f.endswith(".missing")]
        report(not miss, "affiches Steam en cache", f"{len(got)} téléchargées, {len(miss)} échecs")
    else:
        report(None, "affiches Steam en cache", "aucune encore (UI jamais ouverte sur la page Jeux)")
    db = os.path.expanduser("~/.local/share/OpenGHUB/settings.db")
    report(os.path.isfile(db), "base de réglages", db)
    report(os.path.isfile(db + ".bak"), "sauvegarde de la base (settings.db.bak)")


def check_logs():
    for path in ("~/.local/share/OpenGHUB/ogh-agent.log", "~/.local/state/OpenGHUB/ogh-ui.log"):
        path = os.path.expanduser(path)
        try:
            lines = open(path, errors="replace").read().splitlines()
        except OSError:
            report(None, os.path.basename(path), "absent")
            continue
        bad = [l for l in lines if re.search(r"\b(WARN|ERROR)\b", l)]
        kinds = sorted({re.sub(r"^\S+\s+(WARN|ERROR)\s+", "", l)[:90] for l in bad})
        report(not any(" ERROR " in l for l in bad), f"{os.path.basename(path)} sans erreur", f"{len(bad)} avertissements/erreurs" + ("".join(f"\n      · {k}" for k in kinds[:8])))


# ------------------------------------------------------------ agent side


async def check_agent(port, write):
    try:
        ws = await websockets.connect(f"ws://127.0.0.1:{port}", max_size=None, open_timeout=3)
    except (OSError, asyncio.TimeoutError) as e:
        report(False, f"agent joignable sur le port {port}", str(e))
        return
    async with ws:
        a = Agent(ws)
        code, devs, ms = await a.call("GET", "/devices/list")
        infos = (devs or {}).get("deviceInfos", [])
        report(code == "SUCCESS", "agent joignable", f"{len(infos)} appareils en {ms:.0f} ms")
        for d in infos:
            report(d.get("state") == "ACTIVE", f"{d.get('displayName')} ({d['id']})", f"{d.get('deviceType')} {d.get('path', '')} état {d.get('state')}")
            if d.get("deviceType") == "MOUSE":
                await check_mouse(a, d["id"], write)
            if d.get("deviceType") == "CAMERA":
                code, c, ms = await a.call("GET", f"/webcam/{d['id']}/controls")
                n = len((c or {}).get("controls", []))
                report(code == "SUCCESS" and n > 0, "contrôles de la webcam (V4L2)", f"{n} lus en {ms:.0f} ms")
        code, apps, _ = await a.call("GET", "/applications")
        games = [x for x in (apps or {}).get("applications", []) if x.get("name") != "APPLICATION_NAME_DESKTOP"]
        with_poster = [x for x in games if x.get("posterUrl") or x.get("posterPath") or x.get("poster")]
        report(code == "SUCCESS", "jeux connus", f"{len(games)} ({len(with_poster)} avec affiche) : " + ", ".join(x["name"] for x in games))
        if write:  # the scan adds games to the settings: only with --write
            code, scan, ms = await a.call("SET", "/applications/scan", {})
            n = len((scan or {}).get("applications", []))
            report(code == "SUCCESS", "recherche des jeux (Steam)", f"{n} applications après scan, {ms:.0f} ms")


async def check_mouse(a, dev, write):
    code, dpi, ms = await a.call("GET", f"/mouse/{dev}/dpi")
    report(code == "SUCCESS", "DPI lu", f"{(dpi or {}).get('value')} en {ms:.0f} ms")
    code, st, _ = await a.call("GET", f"/lighting/{dev}/state")
    report(code == "SUCCESS", "état de l'éclairage lu")
    if write and code == "SUCCESS" and st and "ZONE_PRIMARY" in st.get("infoMap", {}):
        before = {"infoMap": st["infoMap"], "persistent": False}
        red = json.loads(json.dumps(before))
        red["infoMap"]["ZONE_PRIMARY"]["zoneColor"]["rgba"] = {"alpha": 1, "red": 1, "green": 0, "blue": 0}
        c1, _, ms = await a.call("SET", f"/lighting/{dev}/state", red)
        _, back, _ = await a.call("GET", f"/lighting/{dev}/state")
        await asyncio.sleep(0.5)
        c2, _, _ = await a.call("SET", f"/lighting/{dev}/state", before)
        _, restored, _ = await a.call("GET", f"/lighting/{dev}/state")
        rgba = lambda x: (x or {}).get("infoMap", {}).get("ZONE_PRIMARY", {}).get("zoneColor", {}).get("rgba")
        report(c1 == c2 == "SUCCESS" and rgba(back) == red["infoMap"]["ZONE_PRIMARY"]["zoneColor"]["rgba"] and rgba(restored) == rgba(st),
               "couleur de la zone principale écrite, relue et rétablie", f"{ms:.0f} ms (relu par l'API, pas sur la souris)")
    if not write or code != "SUCCESS" or not dpi:
        return
    before = dpi["value"]
    want = before + 200 if before + 200 <= 25600 else before - 200
    code, _, ms = await a.call("SET", f"/mouse/{dev}/dpi", {"value": want})
    _, back, _ = await a.call("GET", f"/mouse/{dev}/dpi")
    await a.call("SET", f"/mouse/{dev}/dpi", {"value": before})
    _, restored, _ = await a.call("GET", f"/mouse/{dev}/dpi")
    report(code == "SUCCESS" and (back or {}).get("value") == want and (restored or {}).get("value") == before,
           "DPI écrit, relu et rétabli", f"{before} → {(back or {}).get('value')} → {(restored or {}).get('value')} ({ms:.0f} ms)")


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--write", action="store_true", help="écrit le DPI (rétabli) et lance la recherche des jeux")
    ap.add_argument("--port", type=int, default=9110)
    args = ap.parse_args()
    print("== Système")
    check_udev()
    check_processes()
    check_dbus()
    print("== Fichiers")
    check_files()
    print("== Agent")
    asyncio.run(check_agent(args.port, args.write))
    print("== Journaux")
    check_logs()
    ko = RESULTS.count(False)
    print(f"\n{RESULTS.count(True)} OK, {ko} KO, {RESULTS.count(None)} sans objet")
    sys.exit(ko)


if __name__ == "__main__":
    main()
