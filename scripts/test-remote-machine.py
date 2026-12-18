#!/usr/bin/env python3
# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
# License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
# Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
"""One real turn on a real machine, with exit codes: the witness behind
`make test-remote-machine`. Speaks ACP to `bboxy450-term-remote attach`
exactly as a local bboxy450-harness seat does, so it covers the carrier, the
self-install, the remote harness and the profile's agent signed in there.

  test-remote-machine.py LINK (--via CARRIER | --fly APP) --profile NAME [--cwd DIR]

Exit 0: the agent answered the prompt with the expected word. Needs the
network and an agent signed in on the machine, so no unattended gate runs it.
"""
import argparse, json, subprocess, sys, threading, time, uuid

p = argparse.ArgumentParser()
p.add_argument("link")
p.add_argument("--via")
p.add_argument("--fly")
p.add_argument("--profile", required=True)
p.add_argument("--cwd", default="~")
p.add_argument("--timeout", type=float, default=300)
a = p.parse_args()

word = "PONG-" + uuid.uuid4().hex[:6]
swarm = "witness-" + uuid.uuid4().hex[:8]
child = subprocess.Popen(
    [a.link, "attach", *(["--fly", a.fly] if a.fly else ["--via", a.via]), "--state", f"~/.bboxy450-remote/{swarm}",
     "--swarm", swarm, "--session", "seat", "--profile", a.profile, "--cwd", a.cwd],
    stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1)
threading.Timer(a.timeout, child.kill).start()
started = time.time()

def send(id, method, params):
    child.stdin.write(json.dumps({"jsonrpc": "2.0", "id": id, "method": method, "params": params}) + "\n")
    child.stdin.flush()

text = []
def until(id):
    for line in child.stdout:
        m = json.loads(line)
        if m.get("id") == id and "method" not in m:
            if "error" in m:
                sys.exit(f"FAIL {a.profile}: {json.dumps(m['error'])[:600]}")
            return m["result"]
        if "id" in m and "method" in m:  # the agent asks; a witness allows
            options = m.get("params", {}).get("options") or [{}]
            child.stdin.write(json.dumps({"jsonrpc": "2.0", "id": m["id"], "result": {
                "outcome": {"outcome": "selected", "optionId": options[0].get("optionId")}}}) + "\n")
            child.stdin.flush()
        update = m.get("params", {}).get("update", {})
        if update.get("sessionUpdate") == "agent_message_chunk":
            text.append(update.get("content", {}).get("text", ""))
    sys.exit(f"FAIL {a.profile}: the link ended (exit {child.wait()}) after {time.time() - started:.0f}s")

info = until(send(1, "initialize", {"protocolVersion": 1, "clientCapabilities": {}}) or 1)
session = until(send(2, "session/new", {"cwd": "/nowhere", "mcpServers": []}) or 2)["sessionId"]
done = until(send(3, "session/prompt", {"sessionId": session, "prompt": [
    {"type": "text", "text": f"Reply with exactly this word and nothing else: {word}"}]}) or 3)
child.stdin.close()
answer = "".join(text)
ok = done.get("stopReason") == "end_turn" and word in answer
print(json.dumps({"profile": a.profile, "agent": info.get("agentInfo", {}).get("name"),
                  "stop": done.get("stopReason"), "answer": answer[-120:], "expected": word,
                  "seconds": round(time.time() - started, 1), "attach_exit": child.wait(), "ok": ok}))
sys.exit(0 if ok else 1)
