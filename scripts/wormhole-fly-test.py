# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# Credit copied/adapted/translated reuse accurately. Independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Offline Fly lifecycle checks. No account, CLI or network required."""

import json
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
            path = self.root / str(i) / "wormhole"
            path.mkdir(parents=True)
            (path / "identity").write_text(str(i))
        self.app = None
        self.uploads = {}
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
                self.assertEqual(args[4:7], ("/run/bboxy/wormhole/identity", "--mode", "0600"))
                self.uploads[args[args.index("--machine") + 1]] = Path(args[3])
            else:
                raise AssertionError(args)

    def test_private_nodes(self):
        for count in (2, 20):
            with fixture.fleet(self.root, self.root, count) as nodes:
                self.assertEqual(len(nodes), count)
                for i, node in enumerate(nodes):
                    self.assertEqual(node["host"], self.app)
                    self.assertEqual(node["program"], "/usr/local/bin/bboxy450-term-remote")
                    self.assertEqual(self.uploads[node["machine"]],
                                     self.root / str(i) / "wormhole/identity")
            self.assertEqual(self.calls[-2:], ["apps destroy", "apps list"])

    def test_wrong_account_creates_nothing(self):
        self.failure = "account"
        with self.assertRaisesRegex(RuntimeError, "personal account"):
            with fixture.fleet(self.root, self.root, 2):
                self.fail("unexpected fleet")
        self.assertEqual(self.calls, ["auth whoami"])

    def test_cleanup_boundaries(self):
        for failure in ("apps create", "deploy --app", "ssh sftp", "driver", "leak"):
            self.calls.clear()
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
