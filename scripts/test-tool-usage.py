# bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# LicenseRef-bboxy450-Software-License-1.0-Draft. Please retain accurate reuse credit.
# https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
import json
import runpy
import tempfile
import unittest
from pathlib import Path


class Usage(unittest.TestCase):
    def test_schedules_are_not_executions(self):
        usage = runpy.run_path(str(Path(__file__).with_name("tool-usage.py")))
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp) / "session" / "python"
            folder.mkdir(parents=True)
            for i, obj in enumerate([[], [{"schedule": "*"}], None, {}, {"children": 1},
                                     {"children": []}, {"children": [
                                         None, {"kind": "command", "label": "rg foo"},
                                         {"kind": "call", "server": "bboxy_code", "tool": "read"},
                                         {"kind": "reminder", "label": "cat ignored"}]}]):
                (folder / f"{i}.json").write_text(json.dumps(obj))
            calls, reading, sessions, records = usage["python_usage"](tmp, 0)
            self.assertEqual((sessions, records), (1, 2))
            self.assertEqual(calls, {"sh rg": 1, "bboxy_code.read": 1})
            self.assertEqual(reading, calls)


class Analysis(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.module = runpy.run_path(str(Path(__file__).with_name("tool-analysis.py")))

    def test_clusters(self):
        from collections import Counter
        estimate = self.module["estimate"]
        rows = [Counter(x=9, n=10)] + [Counter(n=1) for _ in range(4)]
        stats = estimate(rows, "x", "n")
        self.assertEqual(stats["rate"], 9 / 14)
        self.assertEqual(stats["median"], 0)
        self.assertEqual(stats["without_largest"], 0)
        self.assertEqual(stats["ci95"], [0, 27 / 32])
        self.assertNotIn("ci95", estimate(rows[:4], "x", "n"))
        self.assertIsNone(estimate([], "x", "n")["rate"])

    def test_replay(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            folder = root / "seat" / "python"
            folder.mkdir(parents=True)
            key = "A" * 26
            run = {"children": [{"kind": "command", "result": {"exit_code": 1}},
                                {"kind": "command", "exit_code": 0},
                                {"kind": "command"}, {"kind": "call", "server": "bboxy_code",
                                                      "status": "failed"}]}
            (folder / (key + ".json")).write_text(json.dumps(run))
            rows = []

            def emit(kind, **fields):
                rows.append(json.dumps({"ts_ms": len(rows), "event": dict(type=kind, **fields)}))

            def call(tool, turn=1, status="completed", execution=key):
                body = dict(kind="tool_call", name="mcp.bboxy." + tool,
                            input_raw=json.dumps(dict(execution_id=execution)),
                            raw_output=dict(execution_id=execution, completion_wake="pending"))
                emit("item_started", turn=turn, item=1)
                emit("item_completed", item=1, body=body, status={"status": status})

            emit("session_started", meta={"profile": "codex"})
            call("python_execute", status="failed")
            call("python_execute")
            call("python_execution_get")
            call("python_execution_get")
            call("python_execution_get", execution="B" * 26)
            call("python_execution_get", turn=2)
            emit("profile_changed", profile="claude")
            call("python_execute")
            call("python_execute")
            (root / "seat.jsonl").write_text("[]\n{\n" + "\n".join(rows))
            report = self.module["analyze"](root, 2, len(rows) - 1)
            self.assertNotIn(key, json.dumps(report))
            self.assertEqual(report["quality"], {"invalid_json": 1, "invalid_envelope": 1})
            self.assertEqual(report["profiles"]["claude"]["counts"]["calls"], 1)
            c = report["profiles"]["codex"]["counts"]
            for k, v in dict(calls=6, recover=1, repeat=1, after_pending=3, linked=1,
                             commands=3, nonzero=1, known_exit=2, nested_failed=1).items():
                self.assertEqual(c[k], v, k)


if __name__ == "__main__":
    unittest.main()
