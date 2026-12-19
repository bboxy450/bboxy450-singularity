#!/usr/bin/env python3
# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# License: https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE
# Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Exercise snapshot evidence with the real pinned Lean kernel."""
import json
import runpy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

gate = runpy.run_path(str(Path(__file__).with_name("lean.py")))


class LeanEvidence(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.receipt = self.root / "lean-evidence.json"
        self.receipt.write_text("stale")
        (self.root / "lean.tsv").write_text("Demo\tpass\tOK\n")
        (self.root / "Demo.lean").write_text("def Claim : Prop := True\n")
        self.proof = self.root / "DemoProof.lean"
        self.proof.write_text("import Demo\ntheorem proofOK : Claim := trivial\n")
        (self.root / "DemoCheck.lean").write_text(
            "import DemoProof\ntheorem den_check_OK : Claim := proofOK\n#print axioms den_check_OK\n")

    def test_receipt_covers_every_input(self):
        gate["check"](self.root)
        data = json.loads(self.receipt.read_text())
        self.assertEqual(data["manifest_sha256"], gate["sha"](self.root / "lean.tsv"))
        row, = data["modules"]
        for key, suffix in (("statements", ""), ("proof", "Proof"), ("check", "Check")):
            self.assertEqual(row[key + "_sha256"], gate["sha"](self.root / f"Demo{suffix}.lean"))
        self.assertFalse(list(self.root.glob("*.olean*")))

    def test_unapproved_axiom_removes_success(self):
        self.proof.write_text("import Demo\naxiom proofOK : Claim\n")
        with self.assertRaisesRegex(ValueError, r"depends on axioms: \[proofOK\]"):
            gate["check"](self.root)
        self.assertFalse(self.receipt.exists())

    def test_edit_during_verification_refuses_receipt(self):
        def edit_then_verify(work, rows):
            self.proof.write_text("changed")
            return gate["verify"](work, rows)

        with patch.dict(gate["check"].__globals__, verify=edit_then_verify):
            with self.assertRaisesRegex(ValueError, "input changed.*DemoProof"):
                gate["check"](self.root)
        self.assertFalse(self.receipt.exists())


if __name__ == "__main__":
    unittest.main()
