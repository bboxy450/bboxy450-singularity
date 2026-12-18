#!/usr/bin/python3
# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
# License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
# Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md

"""Private Claude fixture that feeds cartridges through admitted seat MCP."""
import base64
import json
import os
from pathlib import Path
import select
import subprocess
import sys
import time

root = Path(os.environ["HOME"]).parent
repository = root / "repository"
args = sys.argv[1:]
config = Path(args[args.index("--mcp-config") + 1])
server = json.loads(config.read_text())["mcpServers"]["bboxy"]


def cartridge(frame, width=80, height=40):
    # (module (import "bboxy" "sky" (func (param i32)))
    #   (memory (export "memory") 1) (func (export "frame") (param f32) ...))
    # All fixture section sizes and indices fit in one unsigned LEB128 byte.
    def section(code, data):
        assert len(data) < 128
        return bytes([code, len(data)]) + bytes(data)

    body = bytes([0]) + frame + bytes([0x0b])
    return b"\0asm\x01\0\0\0" + b"".join([
        section(1, [3, 0x60, 1, 0x7f, 0, 0x60, 1, 0x7d, 0, 0x60, 1, 0x7f, 1, 0x7f]),
        section(2, b"\x02\x05bboxy\x03sky\x00\x00\x05bboxy\x03key\x00\x02"),
        section(3, [1, 1]),
        section(5, [1, 0, 1]),
        section(7, b"\x02\x06memory\x02\x00\x05frame\x00\x02"),
        section(10, bytes([1, len(body)]) + body),
        section(0, b"\x05bboxy" + json.dumps({"w": width, "h": height}).encode()),
    ])


def wait_for(path):
    deadline = time.monotonic() + 90
    while not path.exists():
        assert time.monotonic() < deadline, f"fixture did not receive {path.name}"
        time.sleep(0.02)


def publish(path, value):
    temporary = path.with_suffix(".tmp")
    temporary.write_text(json.dumps(value))
    temporary.replace(path)


def send(client, value):
    client.stdin.write(json.dumps({"jsonrpc": "2.0", **value}) + "\n")
    client.stdin.flush()


def responses(client):
    # Read the pipe directly so two messages in one OS read share the buffer.
    pending = bytearray()

    def receive(number):
        deadline = time.monotonic() + 12
        while True:
            while b"\n" not in pending:
                remaining = deadline - time.monotonic()
                if remaining <= 0 or not select.select([client.stdout], [], [], remaining)[0]:
                    raise TimeoutError(f"MCP call {number} timed out")
                chunk = os.read(client.stdout.fileno(), 65536)
                if not chunk:
                    raise EOFError(f"MCP closed before answering {number}")
                pending.extend(chunk)
            end = pending.index(b"\n")
            reply = json.loads(pending[:end])
            del pending[:end + 1]
            if "id" not in reply and "method" in reply:
                continue
            assert reply.get("id") == number and "error" not in reply, reply
            return reply["result"]

    return receive


def exercise(client):
    receive = responses(client)
    send(client, {"id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "wasm-artifacts-fixture", "version": "1"},
    }})
    receive(1)
    send(client, {"method": "notifications/initialized"})
    number = 1

    def call(name, arguments, error=None):
        nonlocal number
        bits = (time.time_ns() // 1_000_000 << 80) | int.from_bytes(os.urandom(10), "big")
        alphabet = "0123456789ABCDEFGHJKMNPQRSTVWXYZ"
        operation = "".join(alphabet[(bits >> (5 * i)) & 31] for i in range(25, -1, -1))
        deadline = time.monotonic() + 12
        while True:
            number += 1
            send(client, {"id": number, "method": "tools/call", "params": {
                "name": name, "arguments": arguments, "_meta": {"bboxy450/op_id": operation},
            }})
            reply = receive(number)
            data = reply["structuredContent"]
            if data.get("error", {}).get("code") not in {"workspace_pending", "provider_busy"}:
                break
            assert time.monotonic() < deadline, reply
            time.sleep(0.05)
        if error:
            assert reply["isError"] and data["error"]["code"] == error, reply
        else:
            assert not reply["isError"], reply
        return reply

    def store(name, wasm, error=None):
        path = f"{name}.wasm"
        (repository / path).write_bytes(wasm)
        return call("artifact_store", {"source_path": path, "media_type": "application/wasm"},
                    error)["structuredContent"]

    number += 1
    send(client, {"id": number, "method": "tools/list", "params": {}})
    catalogue = {tool["name"]: tool for tool in receive(number)["tools"]}
    for name, example in [("artifact_orient", "artifact_update"), ("artifact_wasm_orient", "[Play")]:
        assert catalogue[name]["annotations"]["readOnlyHint"], name
        guide = call(name, {})["structuredContent"]["guide"]
        assert example in guide, (name, guide)

    # i32.const 0xff0000 / 0x0000ff, then call $sky.
    red = bytes.fromhex("41 80 80 fc 07 10 00")
    blue = bytes.fromhex("41 ff 01 10 00")
    one = store("original", cartridge(red))
    assert one["revision"] == 1 and one["media_type"] == "application/wasm", one
    assert f"[Play](artifact:{one['id']})" in one["display_hint"], one
    store("malformed", b"\0asm broken", "artifact_image_refused")
    failed = [
        store("trap", cartridge(bytes([0]))),
        store("loop", cartridge(bytes.fromhex("03 40 0c 00 0b"))),
        store("oversized", cartridge(red, 4096, 4096)),
    ]
    assert all(row["reference"].startswith("![[artifact:") for row in [one, *failed])
    for filename, references in [
        ("wasm-stills", [one["reference"], one["snapshot_reference"]]),
        ("wasm-failures", [row["snapshot_reference"] for row in failed]
         + [one["snapshot_reference"], one["reference"]]),
    ]:
        call("knowledge_write", {
            "path": f"notes/{filename}.md", "frontmatter": {"type": "note", "title": filename},
            "body": "# Cartridge frames\n\n" + "\n\n".join(references) + "\n",
        })
    # Hold Enter to paint blue. A static preview can only paint red.
    interactive = store("interactive", cartridge(bytes.fromhex("41 0d 10 01 04 40") + blue + bytes([5]) + red + bytes([11])))
    call("knowledge_write", {
        "path": "notes/play-inline.md", "frontmatter": {"type": "note", "title": "Inline cartridge"},
        "body": "[Play](artifact:" + interactive["id"] + ")",
    })
    call("knowledge_write", {
        "path": "notes/feed.md", "frontmatter": {"type": "note", "title": "Document feed witness"},
        "body": (root / "feed-source.txt").read_text(),
    })
    publish(root / "wasm-ready.json", {"one": one, "failed": failed, "interactive": interactive})
    wait_for(root / "wasm-update")
    (repository / "updated.wasm").write_bytes(cartridge(blue))
    call("artifact_update", {
        "id": one["id"], "expected_revision": 1, "source_path": "malformed.wasm",
    }, "artifact_image_refused")
    updated = call("artifact_update", {
        "id": one["id"], "expected_revision": 1, "source_path": "updated.wasm",
    })["structuredContent"]
    assert updated["revision"] == 2 and updated["media_type"] == "application/wasm", updated
    call("artifact_update", {
        "id": one["id"], "expected_revision": 1, "source_path": "original.wasm",
    }, "artifact_conflict")
    publish(root / "wasm-updated.json", updated)

    wait_for(root / "wasm-export.json")
    export = json.loads((root / "wasm-export.json").read_text())
    reply = call("canvas_read", {"id": export["id"], "image": True})
    entries = reply["structuredContent"]["image"]["artifacts"]
    live, pinned = one["id"], f'{one["id"]}:1'
    assert set(entries) == {live, pinned}, reply["structuredContent"]["image"]
    assert entries[live]["pin"] == f'artifact:{one["id"]}:2', entries
    assert entries[pinned]["pin"] == f'artifact:{one["id"]}:1', entries
    png = next(item["data"] for item in reply["content"] if item["type"] == "image")
    (root / "wasm-export.png").write_bytes(base64.b64decode(png, validate=True))
    publish(root / "wasm-exported.json", reply["structuredContent"]["image"])

    # A new registration can contain identical bytes to a previous revision.
    for expected, source, checkpoint in [(2, "original.wasm", "return"), (3, "trap.wasm", "trap")]:
        wait_for(root / f"wasm-register-{checkpoint}")
        revision = call("artifact_update", {
            "id": one["id"], "expected_revision": expected, "source_path": source,
        })["structuredContent"]
        assert revision["id"] == one["id"] and revision["revision"] == expected + 1
        publish(root / f"wasm-registered-{checkpoint}.json", revision)



try:
    wait_for(root / "wasm-start")
    with subprocess.Popen([server["command"], *server["args"]], env={**os.environ, **server.get("env", {})},
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as client:
        try:
            exercise(client)
        finally:
            client.stdin.close()
            try:
                client.wait(timeout=5)
            except subprocess.TimeoutExpired:
                client.kill()
                client.wait()
except Exception as error:
    publish(root / "wasm-error.json", {"error": repr(error)})
    raise
