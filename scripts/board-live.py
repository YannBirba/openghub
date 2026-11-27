#!/usr/bin/env python3
"""Tableau de bord en direct d'Open G HUB (http://localhost:8765).

Rien à rafraîchir : la page reçoit l'état par Server-Sent Events dès qu'il
change (vérifié toutes les 2 s). L'état est lu sur la machine, pas tenu à
la main :
  * avancement : docs/features.md + docs/p*-status.md (comme board.py) ;
  * tâches : docs/in-progress.md ;
  * postes de travail : worktrees git (branche, commits d'avance sur main,
    fichiers modifiés) et ce qui y tourne (cargo build / test / clippy,
    crate en compilation, binaire de test, paquet Windows) lu dans /proc ;
  * machine : charge et RAM disponible ;
  * journal : commits de main et des branches, notes de
    `scripts/board-note.sh "texte"` (target/board-activity.log).

Usage : python3 -I scripts/board-live.py [port]   (bibliothèque standard seule)
"""
import importlib.util
import json
import re
import hashlib
import os
import subprocess
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
NOTES = os.path.join(ROOT, "target", "board-activity.log")
PERIOD = 2.0

_spec = importlib.util.spec_from_file_location("board", os.path.join(ROOT, "scripts", "board.py"))
board = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(board)


def git(cwd, *args):
    try:
        return subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True, timeout=10).stdout.strip()
    except (OSError, subprocess.TimeoutExpired):
        return ""


def worktrees():
    out, cur = [], {}
    for line in git(ROOT, "worktree", "list", "--porcelain").splitlines() + [""]:
        if not line:
            if cur.get("path") and os.path.isdir(cur["path"]) and "/scratchpad/" not in cur["path"]:
                out.append(cur)
            cur = {}
        elif line.startswith("worktree "):
            cur["path"] = line[9:]
        elif line.startswith("branch "):
            cur["branch"] = line[7:].removeprefix("refs/heads/")
    return out


def read(path, mode="r"):
    try:
        with open(path, mode) as f:
            return f.read()
    except OSError:
        return b"" if "b" in mode else ""


def processes(paths):
    """{worktree path: what runs there} from /proc (cargo, rustc, tests, packaging)."""
    def owner(p):
        best = None
        for w in paths:
            if p == w or p.startswith(w + "/"):
                if best is None or len(w) > len(best):
                    best = w
        return best

    procs = []
    for pid in os.listdir("/proc"):
        if not pid.isdigit():
            continue
        args = [a.decode(errors="replace") for a in read(f"/proc/{pid}/cmdline", "rb").split(b"\0") if a]
        if not args:
            continue
        try:
            cwd = os.readlink(f"/proc/{pid}/cwd")
            exe = os.readlink(f"/proc/{pid}/exe")
        except OSError:
            continue
        procs.append((args, cwd, exe, pid))

    # Target directory → worktree, from the cargo processes.
    targets = {}
    for args, cwd, exe, pid in procs:
        if os.path.basename(args[0]) in ("cargo", "cargo-zigbuild"):
            w = owner(cwd)
            if w:
                env = dict(
                    kv.split("=", 1) for kv in read(f"/proc/{pid}/environ", "rb").decode(errors="replace").split("\0") if "=" in kv
                )
                t = env.get("CARGO_TARGET_DIR", "target")
                targets[os.path.normpath(os.path.join(cwd, t))] = w

    def place(cwd, args):
        w = owner(cwd)
        if w:
            return w
        for a in args:
            for t, tw in targets.items():
                if a.startswith(t):
                    return tw
        return None

    state = {}
    for args, cwd, exe, pid in procs:
        name = os.path.basename(args[0])
        w = place(cwd, args)
        if not w:
            continue
        s = state.setdefault(w, {"verb": None, "crates": set(), "tests": set(), "package": False})
        if name in ("cargo", "cargo-zigbuild"):
            for a in args[1:]:
                if a in ("test", "clippy", "build", "check", "zigbuild", "run", "doc"):
                    s["verb"] = s["verb"] or a
                    break
        elif name in ("rustc", "clippy-driver") and "--crate-name" in args:
            crate = args[args.index("--crate-name") + 1]
            if crate.startswith("ogh") or crate.startswith("build_script"):
                s["crates"].add(crate)
            else:
                s["crates"].add("dépendances")
        elif "/deps/" in exe and "/target" in exe:
            s["tests"].add(os.path.basename(exe).rsplit("-", 1)[0])
        elif "package-windows" in " ".join(args) or "package-linux" in " ".join(args):
            s["package"] = True
    return state


def lane_activity(p):
    if not p:
        return "idle", ""
    if p["package"]:
        return "build", "construction du paquet"
    if p["tests"]:
        return "test", "tests en cours : " + ", ".join(sorted(p["tests"])[:3])
    crates = sorted(c for c in p["crates"] if c != "dépendances") or sorted(p["crates"])
    verb = {"test": "compilation des tests", "clippy": "clippy", "build": "compilation", "check": "vérification",
            "zigbuild": "compilation croisée", "doc": "documentation"}.get(p["verb"], "compilation")
    if crates or p["verb"]:
        return "build", verb + (" : " + ", ".join(crates[:3]) if crates else "")
    return "idle", ""


def machine():
    load = os.getloadavg()[0]
    mem = {}
    for line in read("/proc/meminfo").splitlines():
        k, v = line.split(":", 1)
        mem[k] = int(v.split()[0])
    return {
        "load": round(load, 1),
        "cpus": os.cpu_count() or 1,
        "memAvail": round(mem.get("MemAvailable", 0) / 1048576, 1),
        "memTotal": round(mem.get("MemTotal", 0) / 1048576, 1),
    }


STATE_CODE = {board.DONE: "T", board.PARTIAL: "P", board.OUT: "O", board.TODO: "N"}
MEANING = {
    "P0": "Indispensable pour tes appareils (G502, StreamCam) et les profils",
    "P1": "Courant, utile au plus grand nombre",
    "P2": "Cloud Logitech, matériel absent ou usage de niche",
}


def catalog():
    """Everything that only changes with a commit: the catalogue and its states."""
    st = board.statuses()
    feats = []
    for fid, name, dom, pri in board.catalogue():
        state, proof = st.get(fid, (board.TODO, ""))
        feats.append({
            "id": fid, "name": name, "dom": dom, "pri": pri, "state": STATE_CODE[state],
            "rest": board.remaining(proof) if state == board.PARTIAL else "",
            "proof": proof[:420],
        })
    return {"features": feats, "meaning": MEANING,
            "platforms": [list(r) for r in board.PLATFORMS]}


def snapshot():
    wts = worktrees()
    procs = processes([w["path"] for w in wts])
    tasks = board.in_progress()
    lanes = []
    events = []
    for w in wts:
        main = w["path"] == ROOT
        branch = w.get("branch", "")
        ahead = 0 if main else int(git(w["path"], "rev-list", "--count", "main..HEAD") or 0)
        dirty = len([l for l in git(w["path"], "status", "--short").splitlines() if l.strip()])
        kind, detail = lane_activity(procs.get(w["path"]))
        task = next((t for t in tasks if branch and branch in t[2]), None)
        if main:
            unpushed = int(git(ROOT, "rev-list", "--count", "@{u}..HEAD") or 0)
            title = "Intégration (main)"
            note = f"{unpushed} commit(s) à pousser" if unpushed else "à jour avec GitHub"
        else:
            title = task[1] if task else "libre"
            note = task[3] if task else ""
        if not main and not task and kind == "idle" and not dirty and not ahead:
            state = "free"
        elif kind != "idle":
            state = kind
        elif task and "pause" in task[3]:
            state = "paused"
        elif ahead and not dirty:
            state = "ready"
        else:
            state = "editing" if dirty else "idle"
        lanes.append({
            "id": task[0] if task else ("main" if main else ""),
            "title": title,
            "branch": branch,
            "state": state,
            "detail": detail,
            "note": note,
            "ahead": ahead,
            "dirty": dirty,
            "main": main,
        })
        if not main and ahead:
            for c in git(w["path"], "log", "main..HEAD", "-3", "--format=%ct\t%s").splitlines():
                ts, msg = c.split("\t", 1)
                events.append({"t": int(ts), "kind": "branch", "text": f"{branch} : {msg}"})
    for c in git(ROOT, "log", "-15", "--format=%ct\t%h\t%s").splitlines():
        ts, h, msg = c.split("\t", 2)
        events.append({"t": int(ts), "kind": "commit", "text": msg, "hash": h})
    for line in read(NOTES).splitlines()[-30:]:
        ts, _, msg = line.partition("\t")
        if ts.isdigit():
            events.append({"t": int(ts), "kind": "note", "text": msg})
    events.sort(key=lambda e: e["t"], reverse=True)
    lanes.sort(key=lambda l: (not l["main"], l["state"] == "free", l["title"]))
    active = {}
    for l in lanes:
        for t in tasks:
            if l["branch"] and l["branch"] in t[2]:
                for fid in re.findall(r"F-[A-Z]+-\d+", t[0] + " " + t[1]):
                    active[fid] = l["state"]
    return {"lanes": lanes, "events": events[:30], "machine": machine(), "active": active}


class State:
    def __init__(self):
        self.cond = threading.Condition()
        self.live = b"{}"
        self.cat, self.cat_version = b"{}", 0

    def run(self):
        last = ""
        while True:
            try:
                live = json.dumps(snapshot(), ensure_ascii=False).encode()
                cat = json.dumps(catalog(), ensure_ascii=False).encode()
                key = hashlib.sha1(cat).hexdigest()
                with self.cond:
                    self.live = live
                    if key != last:
                        self.cat, self.cat_version, last = cat, self.cat_version + 1, key
                    self.cond.notify_all()
            except Exception as e:  # noqa: BLE001 - keep serving
                print("board-live:", e, file=sys.stderr)
            time.sleep(PERIOD)


STATE = State()


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_GET(self):
        if self.path == "/":
            body = PAGE.encode()
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        elif self.path == "/ping":
            # Lets the static board (file://) switch to this page.
            self.send_response(204)
            self.send_header("Access-Control-Allow-Origin", "*")
            self.end_headers()
        elif self.path == "/events":
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Cache-Control", "no-cache")
            self.end_headers()
            sent = -1
            try:
                while True:
                    with STATE.cond:
                        STATE.cond.wait(timeout=15)
                        live, cat, version = STATE.live, STATE.cat, STATE.cat_version
                    if version != sent:
                        self.wfile.write(b"event: catalog\ndata: " + cat + b"\n\n")
                        sent = version
                    self.wfile.write(b"event: live\ndata: " + live + b"\n\n")
                    self.wfile.flush()
            except (BrokenPipeError, ConnectionResetError):
                return
        else:
            self.send_error(404)


PAGE = open(os.path.join(ROOT, "scripts", "board-live.html"), encoding="utf-8").read()


def main():
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 8765
    threading.Thread(target=STATE.run, daemon=True).start()
    srv = ThreadingHTTPServer(("127.0.0.1", port), Handler)
    srv.daemon_threads = True
    print(f"board-live : http://localhost:{port}")
    srv.serve_forever()


if __name__ == "__main__":
    main()
