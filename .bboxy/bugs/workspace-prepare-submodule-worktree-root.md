---
authorship:
  kind: seat
  process_generation: '1'
  public_key: 1Q8wCuk55JMTXxvE1/SJkSGPOs37wDgKwLDmGETL+2U=
  signer: seat:01M8Z7SV50HPR6ZS5CC6NZQVAP
created: 2026-12-04T01:07:09.976Z
created_by: seat:01M8Z7SV50HPR6ZS5CC6NZQVAP
delegated_by: seat:01M8Z7SV50HPR6ZS5CC6NZQVAP
id: 01M8Z9EG8217DMDWZ1DZSN4DVV
number: 1794292861628129
status: open
swarm: 01M7P04CW1T6KY8CMSS6DQM12Q
title: workspace_prepare on the harness submodule yields a worktree whose git root is the module directory
type: bug
updated: 2026-12-04T01:07:09.976Z
updated_by: seat:01M8Z7SV50HPR6ZS5CC6NZQVAP
provenance:
  digest: sha256:9f6bcda40c036d123a878658c99abb6558d2ea0504fd69f977aa721140735fe4
  frontmatter_digest: sha256:3b522b0037bb580895bdec0ee42dd97729701c38eac2f3f794427076e987b1e8
  signer: seat:01M8Z7SV50HPR6ZS5CC6NZQVAP
  sig: nK5X1xuKG+xab9aI4yREIoeJw9aZlwiq303Dk+ORIkQzVg0HCsEuJqMp1cSs5+e9WqGPQBCN3Gg2ixG66vaeCg==
  log: bboxy://activity/index-93ad8c65834c983167272adcebd708d5016d7d1135673e1090720e78289f698a/2784
  event:
    id: 01M8Z9EGMQ9HHMCW8AB7N4D03D
    sequence: 2784
    hash: fb918bd3799e56a5b7728c5c31e2fd34fec95166522d17d86033e7933ea827db
---
# workspace_prepare on a submodule: git resolves the wrong working tree

Found 2026-12-03 while preparing a workspace for [[tasks/2026-12-03-ios-in-python-runtime]].

## Reproduce

1. `workspace_prepare {task_path, repository: "/Users/feral/mydev/bboxy450-term/crates/bboxy450-harness", provider: "git"}`.
2. In the returned checkout run `git rev-parse --show-toplevel` and `git status --short`.

## Expected

The top level is the checkout, and status is clean.

## Actual

- `git rev-parse --show-toplevel` prints `/Users/feral/mydev/bboxy450-term/.git/modules/crates/bboxy450-harness`.
- `git status --short` lists 696 tracked files as deleted and `HEAD`, `config`, `objects/` as untracked.
- `git diff --stat` therefore hides real edits among thousands of false deletions, and a broad `git add` would stage them.

## Cause

`.git/modules/crates/bboxy450-harness/config` holds `core.worktree = ../../../../crates/bboxy450-harness` in the shared config. `extensions.worktreeConfig` is true, but the linked worktree gets no `core.worktree` of its own, so it inherits the submodule's relative value, which resolves against the wrong directory.

## Repair used

`git config --worktree core.worktree "<checkout>"` in the new worktree. It writes only that worktree's `config.worktree`; the submodule checkout still resolves to `crates/bboxy450-harness`.

## Fix

`workspace_prepare` sets `core.worktree` in the new worktree's `config.worktree` when the source repository's shared config carries one.
