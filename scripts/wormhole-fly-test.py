# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# Credit copied/adapted/translated reuse accurately. Independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Offline Fly lifecycle checks. No account, CLI or network required."""

import json
import shlex
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import wormhole_fly as fixture


class FleetTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        for name in fixture.PROGRAMS:
            (self.root / name).write_text(name)
        (self.root / "root-secret").write_text("never stage me")
        for i in range(20):
            path = self.root / str(i) / "wormhole/identity"
            path.mkdir(parents=True, mode=0o700)
            (path / "seed").write_bytes(bytes([i]) * 32)
            (path / "root").write_text("ab" * 32)
            (path / "grant.json").write_text(json.dumps({"record": {"subject": f"{i:064x}"}}))
            (path / "revocations.jsonl").touch()
            (path / "root.seed").write_text("never upload")
        self.app = None
        self.uploads = {}
        self.started = []
        self.failure = None
        self.calls = []
        fake = patch.object(fixture, "_fly", self.fly)
        fake.start()
        self.addCleanup(fake.stop)

    def fly(self, *args, cwd):
        cmd = " ".join(args[:2])
        self.calls.append(cmd)
        if cmd == self.failure:
            raise RuntimeError(cmd)
        if cmd == "auth whoami":
            return "other" if self.failure == "account" else "bboxy450@gmail.com"
        if cmd == "apps create":
            self.assertEqual(args[3:], ("--org", "personal", "--yes"))
            self.app = args[2]
        elif cmd == "apps destroy":
            self.assertEqual(args[2:], (self.app, "--yes"))
        elif cmd == "apps list":
            return self.app if self.failure == "leak" else "another-app"
        else:
            self.assertEqual(args[args.index("--app") + 1], self.app)
            if args[0] == "deploy":
                self.assertEqual({p.name for p in cwd.iterdir()},
                                 {*fixture.PROGRAMS, "Dockerfile", "fly.toml"})
                self.assertNotIn("service", (cwd / "fly.toml").read_text())
            elif cmd == "scale count":
                self.count = int(args[2])
            elif cmd == "machines list":
                return json.dumps([dict(id=str(i), state="started") for i in range(self.count)])
            elif cmd == "ssh sftp":
                self.assertEqual(args[2], "put")
                path = Path(args[3])
                self.assertEqual(args[4:7], (f"/run/bboxy/wormhole/identity/{path.name}", "--mode", "0600"))
                machine = args[args.index("--machine") + 1]
                self.uploads.setdefault(machine, []).append(path)
            elif cmd == "ssh console":
                machine = args[args.index("--machine") + 1]
                self.assertEqual(len(self.uploads[machine]), 4)
                shell, flags, script = shlex.split(args[args.index("-C") + 1])
                self.assertEqual((shell, flags), ("sh", "-ec"))
                if script.startswith("test -S "):
                    self.assertEqual(script, 'test -S /run/bboxy/wormhole/instance.sock && echo "ready:$FLY_MACHINE_ID"')
                    return "ready:" + machine if self.failure == "lost" else ""
                for part in ("umask 077", "git init -q /tmp/repo", "node --no-ctl --unattended",
                             "--test-account /tmp/private", "--repository /tmp/repo",
                             "--run-dir /run/bboxy", "seq 1 60", "test -S /run/bboxy/wormhole/instance.sock"):
                    self.assertIn(part, script)
                self.assertIn("$FLY_MACHINE_ID", script)
                self.started.append(machine)
                if self.failure in ("lost", "absent"):
                    raise subprocess.TimeoutExpired(args, 120)
                return "ready:" + ("other" if self.failure == "alias" else machine)
            else:
                raise AssertionError(args)

    def test_lost_start_reply_checks_socket_without_restarting(self):
        self.failure = "lost"
        with fixture.fleet(self.root, self.root, 2) as nodes:
            self.assertEqual(self.started, [node["machine"] for node in nodes])
        self.assertEqual(self.calls.count("ssh console"), 4)

    def test_lost_start_without_socket_tears_down(self):
        self.failure = "absent"
        with self.assertRaisesRegex(RuntimeError, "missing readiness"):
            with fixture.fleet(self.root, self.root, 2):
                self.fail("missing socket accepted")
        self.assertEqual(len(self.started), 1)
        self.assertEqual(self.calls[-2:], ["apps destroy", "apps list"])

    def test_wrong_machine_tears_down_fleet(self):
        self.failure = "alias"
        with self.assertRaisesRegex(RuntimeError, "wrong machine"):
            with fixture.fleet(self.root, self.root, 2):
                self.fail("aliased fleet accepted")
        self.assertEqual(self.calls[-2:], ["apps destroy", "apps list"])

    def test_private_nodes(self):
        for count in (2, 20):
            self.uploads.clear()
            self.started.clear()
            with fixture.fleet(self.root, self.root, count) as nodes:
                self.assertEqual(self.started, [node["machine"] for node in nodes])
                self.assertEqual(len(nodes), count)
                for i, node in enumerate(nodes):
                    self.assertEqual(node["host"], self.app)
                    self.assertEqual(node["program"], "/usr/local/bin/bboxy450-term-remote")
                    identity = self.root / str(i) / "wormhole/identity"
                    self.assertCountEqual(self.uploads[node["machine"]], [
                        identity / name for name in ("seed", "root", "grant.json", "revocations.jsonl")
                    ])
            self.assertEqual(self.calls[-2:], ["apps destroy", "apps list"])

    def test_duplicate_keys_rejected_before_creation(self):
        first, second = [self.root / str(i) / "wormhole/identity" for i in range(2)]
        for name in ("seed", "grant.json"):
            original = (second / name).read_bytes()
            (second / name).write_bytes((first / name).read_bytes())
            with self.assertRaisesRegex(ValueError, "duplicate node key"):
                with fixture.fleet(self.root, self.root, 2):
                    self.fail("unexpected fleet")
            (second / name).write_bytes(original)
        self.assertEqual(self.calls, [])

    def test_wrong_account_creates_nothing(self):
        self.failure = "account"
        with self.assertRaisesRegex(RuntimeError, "personal account"):
            with fixture.fleet(self.root, self.root, 2):
                self.fail("unexpected fleet")
        self.assertEqual(self.calls, ["auth whoami"])

    def test_cleanup_boundaries(self):
        for failure in ("apps create", "deploy --app", "ssh sftp", "ssh console", "driver", "leak"):
            self.calls.clear()
            self.uploads.clear()
            self.failure = failure
            with self.assertRaisesRegex(RuntimeError, "left .* behind" if failure == "leak" else failure):
                with fixture.fleet(self.root, self.root, 2):
                    if failure == "driver":
                        raise RuntimeError("driver")
            if failure == "apps create":
                self.assertNotIn("apps destroy", self.calls)
            else:
                self.assertEqual(self.calls[-2:], ["apps destroy", "apps list"])


if __name__ == "__main__":
    unittest.main()
