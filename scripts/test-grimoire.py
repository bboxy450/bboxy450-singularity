# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# License: https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE
# Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Unattended witnesses for the compiled Den step interface."""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from grimoire import Grimoire, Replay


def step(name, gives, *needs):
    return dict(name=name, run=name, needs=list(needs), gives=[gives], check="verify")


def accept(inputs, outputs):
    return True


class GrimoireTests(unittest.TestCase):
    def test_changed_mesh_and_wrong_profile(self):
        mesh = {"vertices": [1]}
        profile = {"printer": "A"}
        steps = [step("Mesh", "mesh"), step("Profile", "profile"),
                 step("Slice", "job", "Mesh.mesh", "Profile.profile")]
        steps[-1]["check"] = "matches"
        handlers = {"Mesh": lambda _: {"mesh": mesh},
                    "Profile": lambda _: {"profile": profile},
                    "Slice": lambda data: {"job": [data["Mesh.mesh"], "B"]}}
        checks = {"verify": accept, "matches": lambda i, o:
                  o["job"] == [i["Mesh.mesh"], i["Profile.profile"]["printer"]]}
        book = Grimoire(steps, handlers, checks)
        book.run("Mesh")
        self.assertEqual(book.ready(), ["Profile"])
        with self.assertRaises(ValueError):
            book.run("Slice")
        book.run("Profile")
        with self.assertRaises(ValueError):
            book.run("Slice")
        self.assertEqual(book.receipts[-1]["status"], "failed")
        self.assertEqual([a["node"] for a in book.artifacts()], ["Mesh.mesh", "Profile.profile"])
        profile["printer"] = "B"
        book.invalidate("Profile")
        book.run("Profile")
        first = book.run("Slice")
        old = book.receipts[-1]
        item = book.artifact("Slice.job")
        edge, profile_edge = item["parents"]
        self.assertEqual(book.artifact(*edge)["answer"], mesh)
        self.assertEqual(book.artifact(*profile_edge)["answer"], profile)
        item["answer"].clear()
        self.assertEqual(book.artifact("Slice.job")["answer"], first["job"])
        mesh["vertices"].append(2)
        self.assertEqual(first["job"][0]["vertices"], [1])
        book.invalidate("Mesh")
        self.assertEqual(book.ready(), ["Mesh"])
        self.assertEqual([a["node"] for a in book.artifacts()], ["Profile.profile"])
        with self.assertRaises(ValueError):
            book.artifact("Slice.job")
        book.run("Mesh")
        self.assertEqual(book.run("Slice")["job"][0], mesh)
        with self.assertRaises(ValueError):
            book.artifact(*edge)
        self.assertNotEqual(old["snapshot"], book.receipts[-1]["snapshot"])

    def test_video_edit_preserves_independent_audio_and_runs_child(self):
        child = Grimoire([step("Encode", "clip")], {"Encode": lambda _: {"clip": 1}},
                         {"verify": accept})
        book = Grimoire([step("Cut", "clip"), step("Sound", "audio"),
                         step("Mix", "movie", "Cut.clip", "Sound.audio"),
                         step("Preview", "frame", "Mix.movie")],
                        {"Cut": lambda _: child.run("Encode"),
                         "Sound": lambda _: {"audio": 2},
                         "Mix": lambda i: {"movie": sum(i.values())},
                         "Preview": lambda i: {"frame": i["Mix.movie"]}},
                        {"verify": accept})
        for name in ("Cut", "Sound", "Mix", "Preview"):
            book.run(name)
        book.invalidate("Cut")
        self.assertEqual([r["status"] for r in book.receipts],
                         ["invalid", "passed", "invalid", "invalid"])
        self.assertEqual(book.ready(), ["Cut"])

    def test_stale_completion_after_identical_rebuild(self):
        def late(inputs):
            self.assertEqual([a["node"] for a in book.artifacts()], ["Source.x"])
            book.invalidate("Source")
            book.run("Source")
            self.assertEqual(book.run("Use"), {"y": 2})
            return {"y": 1}

        calls = iter([late, lambda _: {"y": 2}])
        book = Grimoire([step("Source", "x"), step("Use", "y", "Source.x")],
                        {"Source": lambda _: {"x": 0}, "Use": lambda i: next(calls)(i)},
                        {"verify": accept})
        book.run("Source")
        with self.assertRaisesRegex(ValueError, "stale"):
            book.run("Use")
        self.assertEqual(book.ready(), [])
        self.assertEqual(book.receipts[-1]["outputs"], {"y": 2})

    def test_messages_and_extra_ports_cannot_complete(self):
        replies = iter([{"message": "done"}, {"x": 1, "extra": 2}, {"x": 1}])
        book = Grimoire([step("A", "x")], {"A": lambda _: next(replies)},
                        {"verify": accept})
        for _ in range(2):
            with self.assertRaises(ValueError):
                book.run("A")
        result = book.run("A")
        result.clear()
        book.receipts[-1].clear()
        self.assertEqual(book.receipts[-1]["outputs"], {"x": 1})

    def test_checker_sees_original_inputs_and_cannot_change_outputs(self):
        def change(data):
            data["A.x"].append(2)
            return {"y": data["A.x"]}

        def verify(data, outputs):
            outputs["y"].clear()
            return data == {"A.x": [1]}

        steps = [step("A", "x"), step("B", "y", "A.x")]
        steps[1]["check"] = "original"
        book = Grimoire(steps, {"A": lambda _: {"x": [1]}, "B": change},
                        {"verify": accept, "original": verify})
        book.run("A")
        self.assertEqual(book.run("B"), {"y": [1, 2]})

    def test_lossy_json_cannot_supply_a_snapshot(self):
        replies = iter([{1: "value"}, ("value",), float("nan"), {"1": "value"}])
        book = Grimoire([step("A", "x")], {"A": lambda _: {"x": next(replies)}},
                        {"verify": accept})
        for _ in range(3):
            with self.assertRaises(ValueError):
                book.run("A")
        self.assertEqual(book.run("A"), {"x": {"1": "value"}})

    def test_fake_effect_replay(self):
        sent = []

        def send(_):
            with self.assertRaises(ValueError):
                book.run("Send")
            sent.append("fake")
            return {"id": len(sent)}

        book = Grimoire([step("Send", "id")], {"Send": send}, {"verify": accept})
        self.assertEqual(book.run("Send"), {"id": 1})
        with self.assertRaises(ValueError):
            book.run("Send")
        self.assertEqual(sent, ["fake"])


class ReplayTests(unittest.TestCase):
    @patch("grimoire.subprocess.run")
    def test_only_explicit_replay(self, run):
        for args in [("e-den", "a.den", "R1"), ("/tool", "prompt", "R1"),
                     ("/tool", "--help.den", "R1"), ("/tool", "a.den", "../R1")]:
            with self.assertRaises(ValueError):
                Replay(*args).artifacts()
        run.assert_not_called()
        replay = Replay("/tool", "a.den", "R1")
        for bad in [b"invalid", b"{}", b'[{"run":"R2"}]', b'[{}]']:
            run.return_value.stdout = bad
            with self.assertRaises(ValueError):
                replay.artifacts()
        argv, = run.call_args.args
        self.assertEqual(argv, ["/tool", "a.den", "--replay", "R1", "--artifacts", "--json"])
        self.assertTrue(run.call_args.kwargs["check"])
        self.assertGreater(run.call_args.kwargs["timeout"], 0)
        run.return_value.stdout = b'{"run":"R1","node":"Other","status":"matching"}'
        with self.assertRaises(ValueError):
            replay.check_file("Measure")
        run.side_effect = subprocess.TimeoutExpired(argv, 10)
        with self.assertRaises(subprocess.TimeoutExpired):
            replay.artifacts()

    @unittest.skipUnless(os.getenv("E_DEN_ROOT"), "set E_DEN_ROOT to a trusted standalone checkout")
    def test_offline_observatory(self):
        # Adapted from bboxy450-den replay_test.py, keep credit attached.
        # https://github.com/bboxy450/bboxy450-den/blob/main/replay_test.py
        source = Path(os.environ["E_DEN_ROOT"])
        exe = source / "target/debug/e-den"
        with tempfile.TemporaryDirectory(dir="/tmp") as home:
            root = Path(home)
            start = root / "Observatory.den"
            start.write_bytes((source / start.name).read_bytes())
            gauge = root / "gauge"
            gauge.write_bytes(b"2.1 m")
            answer = f"""module reports.Rain
recipe Rain {{
 title "Gauge"
 kind "file"
 locator "gauge"
 digest "{hashlib.sha256(gauge.read_bytes()).hexdigest()}"
 operations "touch MARKER"
 body "2.1 m"
}}"""
            fixture = root / "answer.sse"
            fixture.write_text("".join(
                "data: " + json.dumps({"choices": [{"index": 0, "delta": delta,
                                                    "finish_reason": reason}]}) + "\n\n"
                for delta, reason in [({"content": answer}, None), ({}, "stop")]
            ) + "data: [DONE]\n\n")
            subprocess.run([exe, start.name, "--scripted", fixture.name], cwd=root,
                           env=dict(HOME=home, USERPROFILE=home, PATH=os.defpath),
                           check=True, timeout=30, stdout=subprocess.DEVNULL)
            fixture.unlink()
            run, = (root / ".bboxy/runs").iterdir()
            replay = Replay(exe, start, run.name)
            first, last = replay.artifacts()
            self.assertNotIn("answer", first)
            edge, = last["parents"]
            self.assertEqual(edge, [first["node"], first["result"]])
            self.assertEqual(Replay(exe, start, run.name).artifact(*edge)["answer"], answer)
            with self.assertRaises(ValueError):
                replay.artifact(first["node"], "wrong")
            node = first["node"]
            self.assertEqual(replay.check_file(node)["status"], "matching")
            gauge.write_bytes(b"3 m")
            self.assertEqual(replay.check_file(node)["status"], "changed")
            gauge.unlink()
            self.assertEqual(replay.check_file(node)["status"], "missing")
            self.assertFalse((root / "MARKER").exists())
            (run / "outputs" / (last["node"] + ".den")).write_text("corrupt")
            for read in [replay.artifacts, lambda: replay.artifact(node),
                         lambda: replay.check_file(node)]:
                with self.assertRaises(subprocess.CalledProcessError):
                    read()


if __name__ == "__main__":
    unittest.main()
