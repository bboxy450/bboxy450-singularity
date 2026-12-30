# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# License: https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE
# Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Run the Den compiler's graph against a reviewed cut and a changed export."""
from hashlib import sha256
import json
import sys
from pathlib import Path

from distill import rehydrate
from grimoire import Grimoire

root = Path(__file__).resolve().parents[1] / "docs/den/principles"
graph = json.load(sys.stdin)
principle, grimoire = graph["nodes"]
candidate = json.loads((root / "candidate.json").read_text())
approved = {"artifact": "cut", "revision": 1, "digest": sha256(b"frame 1").hexdigest()}
delivery = dict(approved)
handlers = {"review": lambda _: {"revision": approved},
            "export": lambda _: {"revision": dict(delivery)}}


def same_revision(inputs, outputs):
    return inputs["ReviewCut.revision"] == outputs["revision"]


checks = {"approved": lambda _, out: out["revision"] == approved,
          "same-revision": same_revision}
book = Grimoire(grimoire["steps"], handlers, checks)
assert book.ready() == ["ReviewCut"]
book.run("ReviewCut")
assert book.run("Deliver")["revision"] == approved
book.invalidate("Deliver")
delivery["digest"] = sha256(b"frame 2").hexdigest()
try:
    book.run("Deliver")
except ValueError as error:
    assert str(error) == "check failed: Deliver"
else:
    raise AssertionError("changed revision inherited approval")
assert book.receipts[-1]["status"] == "failed"
print(rehydrate(candidate, root, principle["source"], candidate["scope"],
                counterexample=False))
