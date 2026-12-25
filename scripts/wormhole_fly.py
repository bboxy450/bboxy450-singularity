# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# Credit copied/adapted/translated reuse accurately. Independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Private Fly Machines for the Wormhole client driver. The caller owns test identities."""

import json
import secrets
import shutil
import subprocess
import tempfile
import time
from contextlib import contextmanager
from pathlib import Path

PROGRAMS = ("bboxy450-singularity", "bboxy450-harness", "bboxy450-term-remote")
RUN = "/run/bboxy"


def _fly(*args, cwd):
    # Never inherit the operator's terminal or forward flyctl output into test logs.
    return subprocess.run(
        ["flyctl", *args], cwd=cwd, stdin=subprocess.DEVNULL, capture_output=True,
        text=True, timeout=900 if args[0] == "deploy" else 120, check=True,
    ).stdout.strip()


@contextmanager
def fleet(directory: Path, binaries: Path, count: int):
    if type(count) is not int or not 2 <= count <= 20:
        raise ValueError("expected 2 to 20 Wormhole machines")
    identities = [directory.absolute() / str(i) / "wormhole/identity" for i in range(count)]
    for path in identities:
        if path.is_symlink() or not path.is_file() or not path.stat().st_size:
            raise ValueError(f"expected a private node identity at {path}")

    # Only the three executables enter the build context. No services or volumes.
    with tempfile.TemporaryDirectory() as tmp:
        stage = Path(tmp)
        for name in PROGRAMS:
            shutil.copyfile(binaries / name, stage / name)
        (stage / "Dockerfile").write_text(
            "FROM debian:trixie-slim\n"
            "COPY --chmod=755 bboxy450-* /usr/local/bin/\n"
            'CMD ["sh", "-ec", "umask 077 && mkdir -p /run/bboxy/wormhole && exec sleep infinity"]\n'
        )
        app = "wh-test-" + secrets.token_hex(12)
        (stage / "fly.toml").write_text(f'app = "{app}"\nprimary_region = "ord"\n')

        def fly(*args):
            return _fly(*args, cwd=stage)

        if fly("auth", "whoami") != "bboxy450@gmail.com":
            raise RuntimeError("Fly test requires the bboxy450 personal account")
        fly("apps", "create", app, "--org", "personal", "--yes")
        try:
            fly("deploy", "--app", app, "--remote-only", "--ha=false", "--yes",
                "--vm-memory", "1024")
            fly("scale", "count", str(count), "--app", app, "--region", "ord", "--yes")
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
                fly("ssh", "sftp", "put", str(identity), RUN + "/wormhole/identity",
                    "--mode", "0600", "--app", app, "--machine", machine)
                nodes.append(dict(mode="fly", host=app, machine=machine, run_dir=RUN,
                                  program="/usr/local/bin/bboxy450-term-remote"))
            yield nodes
        finally:
            fly("apps", "destroy", app, "--yes")
            if app in fly("apps", "list", "--org", "personal", "--quiet").splitlines():
                raise RuntimeError(f"Fly cleanup left {app} behind")
