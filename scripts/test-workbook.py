# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# License: https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE
# Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Unattended witnesses for the compiled Den step interface."""

import unittest

from workbook import Workbook


def step(name, gives, *needs):
    return dict(name=name, run=name, needs=list(needs), gives=[gives], check="verify")


def accept(inputs, outputs):
    return True


class WorkbookTests(unittest.TestCase):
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
        book = Workbook(steps, handlers, checks)
        book.run("Mesh")
        self.assertEqual(book.ready(), ["Profile"])
        with self.assertRaises(ValueError):
            book.run("Slice")
        book.run("Profile")
        with self.assertRaises(ValueError):
            book.run("Slice")
        self.assertEqual(book.receipts[-1]["status"], "failed")
        profile["printer"] = "B"
        book.invalidate("Profile")
        book.run("Profile")
        first = book.run("Slice")
        old = book.receipts[-1]
        mesh["vertices"].append(2)
        self.assertEqual(first["job"][0]["vertices"], [1])
        book.invalidate("Mesh")
        self.assertEqual(book.ready(), ["Mesh"])
        book.run("Mesh")
        self.assertEqual(book.run("Slice")["job"][0], mesh)
        self.assertNotEqual(old["snapshot"], book.receipts[-1]["snapshot"])

    def test_video_edit_preserves_independent_audio_and_runs_child(self):
        child = Workbook([step("Encode", "clip")], {"Encode": lambda _: {"clip": 1}},
                         {"verify": accept})
        book = Workbook([step("Cut", "clip"), step("Sound", "audio"),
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
            book.invalidate("Source")
            book.run("Source")
            self.assertEqual(book.run("Use"), {"y": 2})
            return {"y": 1}

        calls = iter([late, lambda _: {"y": 2}])
        book = Workbook([step("Source", "x"), step("Use", "y", "Source.x")],
                        {"Source": lambda _: {"x": 0}, "Use": lambda i: next(calls)(i)},
                        {"verify": accept})
        book.run("Source")
        with self.assertRaisesRegex(ValueError, "stale"):
            book.run("Use")
        self.assertEqual(book.ready(), [])
        self.assertEqual(book.receipts[-1]["outputs"], {"y": 2})

    def test_messages_and_extra_ports_cannot_complete(self):
        replies = iter([{"message": "done"}, {"x": 1, "extra": 2}, {"x": 1}])
        book = Workbook([step("A", "x")], {"A": lambda _: next(replies)},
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
        book = Workbook(steps, {"A": lambda _: {"x": [1]}, "B": change},
                        {"verify": accept, "original": verify})
        book.run("A")
        self.assertEqual(book.run("B"), {"y": [1, 2]})

    def test_lossy_json_cannot_supply_a_snapshot(self):
        replies = iter([{1: "value"}, ("value",), float("nan"), {"1": "value"}])
        book = Workbook([step("A", "x")], {"A": lambda _: {"x": next(replies)}},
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

        book = Workbook([step("Send", "id")], {"Send": send}, {"verify": accept})
        self.assertEqual(book.run("Send"), {"id": 1})
        with self.assertRaises(ValueError):
            book.run("Send")
        self.assertEqual(sent, ["fake"])


if __name__ == "__main__":
    unittest.main()
