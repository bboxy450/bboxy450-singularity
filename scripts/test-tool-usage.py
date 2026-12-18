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


if __name__ == "__main__":
    unittest.main()
