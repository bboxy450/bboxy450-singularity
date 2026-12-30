# bboxy450-singularity https://github.com/bboxy450/bboxy450-singularity
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Keep credit attached https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Private ACP adapter. Each local profile is bound to one Make target."""
from pathlib import Path
import json
import os
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve()
ROOT = HERE.parents[2]
OUT = ROOT / "target/live"
JOBS = {"Desktop": "live-desktop", "Image": "live-image", "Boot": "live-boot"}


def handle(role):
    target = JOBS[role]
    used = False
    for line in sys.stdin:
        req = json.loads(line)
        if "id" not in req:
            continue
        method = req["method"]
        if method == "initialize":
            result = {"protocolVersion": 1, "agentCapabilities": {}}
        elif method == "session/new":
            result = {"sessionId": role}
        elif method == "session/prompt" and not used:
            used = True
            assert any(f"Task Singularity_{role}." in b.get("text", "")
                       for b in req["params"]["prompt"])
            log = OUT / (target + ".log")
            with log.open("wb") as out:
                proc = subprocess.run(["make", target], cwd=ROOT, stdout=out, env=dict(os.environ, HOME=sys.argv[2], PATH=sys.argv[3]),
                                      stderr=subprocess.STDOUT, timeout=3600)
            if proc.returncode:
                print(json.dumps({"jsonrpc": "2.0", "id": req["id"], "error": {
                    "code": -32603, "message": f"{target} exited {proc.returncode}, see {log.name}"}}), flush=True)
                continue
            update = {"sessionUpdate": "agent_message_chunk",
                      "content": {"type": "text", "text": f"{target} exited 0. See {log.name}."}}
            print(json.dumps({"jsonrpc": "2.0", "method": "session/update",
                              "params": {"sessionId": role, "update": update}}), flush=True)
            result = {"stopReason": "end_turn"}
        else:
            raise ValueError(method)
        print(json.dumps({"jsonrpc": "2.0", "id": req["id"], "result": result}), flush=True)


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="eden-", dir="/tmp") as tmp:
        home = Path(tmp)
        profiles = home / ".bboxy450-harness/profiles"
        profiles.mkdir(parents=True)
        for role, name in JOBS.items():
            cmd = [sys.executable, "-I", str(HERE), role, str(Path.home()), os.environ["PATH"]]
            (profiles / (name + ".md")).write_text(
                f"---\nname: {role}\nprovider: acp-agent\nagent:\n  command: {json.dumps(cmd)}\n---\n")
        with (OUT / "events.jsonl").open("w") as ir:
            subprocess.run([os.environ.get("EDEN", "e-den"), str(HERE.with_name("Singularity.den")), "--json"],
                           env=dict(os.environ, HOME=tmp), cwd=tmp, stdout=ir, check=True)


if __name__ == "__main__":
    if len(sys.argv) == 1:
        main()
    else:
        handle(sys.argv[1])
