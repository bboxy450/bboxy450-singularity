#!/usr/bin/env python3
# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# License: https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE
# Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Check the guidance shipped to solo seats, delegated harnesses and KB authors."""
from pathlib import Path

root = Path(__file__).resolve().parents[1]


def read(path):
    return " ".join((root / path).read_text().split())


solo = read("crates/bbt-proto/roles/solo.den")
skill = read("crates/bbt-mux/src/adapters/skills/bboxy450/SKILL.md")
task = read("crates/bbt-mux/src/knowledge/types.rs").split('path: "tasks/')[1].split("},")[0]
agents = read("AGENTS.md")
for prompt in (solo, skill, task, agents):
    assert "same outcome" in prompt and "log" in prompt, prompt[:100]
    assert "every request is a task" not in prompt and "writes each request" not in prompt
assert "status" in solo and "knowledge_fetch" in solo and "task_delegate" in solo
assert "amend" in skill and "linked continuation" in skill and "frozen" in skill
for prompt in (solo, read("crates/bbt-proto/roles/oracle.den"), skill, task, agents):
    assert "link" in prompt and "continuation" in prompt and "den.history" in prompt, prompt[:100]
assert 'link "tasks/previous.den"' in skill
assert "etag" in task and "allowed_paths" in task
assert "every request is a task, a new one mid-turn included. Report, accept and close it when it lands. The host" in read(
    "crates/bbt-proto/src/gui/roles.rs"
).split("RETIRED_PROMPTS", 1)[1].split("];", 1)[0]
# Oracle-class guidance travels with the shared workflow, even for custom presets.
assert "Oracle class" in skill and "grimoire_orient" in skill and "one-off" in skill
for name in ("oracle", "sudo"):
    assert "grimoire" in read(f"crates/bbt-proto/roles/{name}.den")
sudo = read("crates/bbt-proto/roles/sudo.den")
assert "sudo_swarms" in sudo and "sudo_spawn" in sudo and "sudo_as" in sudo
assert "build no orchestration layer" not in sudo
assert "grimoire_orient" in read("crates/bbt-mux/src/mcp/skills.rs")
print("Task refinement guidance and saved solo default migration checked")
