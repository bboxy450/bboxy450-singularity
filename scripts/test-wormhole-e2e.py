# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# Credit reuse accurately. https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Black-box checks for the headless node and private instance clients."""
import json
import os
import secrets
import socket
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey

if not __debug__:
    raise RuntimeError("assertions required")
os.umask(0o077)
binary = Path(sys.argv[1]).resolve(strict=True)
remote = binary.parent / "bboxy450-term-remote"
count = int(sys.argv[2])
assert 2 <= count <= 20
cloud = len(sys.argv) == 4
MIRROR_SWARM = "01ARZ3NDEKTSV4RRFFQ69G5FAV"


def cli(*args):
    return subprocess.check_output([remote, *args], text=True, timeout=10).strip()


def exchange(path, request):
    with socket.socket(socket.AF_UNIX) as s:
        s.settimeout(7)
        s.connect(str(path))
        s.sendall(json.dumps(request).encode() + b"\n")
        with s.makefile("rb") as r:
            frame = r.readline(1048576)
            if not frame:
                raise EOFError(f"{path.name} closed during {request.get('method', 'hello')}")
            return json.loads(frame)


def stop(proc):
    if proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(timeout=15)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
            raise


def start(args, home, env):
    out = stack.enter_context((home / "log").open("ab"))
    proc = subprocess.Popen(args, cwd=home, env=env, stdin=subprocess.DEVNULL,
                            stdout=out, stderr=out)
    stack.callback(stop, proc)
    return proc


def node(home):
    env = dict(HOME=str(home), PATH=f"{binary.parent}:/usr/bin:/bin",
               SHELL="/bin/sh", BBOXY_RUN_DIR=str(home))
    subprocess.run(["git", "init", "-q", home], env=env, check=True)
    return start([binary, "node", "--no-ctl", "--run-dir", home, "--repository", home,
                  "--unattended", "--test-account", home/"test"], home, env)


def local(i):
    home = root / str(i)
    proc = node(home)
    sock = home / "wormhole/instance.sock"
    deadline = time.monotonic() + 15
    while not sock.is_socket():
        assert proc.poll() is None and time.monotonic() < deadline, (i, proc.returncode)
        time.sleep(.05)
    for bad in [dict(type="hello", version=9), dict(type="hello", version=1, client={}),
                dict(request=dict(method="summary"))]:
        assert exchange(sock, bad).get("error")
    return dict(mode="local", run_dir=str(home), program=str(remote))


def check_phones(home, pin):
    phone = home / "phone"
    phone.mkdir(mode=0o700)
    (phone / "loopback").touch()
    token = secrets.token_hex(32)
    (phone / "token").write_text(token)
    desktop = node(home)
    deadline = time.monotonic() + 15
    link = phone / "pair-url"
    while not link.exists() or not link.stat().st_size:
        assert desktop.poll() is None and time.monotonic() < deadline, "phone door unavailable"
        time.sleep(.05)
    pair = parse_qs(urlsplit(link.read_text().strip()).query)
    ip, port = pair["host"][0].rsplit(":", 1)
    assert ip == "127.0.0.1" and pair["token"] == [token]
    key = pair["desktop"][0]
    public = Ed25519PublicKey.from_public_bytes(bytes.fromhex(key))

    def rpc(stream, message):
        stream.write(json.dumps(message).encode() + b"\n")
        return json.loads(stream.readline(1048576))

    with ExitStack() as sessions:
        phones = []
        for slot in ("01ARZ3NDEKTSV4RRFFQ69G5FAW", "01ARZ3NDEKTSV4RRFFQ69G5FAX"):
            sock = sessions.enter_context(socket.create_connection((ip, int(port)), timeout=8))
            stream = sessions.enter_context(sock.makefile("rwb", buffering=0))
            nonce = secrets.token_hex(32)
            proof = rpc(stream, dict(challenge=dict(nonce=nonce, mirror=1)))["proof"]
            assert proof["desktop"] == key and proof["mirror"] == 1
            public.verify(bytes.fromhex(proof["signature"]), f"bboxy-phone-mirror/1:{nonce}".encode())
            hello = rpc(stream, dict(hello=dict(token=token, device="fixture", mirror=1, slot=slot)))
            assert hello["hello"]["desktop"] == key and hello["hello"]["mirror"] == 1
            phones.append(stream)
        # Query the first slot after the second connects to detect accidental eviction.
        for index, stream in enumerate(phones):
            route = dict(machine="m0", swarm=MIRROR_SWARM)
            for number, request in enumerate([dict(method="routes"), dict(method="summary", **route),
                                               dict(method="questions", node=pin, **route)]):
                request["id"] = f"01ARZ3NDEKTSV4RRFFQ69G5F{index}{number}"
                reply = rpc(stream, dict(mirror=request))["mirror"]
                assert reply["id"] == request["id"] and reply["desktop"] == key
                assert reply["stale"] is False and "error" not in reply
                if number == 0:
                    assert reply["routes"] == [route]
                else:
                    assert reply["node"] == pin and reply["swarm"] == MIRROR_SWARM
                    assert isinstance(reply["seats" if number == 1 else "questions"], list)
    print("two phone slots verified a pinned desktop and scoped node", flush=True)


class Client:
    def __init__(self, i, desktop):
        self.i = i
        self.home = root / desktop
        self.name = f"m{i}"
        self.base = self.home / "wormhole"
        self.pin = pins[i]
        path = self.base / "machines" / self.name
        self.key = cli("provision", issuer, "client", desktop, "view,answer,control", "-", path)
        config = self.home / (self.name + ".json")
        route = configs[i].copy()
        if desktop == "desktop" and i == 0:
            cli("provision", issuer, "client", "mirror", "view,answer", MIRROR_SWARM,
                path / "groups" / MIRROR_SWARM)
            route["mirrors"] = [MIRROR_SWARM]
        config.write_text(json.dumps(route))
        cli("pair", self.home, self.name, self.pin, config)
        env = dict(PATH=os.environ["PATH"], HOME=os.environ["HOME"]) if cloud else dict(
            HOME=str(self.home), PATH="/usr/bin:/bin")
        self.proc = start([remote, "instance-client", "--run-dir", self.home,
                           "--machine", self.name], self.home, env)

    def call(self, method, phone=False, **kwargs):
        cap = (self.base / "hosts" / (self.name + ".cap")).read_text()
        request = dict(local_cap=cap, method=method, node=self.pin)
        request.update(kwargs)
        folder = "phones" if phone else "hosts"
        try:
            return exchange(self.base / folder / (self.name + ".sock"), request)
        except (EOFError, ConnectionResetError):
            print("client", self.name, folder, "exit", self.proc.poll(), flush=True)
            raise

    def ready(self):
        deadline = time.monotonic() + (90 if cloud else 15)
        reply = {}
        while self.proc.poll() is None and time.monotonic() < deadline:
            try:
                reply = self.call("summary")
                if "seats" in reply:
                    assert reply["node"] == self.pin and reply["epoch"]
                    assert isinstance(reply["swarms"], list)
                    return reply
            except (FileNotFoundError, ConnectionRefusedError):
                pass
            time.sleep(.2)
        raise AssertionError((self.name, self.proc.poll(), reply.get("error")))


with ExitStack() as stack:
    root = Path(stack.enter_context(tempfile.TemporaryDirectory(dir="/tmp", prefix="wh")))
    issuer = root / "issuer"
    pins = [cli("provision", issuer, "node", f"node{i}", "view", "-",
                root / str(i) / "wormhole/identity") for i in range(count)]
    assert len(set(pins)) == count and all(len(pin) == 64 for pin in pins)
    if cloud:
        from wormhole_fly import fleet
        configs = stack.enter_context(fleet(root, Path(sys.argv[3]), count))
        assert len({cfg["machine"] for cfg in configs}) == count
    else:
        configs = [local(i) for i in range(count)]
    clients = [Client(i, "desktop") for i in range(count)]
    laptop = Client(0, "laptop")
    with ThreadPoolExecutor(max_workers=count+1) as pool:
        pages = list(pool.map(Client.ready, clients + [laptop]))
    assert {page["node"] for page in pages} == set(pins)
    assert pages[0]["epoch"] == pages[-1]["epoch"]
    print("distinct authenticated nodes", count, "simultaneous clients", count + 1, flush=True)
    first = clients[0]
    check_phones(first.home, first.pin)
    # One incomplete local frame must leave every other authenticated link responsive.
    with socket.socket(socket.AF_UNIX) as stalled:
        stalled.connect(str(first.base / "hosts/m0.sock"))
        stalled.sendall(b'{')
        started = time.monotonic()
        healthy = clients[1:] + [laptop]
        with ThreadPoolExecutor(max_workers=len(healthy)) as pool:
            replies = list(pool.map(lambda c: c.call("summary"), healthy))
        elapsed = time.monotonic() - started
        assert [r["node"] for r in replies] == [c.pin for c in healthy]
        assert cloud or elapsed < 2, elapsed
        print("healthy links", len(healthy), "latency seconds", round(elapsed, 3))
    mirror = dict(phone=True, swarm=MIRROR_SWARM, slot="01ARZ3NDEKTSV4RRFFQ69G5FAW",
                  slot_epoch="01ARZ3NDEKTSV4RRFFQ69G5FAX")
    scoped = first.call("summary", **mirror)
    assert scoped["node"] == pins[0]
    assert all(row["swarm"] == MIRROR_SWARM for row in scoped["seats"])
    for method in ("take", "input", "resize", "harness", "steer", "spawn"):
        assert first.call(method, **mirror).get("error")
    assert first.call("summary", **dict(mirror, swarm=mirror["slot"])).get("error")
    for args in [dict(local_cap="invalid"), dict(node=pins[1])]:
        assert first.call("summary", **args).get("error")
    for verb in ["spawn", "harness", "claim_gui"]:
        assert first.call(verb).get("error")
    for c in clients + [laptop]:
        assert c.call("summary")["seats"] == pages[c.i]["seats"]
        assert "questions" in c.call("questions")
    if not cloud:
        cli("revoke", issuer, first.key, root / "0/wormhole/identity")
        assert first.call("summary").get("error")
        assert laptop.call("summary")["node"] == pins[0]
    else:
        assert first.call("disconnect")["disconnected"]
        first.proc.wait(timeout=10)
    assert laptop.call("summary")["epoch"] == pages[0]["epoch"]
    assert clients[-1].call("summary")["node"] == pins[-1]
    for c in clients[1:] + [laptop]:
        assert c.call("disconnect")["disconnected"]
        assert c.proc.wait(timeout=10) == 0
print("PASS", "Fly" if cloud else "local", count, "isolation, refusal, continuity and cleanup")
