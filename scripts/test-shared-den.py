#!/usr/bin/env python3
# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# License: https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE
# Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Exercise two independent project roots against one Den checkout."""
from pathlib import Path
import subprocess
import sys
import tempfile

link = Path(__file__).with_name("link-den.py").resolve()


def git(repo, *args):
    return subprocess.check_output(["git", "-C", repo, *args], text=True).strip()


def attach(project, den, ok=True):
    r = subprocess.run([sys.executable, link, den], cwd=project, capture_output=True, text=True)
    assert (r.returncode == 0) == ok, (r.returncode, r.stderr)


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp).resolve()
    a, b, den, other = [root / n for n in ("one", "two", "shared den", "other")]
    for repo in (a, b, den, other):
        git(root, "init", "-q", "-b", "main", repo)
    attach(a, a, False)
    attach(a, root, False)
    (a / ".bboxy").mkdir()
    attach(a, den, False)
    tracked = a / ".bboxy/keep"
    tracked.write_text("preserve")
    git(a, "add", "-f", ".bboxy/keep")
    tracked.unlink()
    (a / ".bboxy").rmdir()
    attach(a, den, False)
    git(a, "rm", "--cached", "--quiet", ".bboxy/keep")
    for project in (a, b):
        attach(project, den)
        attach(project, den)
        assert (project / ".bboxy").resolve() == den
    attach(a, other, False)
    (a / ".bboxy/tasks").mkdir()
    task = "tasks/example.den"
    (a / ".bboxy" / task).write_text("shared draft")
    assert (b / ".bboxy" / task).read_text() == "shared draft"
    git(b / ".bboxy", "add", "--", task)
    assert git(den, "diff", "--cached", "--name-only") == task
    assert git(den, "show", ":tasks/example.den") == "shared draft"
    for project in (a, b):
        assert not git(project, "status", "--porcelain")
    assert not git(other, "status", "--porcelain")
    print("Two clean code repos, one shared task, independent Git index")
