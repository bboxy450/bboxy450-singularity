# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# Credit copied/adapted/translated reuse accurately. Independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Private Fly Machines for the Wormhole client driver. The caller owns test identities."""

import json
import secrets
import shlex
import shutil
import subprocess
import tempfile
import time
from contextlib import contextmanager
from pathlib import Path

PROGRAMS = ("bboxy450-singularity", "bboxy450-harness", "bboxy450-term-remote")
RUN = "/run/bboxy"
IDENTITY = RUN + "/wormhole/identity"
FILES = ("seed", "root", "grant.json", "revocations.jsonl")
START = f"""
umask 077
mkdir /tmp/private
git init -q /tmp/repo
nohup /usr/local/bin/bboxy450-singularity node --no-ctl --unattended \
    --test-account /tmp/private --repository /tmp/repo --run-dir {RUN} \
    </dev/null >/dev/null 2>&1 &
pid=$!
for i in $(seq 1 60); do
    kill -0 "$pid"
    if test -S {RUN}/wormhole/instance.sock; then echo "ready:$FLY_MACHINE_ID"; exit 0; fi
    sleep 1
done
exit 1
""".strip()


def _fly(*args, cwd):
    # Never inherit the operator's terminal or forward flyctl output into test logs.
    return subprocess.run(
        ["flyctl", *args], cwd=cwd, stdin=subprocess.DEVNULL, capture_output=True,
        text=True, timeout=900 if args[0] == "deploy" else 120, check=True,
    ).stdout.strip()


def _check_identities(identities):
    subjects = set()
    seeds = set()
    for identity in identities:
        if identity.is_symlink() or not identity.is_dir():
            raise ValueError(f"expected a node identity directory at {identity}")
        for name in FILES:
            path = identity / name
            if path.is_symlink() or not path.is_file() or (
                name != "revocations.jsonl" and not path.stat().st_size
            ):
                raise ValueError(f"invalid node identity file at {path}")
        seed = (identity / "seed").read_bytes()
        subject = json.loads((identity / "grant.json").read_bytes())["record"]["subject"]
        if len(seed) != 32 or len(subject) != 64 or bytes.fromhex(subject).hex() != subject:
            raise ValueError("invalid node key")
        if seed in seeds or subject in subjects:
            raise ValueError("duplicate node key")
        seeds.add(seed)
        subjects.add(subject)


@contextmanager
def fleet(directory: Path, binaries: Path, count: int):
    if type(count) is not int or not 2 <= count <= 20:
        raise ValueError("expected 2 to 20 Wormhole machines")
    identities = [directory.absolute() / str(i) / "wormhole/identity" for i in range(count)]
    _check_identities(identities)

    # Only the three executables enter the build context. No services or volumes.
    with tempfile.TemporaryDirectory() as tmp:
        stage = Path(tmp)
        for name in PROGRAMS:
            shutil.copyfile(binaries / name, stage / name)
        (stage / "Dockerfile").write_text(
            "FROM debian:trixie-slim\n"
            "RUN apt-get update && apt-get install -y --no-install-recommends git"
            " && rm -rf /var/lib/apt/lists/*\n"
            "COPY --chmod=755 bboxy450-* /usr/local/bin/\n"
            f'CMD ["sh", "-ec", "umask 077 && mkdir -p {IDENTITY} && exec sleep infinity"]\n'
        )
        app = "wh-test-" + secrets.token_hex(12)
        (stage / "fly.toml").write_text(f'app = "{app}"\nprimary_region = "iad"\n')

        def fly(*args):
            return _fly(*args, cwd=stage)

        if fly("auth", "whoami") != "bboxy450@gmail.com":
            raise RuntimeError("Fly test requires the bboxy450 personal account")
        fly("apps", "create", app, "--org", "personal", "--yes")
        try:
            fly("deploy", "--app", app, "--remote-only", "--ha=false", "--yes",
                "--vm-memory", "1024")
            fly("scale", "count", str(count), "--app", app, "--region", "iad", "--yes")
            deadline = time.monotonic() + 120
            while True:
                machines = json.loads(fly("machines", "list", "--app", app, "--json"))
                if any(m.get("config", {}).get("services") for m in machines):
                    raise RuntimeError(f"{app} unexpectedly exposes services")
                ids = {m["id"] for m in machines if m["state"] == "started"}
                if len(machines) == len(ids) == count and all(ids):
                    break
                if time.monotonic() >= deadline:
                    raise RuntimeError(f"{app} started {len(ids)} of {count} machines")
                time.sleep(2)

            nodes = []
            for machine, identity in zip(sorted(ids), identities):
                target = ("--app", app, "--machine", machine)
                for name in FILES:
                    fly("ssh", "sftp", "put", str(identity / name), f"{IDENTITY}/{name}",
                        "--mode", "0600", *target)
                try:
                    reply = fly("ssh", "console", *target, "-C", shlex.join(["sh", "-ec", START]))
                except subprocess.TimeoutExpired:
                    # Startup may have succeeded. Inspect the socket without replaying START.
                    probe = f'test -S {RUN}/wormhole/instance.sock && echo "ready:$FLY_MACHINE_ID"'
                    reply = fly("ssh", "console", *target, "-C", shlex.join(["sh", "-ec", probe]))
                if f"ready:{machine}" not in reply.splitlines():
                    raise RuntimeError(f"wrong machine or missing readiness for {machine}")
                print("ready", app, machine, flush=True)
                nodes.append(dict(mode="fly", host=app, machine=machine, run_dir=RUN,
                                  program="/usr/local/bin/bboxy450-term-remote"))
            yield nodes
        finally:
            fly("apps", "destroy", app, "--yes")
            if app in fly("apps", "list", "--org", "personal", "--quiet").splitlines():
                raise RuntimeError(f"Fly cleanup left {app} behind")
