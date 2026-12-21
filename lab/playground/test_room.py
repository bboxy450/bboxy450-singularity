# bboxy450-singularity · Keep credit attached.
# https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
from pathlib import Path
import sys
import unittest
from feed import pack, render, read_swarm, watch

out = Path(sys.argv.pop(1))
template = (out / "room.wasm").read_bytes()


def seat(name, task, generation=1):
    return dict(id=name.ljust(26, "0"), generation=generation, name=name, task=task,
                build="Make succeeded at 12:15 UTC", activity="active", usage="350 in / 40 out tokens")


a = seat("Aster", "Build the renderer")
b = seat("Brook", "Inspect the model")
c = seat("Brook", "Review the release", 2)
for name, rows in (("first", [a, b]), ("second", [c])):
    payload = pack(rows, "2026-12-21 12:16 UTC", "Host load 1.2 / 10 GiB free",
                   rows[0]["id"], "Start with this seat.", highlight="build")
    (out / (name + ".wasm")).write_bytes(render(template, payload))


class Conversation(unittest.TestCase):
    def test_interrupt_and_resume(self):
        from voice import replay
        trace = replay()
        self.assertEqual([r["applied"] for r in trace],
                         [False, False, True, False, True, False, False, False, True])
        self.assertEqual((trace[2]["held"], trace[2]["live"]), (4, 6))
        self.assertEqual(trace[4]["held"], 6)
        self.assertEqual(trace[5]["spoken"], "")
        self.assertIsNone(trace[7]["held"])
        self.assertEqual(trace[-1]["held"], 4)

    def test_adapter_score_and_broken_recognizer(self):
        from voice import evaluate
        from types import SimpleNamespace
        import wave
        with wave.open(str(out / "quiet.wav"), "wb") as stream:
            stream.setparams((1, 2, 16000, 0, "NONE", ""))
            stream.writeframes(bytes(3200))
        cases = [dict(audio="quiet.wav", text="", cue="silence")]
        adapter = SimpleNamespace(transport=lambda b: b, recognize=lambda b: "",
                                  turn=lambda t: "silence" if not t else "question")
        self.assertEqual(evaluate(adapter, cases, out)["correct_turn"], 1)
        adapter.recognize = lambda b: "hold that"
        self.assertEqual(evaluate(adapter, cases, out)["correct_turn"], 0)
        cases[0].update(text="hold that", cue="question", reply="run four")
        adapter.synthesize = lambda text: (out / "quiet.wav").read_bytes()
        self.assertEqual(evaluate(adapter, cases, out)["voiced"], 1)
        with self.assertRaises(ValueError):
            evaluate(adapter, [], out)


class Feed(unittest.TestCase):
    def test_feed_is_scoped_and_unavailable_is_not_zero(self):
        from types import SimpleNamespace
        seat = {"record": {"swarm": "mine", "lifecycle": "open", "id": "local",
                           "generation": 3, "name": "Leaf", "harness_session_id": "0"*26}}
        other = {"record": dict(seat["record"], swarm="other", name="private")}
        host = SimpleNamespace(
            seat_list=lambda **_: {"items": [seat, other]},
            task_list=lambda **_: {"items": [{"metadata": {
                "swarm": "other", "title": "private", "assignee": "seat:local"}}]})
        def offline(_):
            raise RuntimeError("no history")
        rows, partial = read_swarm(host, offline, "mine")
        self.assertTrue(partial)
        self.assertEqual(len(rows), 1)
        self.assertNotIn("private", str(rows))
        self.assertIn("unavailable", rows[0]["usage"])

    def test_bounded_updates_and_conflict(self):
        from types import SimpleNamespace
        from unittest.mock import patch
        written = []
        def update(**args):
            self.assertTrue(Path(args["source_path"]).is_file())
            written.append(args["expected_revision"])
            if len(written) == 2:
                raise RuntimeError("conflict")
            return {"id": "room", "revision": args["expected_revision"] + 1}
        host = SimpleNamespace(orient=lambda: {"actor": {"swarm_id": "mine"}},
                               artifact_update=update)
        with patch("feed.read_swarm", return_value=([a], False)), patch("feed.time.sleep"):
            with self.assertRaisesRegex(RuntimeError, "conflict"):
                watch(host, None, out/"room.wasm", previous={"id":"room", "revision":7},
                      directory=out, samples=3)
        self.assertEqual(written, [7, 8])

    def test_point_to_build(self):
        c = pack([a, b], "", "", point=b["id"], highlight="build")
        self.assertEqual(c[240], 2)
        self.assertEqual(c[256:282].decode(), b["id"])
        with self.assertRaises(ValueError):
            pack([a], "", "", highlight="unrelated")

    def test_scope_and_shape(self):
        with self.assertRaises(ValueError):
            pack([a], "", "", b["id"])
        with self.assertRaises(ValueError):
            render((out / "first.wasm").read_bytes(), pack([], "", ""))
        self.assertEqual(len(render(template, pack([], "", ""))), len(template))
        self.assertEqual(pack([a] * 13, "", "")[16:18], bytes([12, 1]))


if __name__ == "__main__":
    unittest.main()
