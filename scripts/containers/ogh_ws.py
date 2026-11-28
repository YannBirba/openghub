#!/usr/bin/env python3
"""Client WebSocket minimal (bibliothèque standard seule) pour l'API de
l'agent dans les conteneurs de test : ogh_ws.py PORT VERB PATH [JSON]."""
import base64, json, os, socket, struct, sys

def frame(text):
    data = text.encode()
    head = bytes([0x81])
    n = len(data)
    if n < 126:
        head += bytes([0x80 | n])
    elif n < 65536:
        head += bytes([0x80 | 126]) + struct.pack(">H", n)
    else:
        head += bytes([0x80 | 127]) + struct.pack(">Q", n)
    mask = os.urandom(4)
    return head + mask + bytes(b ^ mask[i % 4] for i, b in enumerate(data))

def read_exact(s, n):
    out = b""
    while len(out) < n:
        chunk = s.recv(n - len(out))
        if not chunk:
            raise EOFError
        out += chunk
    return out

def read_frame(s):
    b1, b2 = read_exact(s, 2)
    n = b2 & 0x7F
    if n == 126:
        n = struct.unpack(">H", read_exact(s, 2))[0]
    elif n == 127:
        n = struct.unpack(">Q", read_exact(s, 8))[0]
    return b1 & 0x0F, read_exact(s, n)

def call(port, verb, path, payload=None):
    s = socket.create_connection(("127.0.0.1", port), timeout=10)
    key = base64.b64encode(os.urandom(16)).decode()
    s.sendall((f"GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
               f"Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Protocol: json\r\n\r\n").encode())
    resp = b""
    while b"\r\n\r\n" not in resp:
        resp += s.recv(1)
    msg = {"msg_id": "1", "verb": verb, "path": path}
    if payload is not None:
        msg["payload"] = payload
    s.sendall(frame(json.dumps(msg)))
    while True:
        op, data = read_frame(s)
        if op == 1:
            r = json.loads(data)
            if r.get("msgId") == "1":
                return r

if __name__ == "__main__":
    port, verb, path = int(sys.argv[1]), sys.argv[2], sys.argv[3]
    payload = json.loads(sys.argv[4]) if len(sys.argv) > 4 else None
    r = call(port, verb, path, payload)
    print(r.get("result", {}).get("code"), json.dumps(r.get("payload"))[:300])
