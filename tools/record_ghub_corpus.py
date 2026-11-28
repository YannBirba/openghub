#!/usr/bin/env python3
"""Record the G HUB conformance corpus from the live G HUB agent.

G HUB ships no test suite, so Open G HUB derives one from the observed
behaviour of the real agent: every read-only request the UI can send (taken
from ``docs/api-reference.md``), the payload variants the UI really uses,
and deliberate error probes. Each answer is stored, sanitised, as one
``{request, response}`` case in ``tests/corpus/ghub-2025.3/``.

SAFETY. The real agent drives the user's devices. Only ``GET``,
``SUBSCRIBE`` and ``UNSUBSCRIBE`` are ever sent, and GET routes known to have
side effects (pairing, crash reports, cloud calls, script creation, …) are
excluded (see ``UNSAFE_GET``). The allow-list is enforced twice: here, and
again by the generated PowerShell sender, which refuses any other verb.

The agent listens on ``ws://localhost:9010`` on the Windows host and is only
reachable from WSL through ``powershell.exe``; this script writes a request
file and a sender script into ``%TEMP%\\ogh`` and runs it there.

Usage (run with ``python3 -I``)::

    python3 -I tools/record_ghub_corpus.py plan             # list the requests
    python3 -I tools/record_ghub_corpus.py record           # record + sanitise + write
    python3 -I tools/record_ghub_corpus.py check            # re-scan the corpus for leaks
    python3 -I tools/record_ghub_corpus.py import RAW.txt   # rebuild from a raw capture
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from datetime import date
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
API_REFERENCE = ROOT / "docs" / "api-reference.md"
CORPUS_DIR = ROOT / "tests" / "corpus" / "ghub-2025.3"

# Identifiers of the developer's own machine and devices, kept out of the
# repository: local/private-ids.json (git-ignored), e.g.
#   {"serials": {"<real serial>": "ABCD0001"}, "user": "<Windows user>", "host": "<PC name>"}
PRIVATE_IDS = ROOT / "local" / "private-ids.json"
_PRIVATE = json.loads(PRIVATE_IDS.read_text(encoding="utf-8")) if PRIVATE_IDS.is_file() else {}
WIN_USER = os.environ.get("OGH_WIN_USER") or _PRIVATE.get("user") or os.environ.get("USER", "user")
HOST = _PRIVATE.get("host", "")

WIN_TEMP_WSL = Path(f"/mnt/c/Users/{WIN_USER}/AppData/Local/Temp/ogh")
WIN_TEMP = rf"C:\Users\{WIN_USER}\AppData\Local\Temp\ogh"
AGENT_VERSION = "2025.3.696161"

ALLOWED_VERBS = ("GET", "SUBSCRIBE", "UNSUBSCRIBE")

# Device ids of the live agent and what they are.
DEVICES = {
    "dev00000000": {"model": "g502_hero", "type": "MOUSE"},
    "dev00000001": {"model": "streamcam_ext1", "type": "CAMERA"},
}
UNKNOWN_DEVICE = "dev99999999"

# GET routes deliberately never sent: they act instead of reading.
UNSAFE_GET = {
    "/accounts/refresh_account": "contacts the Logitech cloud",
    "/centurion/%(id)s/start_pairing": "starts radio pairing",
    "/centurion/%(id)s/stop_pairing": "stops radio pairing",
    "/community/query": "queries the Logitech cloud",
    "/community/user": "queries the Logitech cloud",
    "/community/user/me": "queries the Logitech cloud",
    "/crash_reporting/manual_event": "submits a crash report",
    "/mac_activate_camera_permission_dialog": "opens an OS permission dialog",
    "/mac_activate_microphone_permission_dialog": "opens an OS permission dialog",
    "/profile/prepare_for_publish": "prepares a community upload",
    "/script/editor/content": "drives the native Lua editor",
    "/script/new": "creates a Lua script",
    "/updates/pipeline": "downloads from a pipeline URL",
    "/updates/repair_configuration": "repairs (rewrites) the configuration",
    "/multibattery/%(id)s/%(type)s/state": "second placeholder has no known values",
    "/audio/%(id)s/centurion/onboard_equalizer/save": "GET on a 'save' route: semantics unknown",
    "/script/documentation": "may extract documentation files to disk",
    "/resources/release_notes": "may fetch release notes from the cloud",
}

# SUBSCRIBE routes never subscribed to (temporary, action-bound streams).
UNSAFE_SUBSCRIBE = {
    "/input_tracker/events",
    "/script/editor/output",
    "/iprofile/%(id)s/imported_profile",
    "/community/publish/progress",
}

# Payloads the UI really sends with GET (from app.min.js `Ax.send(Sx, …)`).
def payload_variants(path: str, dev: str | None) -> list[tuple[str, object]]:
    d = DEVICES.get(dev or "", {})
    table: dict[str, list[tuple[str, object]]] = {
        "/cards": [("empty", {})],
        "/dfu/info": [("release-notes", {"includeReleaseNotes": True})],
        "/notifications/devices/config": [
            ("g502", {"deviceModel": "g502_hero"}),
            ("streamcam", {"deviceModel": "streamcam_ext1"}),
        ],
        "/lighting/lamparray/state": [("g502", {"deviceId": "dev00000000"})],
        "/lighting/viewer/state": [("g502", {"devices": ["dev00000000"]})],
        "/devices/subdevices/list": [
            ("g502", {"id": "dev00000000"}),
            ("streamcam", {"id": "dev00000001"}),
        ],
        "/applications/all": [("empty-list", {"applicationInfos": []})],
        "/resources/localized_packages": [
            ("common", {"packages": ["core/data/strings/common"]})
        ],
        "/devices/resources": [
            (
                "g502",
                {"deviceModel": "g502_hero", "id": "dev00000000", "deviceType": "MOUSE"},
            ),
            (
                "streamcam",
                {"deviceModel": "streamcam_ext1", "id": "dev00000001", "deviceType": "CAMERA"},
            ),
        ],
    }
    del d
    return table.get(path, [])


# ---------------------------------------------------------------------------
# Request plan
# ---------------------------------------------------------------------------


def parse_api_reference() -> list[tuple[str, list[str]]]:
    """Returns ``(template, verbs)`` for every row of the API reference."""
    rows = []
    for line in API_REFERENCE.read_text(encoding="utf-8").splitlines():
        m = re.match(r"^\| `([^`]+)` \| ([^|]*) \|", line)
        if m:
            verbs = [v.strip() for v in m.group(2).split(",") if v.strip()]
            rows.append((m.group(1), verbs))
    return rows


def slug(path: str) -> str:
    s = path.strip("/").replace("/", "__") or "root"
    return re.sub(r"[^A-Za-z0-9_.@-]", "-", s)


def category_of(path: str) -> str:
    seg = path.strip("/").split("/")[0]
    return seg or "root"


def case(
    cid: str,
    category: str,
    kind: str,
    description: str,
    verb: str,
    path: str,
    payload: object = None,
    has_payload: bool = False,
    device: str | None = None,
    raw: str | None = None,
    template: str | None = None,
    msg_id_style: str = "string",
) -> dict:
    req: dict = {"verb": verb, "path": path}
    if has_payload:
        req["payload"] = payload
    if raw is not None:
        req["raw"] = raw
    if msg_id_style != "string":
        req["msgIdStyle"] = msg_id_style
    return {
        "id": cid,
        "category": category,
        "kind": kind,
        "description": description,
        "template": template,
        "device": device,
        "request": req,
    }


def expand(template: str) -> list[tuple[str, str | None]]:
    if "%(id)s" not in template:
        return [(template, None)]
    return [(template.replace("%(id)s", dev), dev) for dev in DEVICES]


def build_plan() -> list[dict]:
    plan: list[dict] = []
    rows = parse_api_reference()
    seen: set[str] = set()

    def add(c: dict) -> None:
        if c["id"] in seen:
            raise SystemExit(f"duplicate case id {c['id']}")
        seen.add(c["id"])
        plan.append(c)

    # 1. Every GET-capable route, both devices, bare request.
    for template, verbs in rows:
        if "GET" not in verbs or template in UNSAFE_GET:
            continue
        for path, dev in expand(template):
            add(
                case(
                    f"get__{slug(path)}",
                    category_of(path),
                    "read",
                    f"GET {template}",
                    "GET",
                    path,
                    device=dev,
                    template=template,
                )
            )
            for name, payload in payload_variants(template, dev):
                add(
                    case(
                        f"get__{slug(path)}@{name}",
                        category_of(path),
                        "read-variant",
                        f"GET {template} with the payload the UI sends ({name})",
                        "GET",
                        path,
                        payload,
                        True,
                        device=dev,
                        template=template,
                    )
                )

    # 2. SUBSCRIBE acknowledgements (then UNSUBSCRIBE everything at the end).
    subscribed = []
    for template, verbs in rows:
        if "SUBSCRIBE" not in verbs or template in UNSAFE_SUBSCRIBE:
            continue
        for path, dev in expand(template):
            if dev not in (None, "dev00000000"):
                continue  # one device is enough: G HUB never acknowledges
            subscribed.append((path, dev, template))
            add(
                case(
                    f"subscribe__{slug(path)}",
                    "subscribe",
                    "subscribe",
                    f"SUBSCRIBE {template} acknowledgement",
                    "SUBSCRIBE",
                    path,
                    device=dev,
                    template=template,
                )
            )

    # 3. Deliberate error probes.
    err = []
    for p in ["/ogh/does/not/exist", "/devices/lists", "/devices/list/", "/DEVICES/LIST", "/", "/mouse"]:
        err.append(("unknown-path", f"GET on an unknown path {p!r}", "GET", p, None, False, None))
    for t in [
        "/mouse/%(id)s/info",
        "/lighting/%(id)s/state",
        "/devices/%(id)s/persistent_data",
        "/onboard_profiles/%(id)s/profiles",
        "/uvc/%(id)s/deep/settings",
    ]:
        p = t.replace("%(id)s", UNKNOWN_DEVICE)
        err.append(("unknown-device", f"GET {t} with an unknown device id", "GET", p, None, False, None))
    err.append(("bad-device-id", "GET /mouse/%(id)s/info with a malformed id", "GET", "/mouse/notadevice/info", None, False, None))
    for name, payload in [
        ("string", "hello"),
        ("array", []),
        ("number", 42),
        ("null", None),
        ("unknown-field", {"unknownField": 1}),
        ("wrong-type", {"filter": 12}),
    ]:
        err.append((f"cards-payload-{name}", f"GET /cards with a malformed payload ({name})", "GET", "/cards", payload, True, None))
    for name, payload in [
        ("empty", {}),
        ("missing-id", {"deviceModel": "g502_hero", "deviceType": "MOUSE"}),
        ("unknown-id", {"deviceModel": "g502_hero", "id": UNKNOWN_DEVICE, "deviceType": "MOUSE"}),
        ("unknown-model", {"deviceModel": "nope", "id": "dev00000000", "deviceType": "MOUSE"}),
        ("wrong-types", {"deviceModel": 1, "id": 2, "deviceType": 3}),
    ]:
        err.append((f"resources-payload-{name}", f"GET /devices/resources with payload {name}", "GET", "/devices/resources", payload, True, None))
    err.append(("unexpected-payload", "GET /devices/list with an unexpected payload", "GET", "/devices/list", {"id": "dev00000000"}, True, None))
    # Wrong verb on read-only or event-only routes (only safe verbs are used).
    for p in ["/mouse/dev00000000/info", "/devices/list", "/profiles", "/ogh/does/not/exist"]:
        err.append(("subscribe-get-only", f"SUBSCRIBE on GET-only {p}", "SUBSCRIBE", p, None, False, None))
    for p in ["/devices/list", "/mouse/dev00000000/info"]:
        err.append(("unsubscribe-never-subscribed", f"UNSUBSCRIBE {p} never subscribed", "UNSUBSCRIBE", p, None, False, None))
    for p in ["/cards/updated", "/devices/state/changed", "/profiles/update", "/devices/driver_info"]:
        err.append(("get-subscribe-only", f"GET on SUBSCRIBE-only {p}", "GET", p, None, False, None))
    for p in ["/card", "/assignment", "/profile"]:
        err.append(("get-set-only", f"GET on SET-only {p}", "GET", p, None, False, None))
    for name, desc, verb, path, payload, has, _ in err:
        add(case(f"err__{name}__{slug(path)}", "errors", "error-probe", desc, verb, path, payload, has))

    # 4. Envelope oddities (the verb is always an explicit allowed one).
    add(case("err__envelope-numeric-msg-id", "errors", "error-probe",
             "msg_id sent as a JSON number", "GET", "/feature_flags", msg_id_style="number"))
    add(case("err__envelope-missing-msg-id", "errors", "error-probe",
             "msg_id omitted (Electron main process style)", "GET", "/feature_flags", msg_id_style="missing"))
    add(case("err__envelope-extra-member", "errors", "error-probe",
             "unknown envelope member", "GET", "/feature_flags", msg_id_style="extra"))
    add(case("err__envelope-truncated-json", "errors", "error-probe",
             "truncated JSON text", "GET", "/feature_flags", msg_id_style="truncated"))

    # 5. Clean up subscriptions (recorded too: UNSUBSCRIBE acknowledgements).
    for path, dev, template in subscribed:
        add(case(f"unsubscribe__{slug(path)}", "subscribe", "unsubscribe",
                 f"UNSUBSCRIBE {template} acknowledgement", "UNSUBSCRIBE", path,
                 device=dev, template=template))
    return plan


def wire_text(c: dict, msg_id: str) -> str:
    """The exact text sent for a case; also sets ``request.msgId``."""
    req = c["request"]
    if req["verb"] not in ALLOWED_VERBS:
        raise SystemExit(f"refusing verb {req['verb']} ({c['id']})")
    style = req.get("msgIdStyle", "string")
    env: dict = {}
    if style in ("string", "extra", "truncated"):
        env["msg_id"] = msg_id
    elif style == "number":
        env["msg_id"] = int(msg_id)
    env["verb"] = req["verb"]
    env["path"] = req["path"]
    if "payload" in req:
        env["payload"] = req["payload"]
    if style == "extra":
        env["ogh_extra"] = True
    text = json.dumps(env, separators=(",", ":"), ensure_ascii=True)
    if style == "truncated":
        text = text[:-1]
    # The exact text sent: G HUB echoes rejected texts verbatim in
    # `result.what`, so replays must reproduce it byte for byte.
    req["wire"] = text
    if style != "missing":
        req["msgId"] = msg_id
    return text


# ---------------------------------------------------------------------------
# PowerShell sender
# ---------------------------------------------------------------------------

SENDER_PS1 = ROOT / "crates" / "ogh-conformance" / "assets" / "ghub_sender.ps1"


def run_sender(lines: list[str], timeout_s: int) -> str:
    WIN_TEMP_WSL.mkdir(parents=True, exist_ok=True)
    (WIN_TEMP_WSL / "corpus_sender.ps1").write_text(SENDER_PS1.read_text(encoding="utf-8"), encoding="utf-8")
    (WIN_TEMP_WSL / "corpus_requests.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
    out = WIN_TEMP_WSL / "corpus_raw.txt"
    if out.exists():
        out.unlink()
    cmd = [
        "powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
        WIN_TEMP + r"\corpus_sender.ps1",
        "-RequestsFile", WIN_TEMP + r"\corpus_requests.txt",
        "-OutFile", WIN_TEMP + r"\corpus_raw.txt",
    ]
    # stdin must not be inherited: powershell.exe blocks reading it from WSL.
    proc = subprocess.run(
        cmd, cwd=WIN_TEMP_WSL, timeout=timeout_s, capture_output=True, text=True,
        stdin=subprocess.DEVNULL,
    )
    sys.stderr.write(proc.stdout + proc.stderr)
    if proc.returncode != 0 or not out.exists():
        raise SystemExit("sender failed")
    return out.read_text(encoding="utf-8-sig")


def parse_raw(raw: str) -> tuple[dict | None, dict[str, list[dict]], list[dict], list[dict]]:
    """Splits the sender output into greeting, messages by msgId, broadcasts and orphans."""
    dec = json.JSONDecoder()
    greeting = None
    by_id: dict[str, list[dict]] = {}
    broadcasts: list[dict] = []
    orphans: list[dict] = []
    section = ""
    i = 0
    n = len(raw)
    while i < n:
        while i < n and raw[i].isspace():
            i += 1
        if i >= n:
            break
        if raw.startswith("####", i):
            end = raw.find("\n", i)
            end = n if end < 0 else end
            section = raw[i + 4 : end].strip()
            i = end
            continue
        obj, i = dec.raw_decode(raw, i)
        if section == "ogh-greeting" and greeting is None:
            greeting = obj
        elif obj.get("verb") == "BROADCAST":
            broadcasts.append(obj)
        elif obj.get("msgId"):
            by_id.setdefault(str(obj["msgId"]), []).append(obj)
        else:
            orphans.append({"section": section, "message": obj})
    return greeting, by_id, broadcasts, orphans


# ---------------------------------------------------------------------------
# Sanitising
# ---------------------------------------------------------------------------

SERIALS = dict(_PRIVATE.get("serials", {}))  # real -> fake
DROP_KEY = re.compile(r"(?i)^(host_?id|.*token.*|.*secret.*|.*password.*|cookie|email|session_?id|analytics_?id|install_?id|machine_?id)$")
_USER = re.escape(WIN_USER)
TEXT_RULES = [
    (re.compile(rf"(?i)C:(\\\\|\\|/)Users(\\\\|\\|/){_USER}"), lambda m: f"C:{m.group(1)}Users{m.group(2)}user"),
    (re.compile(rf"(?i)/mnt/c/Users/{_USER}"), lambda m: "/mnt/c/Users/user"),
    # Windows device instance ids (USB/HID enumerators): 8&2e27e18a&0&0004 -> 0&00000000&0&0000
    (re.compile(r"\b[0-9A-Fa-f]&[0-9A-Fa-f]{6,8}&[0-9A-Fa-f]&[0-9A-Fa-f]{4}\b"), lambda m: "0&00000000&0&0000"),
    (re.compile(r"(?i)(USB\\+VID_[0-9A-F]{4}&PID_[0-9A-F]{4}\\+)([0-9A-Za-z&]+)"), lambda m: m.group(1) + "0000000000"),
    (re.compile(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}"), lambda m: "user@example.invalid"),
    (re.compile(rf"(?i)\b{_USER}\b"), lambda m: "user"),
]
if HOST:
    TEXT_RULES.insert(0, (re.compile(re.escape(HOST), re.IGNORECASE), lambda m: "PC-USER"))
FORBIDDEN = [
    re.compile(rf"(?i)users[\\/]+{_USER}"),
    re.compile(r"\b[0-9A-Fa-f]&(?!00000000)[0-9A-Fa-f]{6,8}&[0-9A-Fa-f]&[0-9A-Fa-f]{4}\b"),
    re.compile(r'"(?i:host_?id|[a-z_]*token[a-z_]*|email)"\s*:'),
]
if SERIALS:
    FORBIDDEN.append(re.compile("(?i)" + "|".join(re.escape(k) for k in SERIALS)))
if HOST:
    FORBIDDEN.append(re.compile(re.escape(HOST), re.IGNORECASE))


def sanitize_text(s: str) -> str:
    for real, fake in SERIALS.items():
        s = re.sub(re.escape(real), fake, s, flags=re.IGNORECASE)
    for rx, repl in TEXT_RULES:
        s = rx.sub(repl, s)
    return s


def sanitize(v):
    if isinstance(v, dict):
        return {sanitize_text(k): sanitize(x) for k, x in v.items() if not DROP_KEY.match(k)}
    if isinstance(v, list):
        return [sanitize(x) for x in v]
    if isinstance(v, str):
        return sanitize_text(v)
    return v


def leaks(text: str) -> list[str]:
    found = []
    for rx in FORBIDDEN:
        for m in rx.finditer(text):
            found.append(text[max(0, m.start() - 40) : m.end() + 20].replace("\n", " "))
    return found


# ---------------------------------------------------------------------------
# Commands
# ---------------------------------------------------------------------------


def timeout_ms(c: dict) -> int:
    """G HUB never acknowledges (UN)SUBSCRIBE: do not wait long for those."""
    if c["request"]["verb"] != "GET":
        return 800
    if c["request"].get("msgIdStyle") in ("missing", "truncated"):
        return 1500
    return 3000


def numbered(plan: list[dict]) -> list[str]:
    lines = []
    for n, c in enumerate(plan, start=1):
        lines.append(f"{n}\t{timeout_ms(c)}\t{wire_text(c, str(n))}")
    return lines


def write_corpus(plan: list[dict], raw: str) -> None:
    greeting, by_id, broadcasts, orphans = parse_raw(raw)
    # Responses to requests without (or with an unusable) msg_id come back
    # with an empty msgId: attribute them to the section they arrived in.
    orphan_by_section: dict[str, list[dict]] = {}
    for o in orphans:
        orphan_by_section.setdefault(o["section"], []).append(o["message"])
    for f in CORPUS_DIR.glob("*.json"):
        f.unlink()
    counts: dict[str, int] = {}
    no_response = 0
    for n, c in enumerate(plan, start=1):
        msgs = by_id.get(str(n)) or orphan_by_section.get(f"ogh-req {n}") or []
        resp = msgs[0] if msgs else None
        if resp is None:
            no_response += 1
        c = {"id": c["id"], "seq": n, **{k: v for k, v in c.items() if k != "id"}}
        c["response"] = resp
        if len(msgs) > 1:
            c["extraMessages"] = msgs[1:]
        c["recorded"] = {"agent": f"G HUB {AGENT_VERSION}", "date": date.today().isoformat()}
        c = sanitize(c)
        text = json.dumps(c, indent=1, ensure_ascii=False) + "\n"
        bad = leaks(text)
        if bad:
            raise SystemExit(f"sanitising failed for {c['id']}: {bad[:3]}")
        (CORPUS_DIR / f"{c['id']}.json").write_text(text, encoding="utf-8")
        counts[c["category"]] = counts.get(c["category"], 0) + 1
    manifest = sanitize(
        {
            "source": f"Logitech G HUB {AGENT_VERSION} agent (ws://localhost:9010), read-only",
            "recorded": date.today().isoformat(),
            "devices": {k: v["model"] for k, v in DEVICES.items()},
            "greeting": greeting,
            "cases": len(plan),
            "noResponse": no_response,
            "broadcastsSeen": len(broadcasts),
            "byCategory": dict(sorted(counts.items())),
            "excludedUnsafeGet": UNSAFE_GET,
            "excludedSubscribe": sorted(UNSAFE_SUBSCRIBE),
        }
    )
    (CORPUS_DIR / "manifest.json").write_text(json.dumps(manifest, indent=1) + "\n", encoding="utf-8")
    print(f"wrote {len(plan)} cases ({no_response} without response, {len(broadcasts)} broadcasts ignored)")
    for k, v in sorted(counts.items()):
        print(f"  {k:28} {v}")


def cmd_check() -> int:
    bad = 0
    for f in sorted(CORPUS_DIR.glob("*.json")):
        found = leaks(f.read_text(encoding="utf-8"))
        if found:
            bad += 1
            print(f"{f.name}: {found[:3]}")
    print("corpus clean" if not bad else f"{bad} file(s) leak sensitive data")
    return 1 if bad else 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("plan")
    rec = sub.add_parser("record")
    rec.add_argument("--timeout", type=int, default=900, help="overall PowerShell timeout (s)")
    imp = sub.add_parser("import")
    imp.add_argument("raw", type=Path)
    sub.add_parser("check")
    args = ap.parse_args()
    plan = build_plan()
    if args.cmd == "plan":
        for line in numbered(plan):
            print(line)
        print(f"{len(plan)} requests", file=sys.stderr)
        return 0
    if args.cmd == "check":
        return cmd_check()
    lines = numbered(plan)
    raw = run_sender(lines, args.timeout) if args.cmd == "record" else args.raw.read_text(encoding="utf-8-sig")
    write_corpus(plan, raw)
    return cmd_check()


if __name__ == "__main__":
    sys.exit(main())
