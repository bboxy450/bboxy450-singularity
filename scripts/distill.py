# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# Credit reuse accurately. https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Emit a candidate on stdout. Recheck its lineage before applying it."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess

DEN = Path(os.environ.get("TARGET_DIR", Path(__file__).resolve().parents[1] / "target")) / "debug/bboxy450-den"
FIELDS = ("essence", "scope", "counterexample", "witness")


def distill(candidate, root):
    name = candidate.get("name")
    if not isinstance(name, str) or not re.fullmatch(r"[A-Z][a-zA-Z0-9_]*", name):
        raise ValueError("expected a principle name")
    lines = [f"module principles.{name}", f"principle {name} {{"]
    for key in FIELDS:
        text = candidate.get(key)
        if not isinstance(text, str) or not text.strip() or re.search(r"[\x00-\x08\x0b\x0c\x0e-\x1f]", text):
            raise ValueError(f"invalid {key}")
        lines.append(f"  {key} {json.dumps(text, ensure_ascii=False)}")

    sources = candidate.get("sources")
    if not isinstance(sources, list) or not sources:
        raise ValueError("expected evidence")
    command = [DEN, "evidence", "--root", root]
    for source in sources:
        if not isinstance(source, str) or not re.fullmatch(r"[\w./-]+@[0-9a-f]{12}", source):
            raise ValueError("expected relative path@digest")
        path = source.split("@")[0]
        if Path(path).is_absolute() or ".." in Path(path).parts:
            raise ValueError("expected relative source")
        if not (root / path).resolve().is_relative_to(root.resolve()):
            raise ValueError("source outside snapshot")
        command.extend(["--hash", path])
        lines.extend([f'  link "{path}"', f'  evidence "{source}"'])
    current = subprocess.run(command, capture_output=True, text=True)
    if current.returncode or current.stdout.splitlines() != sources:
        raise ValueError("missing or stale evidence")
    return "\n".join([*lines, "}", ""])


def rehydrate(candidate, root, record, scope, *, counterexample):
    if distill(candidate, root) != record:
        raise ValueError("record differs from candidate")
    if scope != candidate["scope"]:
        raise ValueError("outside scope")
    if counterexample is not False:
        raise ValueError(candidate["counterexample"])
    return candidate["essence"]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("candidate", type=Path)
    args = parser.parse_args()
    try:
        print(distill(json.loads(args.candidate.read_text(encoding="utf8")), args.candidate.parent), end="")
    except (OSError, ValueError) as error:
        parser.error(str(error))
