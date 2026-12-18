#!/usr/bin/env python3
# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
# Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md

"""Check the production remote-frame length predicate with scoped Anneal."""

import argparse
import json
from pathlib import Path
import subprocess
import tempfile


VERSION = "0.2.0-alpha.16"
ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "crates/bboxy450-term-remote/src/frame_limit.rs"
PROOFS = ROOT / "verification/anneal"


def verify(anneal, source, receipt, expected, expected_exit, external_containment):
    extra = ["--allow-unsandboxed-elaboration"] if external_containment else []
    taints = ["unsandboxed_elaboration"] if external_containment else []
    result = subprocess.run([
        anneal, "verify", "rustc", str(source),
        "--edition", "2024", "--crate-name", "frame_limit",
        "--select", "frame_length_allowed",
        "--spec-file", f"FrameLimitSpec={PROOFS / 'FrameLimitSpec.lean'}",
        "--proof-file", f"FrameLimitProof={PROOFS / 'FrameLimitProof.lean'}",
        "--spec-decl", "FrameLimitSpec:FrameLimitSpec.specs",
        "--theorem", "FrameLimitProof:FrameLimitProof.verify",
        "--receipt-out", str(receipt), *extra,
    ], check=False)
    if result.returncode != expected_exit or not receipt.is_file():
        raise SystemExit(f"Anneal exit {result.returncode}; expected {expected_exit} with {receipt.name}")
    report = json.loads(receipt.read_text())
    if (
        report.get("schema_version") != 3
        or report.get("status") != expected
        or report.get("taint_reasons") != taints
    ):
        raise SystemExit(
            f"{receipt.name}: expected schema 3, {expected}, and taints {taints}; "
            f"got {report.get('status')} ({report.get('taint_reasons')})"
        )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--anneal", default="cargo-anneal")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--external-containment", action="store_true",
                        help="explicitly use independently provided elaboration isolation")
    options = parser.parse_args()
    version = subprocess.check_output([options.anneal, "--version"], text=True).split()
    if version != ["cargo-anneal", VERSION]:
        raise SystemExit(f"Anneal {VERSION} is required; got {' '.join(version)}")
    output = options.out.resolve()
    output.mkdir(parents=True, exist_ok=True)
    valid = output / "frame-limit.json"
    broken = output / "frame-limit-broken.json"
    for prior in (valid, broken):
        prior.unlink(missing_ok=True)
    success = "tainted_selected_unit_verified" if options.external_containment else "selected_unit_verified"
    verify(options.anneal, SOURCE, valid, success, 0, options.external_containment)
    source = SOURCE.read_text()
    comparison = "length <= MAX_FRAME"
    if source.count(comparison) != 1:
        raise SystemExit("Frame limit control could not locate its one inclusive comparison")
    with tempfile.TemporaryDirectory(prefix="singularity-anneal-") as directory:
        changed = Path(directory) / SOURCE.name
        changed.write_text(source.replace(comparison, "length < MAX_FRAME"))
        verify(options.anneal, changed, broken, "proof_failed", 1, options.external_containment)
    print(f"Anneal proved the frame length bound and refused the off-by-one control. Receipts in {output}")


if __name__ == "__main__":
    main()
