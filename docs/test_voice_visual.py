# bboxy450-singularity · Keep credit attached when reusing this test.
# https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
import unittest
from itertools import permutations
from xml.etree import ElementTree

from chart_export import FONT_DIR, prepare_plot
from playground import Picture, Playground
from voice_mock import View, Utterance, describe, rehearsal
from voice_visual import SAMPLE, timings


class PlaygroundTest(unittest.TestCase):
    def setUp(self):
        self.first = Picture.capture("build", 1, SAMPLE)
        self.next = Picture.capture("build", 2, {**SAMPLE, 6: 240})
        self.room = Playground(self.first)

    def test_delayed_hold_then_correction(self):
        ack, partial, held, corrected, quiet = rehearsal()
        room = self.room
        self.assertFalse(room.answer(room.listen(), ack))
        token = room.listen()
        self.assertFalse(room.answer(token, partial))
        room.show(self.next)
        self.assertTrue(room.answer(token, held))
        self.assertFalse(room.answer(token, held))
        self.assertEqual((room.held, room.live), (self.first, self.next))
        room.answer(room.listen(), quiet)
        self.assertTrue(room.quiet)
        self.assertEqual(room.narration(), "")
        self.assertIn("Run 4 took 176", room.caption())
        self.assertIn("Run 6 took 240", room.caption())
        svg, _, _ = prepare_plot(room.chart(timings), FONT_DIR)
        labels = " ".join("".join(ElementTree.fromstring(svg).itertext()).split())
        for text in ("Held / build / revision 1", "Live / build / revision 2",
                     "Run 4 / 176 ms", "Run 6 / 240 ms"):
            self.assertIn(text, labels)
        self.assertTrue(room.answer(room.listen(), corrected))
        self.assertEqual(room.held, self.next)
        self.assertTrue(room.quiet)
        room.follow()
        self.assertIsNone(room.held)
        room.speak()
        self.assertFalse(room.quiet)
        self.assertEqual(room.narration(), 'Run 6 took 240 milliseconds.')

    def test_cancel_return_and_restart(self):
        old = self.room.listen()
        self.room.cancel()
        self.room.show(self.next)
        self.room.show(self.first)
        for room in (self.room, Playground(self.first)):
            turn = room.listen()
            self.assertIsNone(room.listen())
            self.assertFalse(room.hold(old))
            self.assertTrue(room.hold(turn))
            room.follow()
            self.assertFalse(room.answer(room.listen(), rehearsal()[3]))
            self.assertIsNone(room.held)

    def test_no_alias_to_mutable_input(self):
        rows = SAMPLE.copy()
        saved = Picture.capture("build", 1, rows)
        rows[4] = 1000
        self.assertEqual(saved, self.first)


class VoiceMock(unittest.TestCase):
    def test_rehearsal(self):
        ack, partial, held, corrected, quiet = rehearsal()
        self.assertEqual([r["playback"] for r in rehearsal()],
                         ["continue", "continue", "yield", "adapt", "yield"])
        self.assertEqual([r["status"] for r in rehearsal()],
                         ["ignore", "preview", "review", "review", "quiet"])
        self.assertEqual(held["target"], {"artifact": "build", "revision": 1, "object": "run-4"})
        self.assertEqual(corrected["target"], {"artifact": "build", "revision": 2, "object": "run-6"})
        for response in (partial, ack, quiet):
            self.assertIsNone(response["target"])

    def test_reference_at_word_not_delivery(self):
        # A -> B -> A. Reordering, duplicates and delay cannot change a spoken reference.
        views = [View(0, "A", 1, "r4"), View(7, "B", 1, "r6"), View(12, "A", 2, "r2")]
        for order in permutations(views):
            for at in range(16):
                expected = views[0 if at < 7 else 1 if at < 12 else 2]
                for now in (at, 1000):
                    answer = describe((*order, order[0]), Utterance("that", at, True), now_ms=now)
                    self.assertEqual(answer["target"], {
                        "artifact": expected.artifact, "revision": expected.revision,
                        "object": expected.pointing,
                    })
        # Broken control. Reading the latest screen at delivery gives the wrong object.
        self.assertNotEqual(views[-1].pointing, describe(
            views, Utterance("that", 4, True), now_ms=20)["target"]["object"])

    def test_no_guessing(self):
        a = View(2, "A", 1, "run-4", "run-2")
        word = Utterance("this", 3, True)
        self.assertEqual(describe([a], word, now_ms=4)["target"]["object"], "run-2")
        for history in ([], [a, View(3, "A", 1, None)], [a, View(2, "B", 1, "x")]):
            self.assertEqual(describe(history, word, now_ms=4)["status"], "clarify")
        self.assertEqual(describe([a], Utterance("hi", 3, True, "background"),
                                  now_ms=4)["status"], "ignore")
        with self.assertRaises(ValueError):
            describe([a], word, now_ms=1)


class VoiceVisual(unittest.TestCase):
    def test_follow_up(self):
        first = timings(SAMPLE)
        rows = dict(sorted(SAMPLE.items(), key=lambda row: row[1]))
        second = timings(rows, focus=4, compare=True)
        for plot in first, second:
            selected = [r["run"] for r in plot["data"]["values"] if r["selected"]]
            self.assertEqual(selected, ["Run 4"])
            svg, _, _ = prepare_plot(plot, FONT_DIR)
            labels = " ".join("".join(ElementTree.fromstring(svg).itertext()).split())
            self.assertIn("Run 4 / 176 ms", labels)
            self.assertEqual("+87 ms vs median (89 ms)" in labels, plot is second)
        self.assertEqual(second["layer"][-1]["data"]["values"], [{"median": 89}])
        self.assertEqual(timings(SAMPLE), first)

    def test_correction(self):
        corrected = timings(SAMPLE, focus=2, compare=True)
        self.assertIn("+3 ms", corrected["title"]["text"])
        with self.assertRaises(ValueError):
            timings({1: 80}, focus=4)
        for bad in [{}, {1: float("nan")}, {1: -1}]:
            with self.assertRaises(ValueError):
                timings(bad)


if __name__ == "__main__":
    unittest.main()
