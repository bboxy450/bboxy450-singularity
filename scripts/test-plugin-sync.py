#!/usr/bin/env python3
# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
# License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
# Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
"""An isolated publisher and two receivers. No operator keys or network services."""
from functools import partial
import hashlib
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import os
from pathlib import Path
import runpy
import ssl
import subprocess
import sys
import tempfile
import threading
from unittest.mock import patch


def run(root):
    channel = root / "channel"
    channel.mkdir()
    keyhome = root / "keys"
    keyhome.mkdir(mode=0o700)
    gpg = ["gpg", "--homedir", str(keyhome), "--batch", "--yes", "--pinentry-mode", "loopback",
           "--passphrase", ""]
    subprocess.run(gpg + ["--quick-generate-key", "Fixture <test@example.invalid>", "ed25519", "sign", "1d"],
                   check=True)
    ring = root / "publisher.gpg"
    ring.write_bytes(subprocess.check_output(gpg + ["--export"]))
    cert, key = root / "cert.pem", root / "key.pem"
    subprocess.run(["openssl", "req", "-new", "-x509", "-nodes", "-newkey", "ec",
                    "-pkeyopt", "ec_paramgen_curve:P-256", "-days", "1", "-subj", "/CN=localhost",
                    "-addext", "subjectAltName=IP:127.0.0.1", "-keyout", key, "-out", cert], check=True)
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.load_cert_chain(cert, key)
    name = "bboxy450-term-repo_graph-example"
    manifest = channel / "SHA256SUMS"
    def publish(data):
        pin = hashlib.sha256(data).hexdigest()
        (channel / name).write_bytes(data)
        manifest.write_text(f"{pin}  {name}\n")
        subprocess.run(gpg + ["--armor", "--detach-sign", str(manifest)], check=True)
        return pin
    with ThreadingHTTPServer(("127.0.0.1", 0), partial(SimpleHTTPRequestHandler, directory=channel)) as srv:
        srv.socket = ctx.wrap_socket(srv.socket, server_side=True)
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        url = f"https://127.0.0.1:{srv.server_port}"
        def pull(host, ok=True, plugin=name):
            home = root / host
            home.mkdir(exist_ok=True)
            env = dict(os.environ, HOME=str(home), CURL_CA_BUNDLE=str(cert), NO_PROXY="127.0.0.1",
                       PLUGIN_NAME=plugin, PLUGIN_CHANNEL=url, PLUGIN_KEYRING=str(ring))
            p = subprocess.run([sys.executable, "-I", "-B", "scripts/plugin-sync.py"],
                               env=env, capture_output=True, timeout=20)
            assert p.returncode == (0 if ok else 1), p.stderr
            return home / ".bboxy-plugin-inbox"
        try:
            first = publish(b"one")
            a = pull("a")
            prior = a / first / name
            assert prior.read_bytes() == b"one" and prior.stat().st_mode & 0o777 == 0o400
            stamp = prior.stat().st_ino
            pull("a")
            assert prior.stat().st_ino == stamp
            assert (pull("b") / first / name).read_bytes() == b"one"
            second = publish(b"two")
            manifest.write_text(manifest.read_text() + "changed")
            pull("a", False)
            assert not (a / second / name).exists()
            publish(b"two")
            (channel / name).write_bytes(b"wrong")
            pull("a", False)
            assert not (a / second / name).exists()
            (channel / name).write_bytes(b"two")
            pull("a", False, "../outside")
            assert (pull("a") / second / name).read_bytes() == b"two"
            assert prior.read_bytes() == b"one"
            assert not (root / "b" / ".bboxy-plugin-inbox" / second).exists()
            # Exercise real polls, replacing only the five-minute delay.
            third = hashlib.sha256(b"three").hexdigest()
            polls = []
            def tick(seconds):
                assert seconds == 300
                current = root / "b" / ".bboxy-plugin-inbox"
                assert (current / second / name).read_bytes() == b"two"
                polls.append(seconds)
                if len(polls) == 1:
                    publish(b"three")
                    (channel / name).write_bytes(b"corrupt")
                elif len(polls) == 2:
                    assert not (current / third / name).exists()
                    (channel / name).write_bytes(b"three")
                else:
                    assert (current / third / name).read_bytes() == b"three"
                    raise StopIteration
            main = runpy.run_path("scripts/plugin-sync.py")["main"]
            with patch.dict(os.environ, HOME=str(root / "b"), CURL_CA_BUNDLE=str(cert),
                            NO_PROXY="127.0.0.1", PLUGIN_CHANNEL=url, PLUGIN_NAME=name,
                            PLUGIN_KEYRING=str(ring)), patch.object(sys, "argv", ["plugin-sync", "--follow"]):
                try:
                    main(tick)
                except StopIteration:
                    pass
                assert len(polls) == 3
            print("PASS two receivers, idempotence, rotation, bad signature, digest and name refused, automatic recovery")
        finally:
            srv.shutdown()


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    try:
        run(root)
    finally:
        subprocess.run(["gpgconf", "--homedir", str(root / "keys"), "--kill", "gpg-agent"], check=True)
