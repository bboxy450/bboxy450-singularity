# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# License: https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE
# Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Compare targeted native state and transition graphs with pinned TLC."""
from pathlib import Path
import sys
sys.path.insert(0,str(Path(__file__).resolve().parent))
import formal

import hashlib
import json

target = Path("target/formal").resolve()
java, jar, pins = formal.tools(target)
results = []
for directory, expected_count in [("crates/bboxy450-harness/target/acp-controls/formal",3),
                                  ("crates/bboxy450-harness/target/provider-formal",6),
                                  ("target/wake-formal",8)]:
    root = Path(directory).resolve()
    rows = [line.split("\t") for line in (root/"manifest.tsv").read_text().splitlines()]
    assert len({r[0] for r in rows}) == len(rows) == expected_count
    for row in rows:
        results.append(formal.check_model(root,row,set(),java,jar,pins,target))
sources = ["crates/bbt-mux/src/messaging/ledger/circuit.rs",
           "crates/bboxy450-term/tests/formal_contracts/wake_circuit_model.rs",
           "crates/bboxy450-harness/tests/formal/models.rs",
           "crates/bboxy450-harness/src/backend/acp_agent.rs",
           "crates/bboxy450-harness/scripts/eval-native.py"]
hashes = {f: hashlib.sha256(Path(f).read_bytes()).hexdigest() for f in sources}
(target/"acp-runtime.json").write_text(json.dumps(dict(models=results,source_hashes=hashes,tool_pins=pins),indent=2))
