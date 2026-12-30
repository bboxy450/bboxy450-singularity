# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# Credit reuse accurately. https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Exercise the portable ReviewedRevision example without a live KB."""
import json
from pathlib import Path
import shutil
import tempfile
import unittest

from distill import distill, rehydrate

ROOT = Path(__file__).resolve().parents[1] / "docs/den/principles"
CAD = json.loads((ROOT / "candidate.json").read_text())
RECORD = (ROOT / "ReviewedRevision.den").read_text()
SCOPE = "approval of immutable export bytes"


class ReviewedRevision(unittest.TestCase):
    def test_transfer(self):
        self.assertEqual(distill(CAD, ROOT), RECORD)
        for row in json.loads((ROOT / "grimoire.json").read_text()):
            self.assertEqual(row["reviewed"] == row["export"], row["accepted"])

        # A single 2x2 monochrome YUV4MPEG2 frame. Change one pixel in place.
        with tempfile.TemporaryDirectory() as directory:
            video = Path(directory) / "cut.y4m"
            reviewed = b"YUV4MPEG2 W2 H2 F24:1 Ip A1:1 Cmono\nFRAME\n" + bytes([16] * 4)
            video.write_bytes(reviewed)

            def apply_review():
                return rehydrate(CAD, ROOT, RECORD, SCOPE,
                                 counterexample=video.read_bytes() != reviewed)

            self.assertEqual(apply_review(), CAD["essence"])
            video.write_bytes(reviewed[:-1] + bytes([235]))
            with self.assertRaisesRegex(ValueError, "export changed"):
                apply_review()

    def test_scope_and_lineage(self):
        with self.assertRaisesRegex(ValueError, "outside scope"):
            rehydrate(CAD, ROOT, RECORD, "approval of editable projects", counterexample=False)
        with self.assertRaisesRegex(ValueError, "differs"):
            rehydrate(CAD, ROOT, RECORD.replace("exact", "similar"), SCOPE, counterexample=False)
        with tempfile.TemporaryDirectory() as directory:
            root = shutil.copytree(ROOT, Path(directory) / "snapshot")
            for path in ("cad.md", "grimoire.json"):
                (root / path).write_text("edited")
                with self.assertRaisesRegex(ValueError, "stale"):
                    rehydrate(CAD, root, RECORD, SCOPE, counterexample=False)
                shutil.copy(ROOT / path, root)

    def test_required_inputs(self):
        for field in ("essence", "scope", "counterexample", "witness", "sources"):
            with self.subTest(field=field), self.assertRaises(ValueError):
                distill({k: v for k, v in CAD.items() if k != field}, ROOT)
        for sources in ([], ["cad.md"], ["@123456789abc"], ["../cad.md@123456789abc"],
                        ["cad.md@000000000000"], ["missing.md@000000000000"]):
            with self.subTest(sources=sources), self.assertRaises(ValueError):
                distill(dict(CAD, sources=sources), ROOT)


if __name__ == "__main__":
    unittest.main()
