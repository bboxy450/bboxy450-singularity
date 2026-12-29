#!/usr/bin/env python3
# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# License: https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE
# Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Link this project to a trusted, standalone Den clone without moving records."""
from pathlib import Path
import subprocess
import sys


def git(repo, *args):
    return subprocess.check_output(["git", "-C", repo, *args], text=True).rstrip("\n")


if len(sys.argv) != 2 or not sys.argv[1]:
    sys.exit("Usage: make link-den DEN=/path/to/den-clone")
project = Path.cwd()
den = Path(sys.argv[1]).expanduser().resolve()
if not den.is_dir():
    sys.exit(f"Clone the Den repository first: {den}")
if den.is_relative_to(project) or project.is_relative_to(den):
    sys.exit("Use a separate checkout outside the project")
for repo in (project, den):
    if Path(git(repo, "rev-parse", "--show-toplevel")).resolve() != repo:
        sys.exit(f"Expected a Git checkout root at {repo}")
if not (den / ".git").is_dir() or (den / ".git").is_symlink():
    sys.exit("Use a regular clone for Den, not a worktree or submodule")
if (den / ".bboxy").exists():
    sys.exit("Choose the Den repository itself, with tasks/ at its root")
link = project / ".bboxy"
if git(project, "ls-files", "--", ".bboxy"):
    sys.exit("Migrate tracked .bboxy files separately before linking")
if link.is_symlink():
    if link.resolve() != den:
        sys.exit("Existing .bboxy points elsewhere")
elif link.exists():
    sys.exit("Preserve or migrate the existing .bboxy before linking")

# Ignore only this machine's pointer. Never stage a local path in the project.
if subprocess.run(["git", "check-ignore", "-q", ".bboxy"]).returncode:
    exclude = Path(git(project, "rev-parse", "--git-path", "info/exclude"))
    exclude.parent.mkdir(parents=True, exist_ok=True)
    if exclude.is_symlink():
        sys.exit("Refusing to edit a symlinked Git exclude file")
    with exclude.open("a") as out:
        out.write("\n/.bboxy\n")
    subprocess.run(["git", "check-ignore", "-q", ".bboxy"], check=True)
if not link.is_symlink():
    link.symlink_to(den, target_is_directory=True)
print(f"{link} -> {den}")
