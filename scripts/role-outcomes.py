#!/usr/bin/env python3
# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
# License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
# Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
"""What each role on each harness produced, read from the task records.

A report stamps `produced_by` (role, class, harness) on its task. This counts, per
role and harness, the tasks that were accepted on their own report, the ones another
seat had to finish (closed by reconciliation), the ones ever rejected, and the ones
still live. Records written before the stamp count under the task's own role and
harness `unknown`. Usage: role-outcomes.py [--since YYYY-MM-DD] [--json] [TASKS_DIR]
"""
import json
import re
import sys
from pathlib import Path

LIVE = {"claimed", "running", "reported", "blocked", "rejected", "accepted"}


def den_fields(text):
    """`name = json"…"` and `status = Word` lines of a Den task's managed block."""
    fields = {}
    for name, raw in re.findall(r'^\s+(\w+) = json"(.*)"$', text, re.M):
        try:
            fields[name] = json.loads(json.loads('"' + raw + '"'))
        except ValueError:
            pass
    status = re.search(r"^\s+status = (\w+)$", text, re.M)
    if status:
        fields["status"] = status.group(1).lower()
    return fields


def markdown_fields(text):
    """The few frontmatter keys this report needs, without a YAML dependency."""
    if not text.startswith("---"):
        return {}
    head = text.split("\n---", 1)[0]
    fields = {}
    for name in ("status", "role", "updated"):
        found = re.search(rf"^{name}: *['\"]?([^'\"\n]+)", head, re.M)
        if found:
            fields[name] = found.group(1).strip()
    produced = re.search(r"^  produced_by:\n((?:    .+\n)+)", head + "\n", re.M)
    if produced:
        pairs = re.findall(r"^    (\w+): *['\"]?([^'\"\n]*)", produced.group(1), re.M)
        fields["report"] = {"produced_by": dict(pairs)}
    if re.search(r"^reconciliation:", head, re.M):
        fields["reconciliation"] = True
    if re.search(r"^rejection:", head, re.M):
        fields["rejection"] = True
    return fields


def outcomes(directory, since=None):
    rows = {}
    for path in sorted(Path(directory).iterdir()):
        if path.suffix not in (".den", ".md") or path.name == "README.md":
            continue
        text = path.read_text(encoding="utf-8", errors="replace")
        fields = den_fields(text) if path.suffix == ".den" else markdown_fields(text)
        status = str(fields.get("status") or "").lower()
        if not status or (since and str(fields.get("updated") or "") < since):
            continue
        report = fields.get("report") if isinstance(fields.get("report"), dict) else {}
        produced = report.get("produced_by") or {}
        key = (str(produced.get("role") or fields.get("role") or "unknown"),
               str(produced.get("harness") or "unknown"))
        row = rows.setdefault(key, {"accepted": 0, "finished_by_another": 0, "rejected": 0, "live": 0})
        if status == "done":
            row["finished_by_another" if fields.get("reconciliation") else "accepted"] += 1
        elif status in LIVE:
            row["live"] += 1
        if fields.get("rejection"):
            row["rejected"] += 1
    return rows


def main(argv):
    as_json = "--json" in argv
    since = argv[argv.index("--since") + 1] if "--since" in argv else None
    rest = [a for i, a in enumerate(argv) if not a.startswith("--") and (i == 0 or argv[i - 1] != "--since")]
    directory = rest[0] if rest else ".bboxy/tasks"
    rows = outcomes(directory, since)
    if as_json:
        print(json.dumps([{"role": role, "harness": harness, **counts}
                          for (role, harness), counts in sorted(rows.items())], indent=2))
        return 0
    print(f"{'role':<12} {'harness':<18} {'accepted':>8} {'by another':>10} {'rejected':>8} {'live':>5}")
    for (role, harness), c in sorted(rows.items()):
        print(f"{role:<12} {harness:<18} {c['accepted']:>8} {c['finished_by_another']:>10} {c['rejected']:>8} {c['live']:>5}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
