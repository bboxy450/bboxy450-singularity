# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# Credit reuse accurately. https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Black-box checks for the headless node and private instance clients."""
import json
import os
import socket
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
from pathlib import Path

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
            return json.loads(r.readline(1048576))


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


def local(i):
    home = root / str(i)
    env = dict(HOME=str(home), PATH=f"{binary.parent}:/usr/bin:/bin",
               SHELL="/bin/sh", BBOXY_RUN_DIR=str(home))
    subprocess.run(["git", "init", "-q", home], env=env, check=True)
    proc = start([binary, "node", "--no-ctl", "--run-dir", home, "--repository", home,
                  "--unattended", "--test-account", home/"test"], home, env)
    sock = home / "wormhole/instance.sock"
    deadline = time.monotonic() + 15
    while not sock.is_socket():
        assert proc.poll() is None and time.monotonic() < deadline, (i, proc.returncode)
        time.sleep(.05)
    for bad in [dict(type="hello", version=9), dict(type="hello", version=1, client={}),
                dict(request=dict(method="summary"))]:
        assert exchange(sock, bad).get("error")
    return dict(mode="local", run_dir=str(home), program=str(remote))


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
        return exchange(self.base / folder / (self.name + ".sock"), request)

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
