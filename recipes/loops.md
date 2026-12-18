<!-- Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
SPDX-License-Identifier: LicenseRef-Respectful-Slop-1.0-Draft
Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
Inspired by karpathy/autoresearch (https://github.com/karpathy/autoresearch): a locked
scorer, one editable file, a human-edited program, keep or reset by Git. No code copied. -->
# Run an improvement loop

`loop` in `python_execute` is the executable for the command-scored case of
[Autoresearch](autoresearch.md): propose one change, score it with a locked
command, keep it as a commit or reset it, and repeat inside a budget with nobody
in the iteration. Verify it with `make test-loop`.

## What you need

| Part | What it is |
|---|---|
| Worktree | A linked Git worktree the loop may reset. `workspace_prepare` gives one; the primary checkout is refused. |
| Oracle | A command whose last stdout line is JSON `{"metric": number}`. Anything else is a verdict: `crash`, `timeout`, `no_metric`. |
| Locked | Every file the oracle depends on. A candidate that changes one is discarded as `oracle_changed`. |
| Surface | The paths a candidate may change. Anything else is `out_of_surface`. |
| Program | A file or KB record with the instructions. Its hash is in every row; its `## Banned` list reaches the proposer. |
| Budget | `iterations` or `seconds`, required. Counted from the ledger, so a new run cannot reset it. |

## One seat

```python
def propose(state):                  # edit files, return one line
    ...
    return "halve the step size"

loop.run(worktree, surface=["candidate.py"], locked=["score.py", "data/"],
         oracle=["python3", "score.py"], propose=propose, program="program.md",
         budget={"iterations": 50, "oracle_seconds": 60, "plateau": 8, "usage": 80})
```

Start it in one `python_execute` call and end the turn. The completion wake
brings `{status, stop_reason, best, iterations, kept, discarded, seconds}`.
`propose` may also be an argv for a headless agent: the prompt arrives on stdin
and the last stdout line is the description. This one ran live on 2026-12-16:

```python
propose=["codex", "exec", "--skip-git-repo-check", "--sandbox", "workspace-write", "-"]
```

Four iterations took a bubble sort from 82,094 comparisons to 1,767, all kept,
in four minutes. A worker seat then took the same worktree and ledger through
three more by `task_report`: one kept (1,687), two discarded and reset.

## A swarm

An Oracle seat runs the loop; a worker seat proposes.

```python
loop.run(worktree, propose={"task": "tasks/2026-12-15-example.den", "seat": worker_id},
         task="tasks/2026-12-15-example.den", ...)
```

1. Write the task. Its brief is the worker's program: the goal, the surface, and
   "make one change, leave it uncommitted in the worktree, then `task_report`".
2. The loop delegates the task and waits. Each report is one proposal; its
   summary is the description.
3. The loop scores the change, keeps or discards it, and returns the verdict to
   the worker as the reason of a `task_reject`. That wakes the worker for the
   next change. Errors are input to the next proposal, not a stop for a human.
4. When the budget ends the last report stands. Read the ledger, then accept or
   close the task with the ordinary task tools.

The worker never sees the scorer's verdict before it reports, and cannot change
what scores it.

## Reading a loop

```python
rows = loop.ledger(worktree)
[(r.iteration, r.verdict, r.reason, r.metric, r.description) for r in rows][-10:]
```

`git log -- <surface>` is the stack of wins. `git log -- .loop/ledger.jsonl` is
every attempt, one commit each.

## When it stops

| `stop_reason` | Meaning | Next |
|---|---|---|
| `iterations`, `seconds` | The budget is spent. | Raise it deliberately, or stop. |
| `plateau` | That many discards in a row under this program. The direction is spent, not the problem. | Add the winning approach to `## Banned` and run again: same worktree, same ledger. |
| `usage` | An AI account passed the given percent. | Wait for the window to reset. |
| `oracle_changed_between_runs` | A locked file differs from the first run. | A changed scorer is a new loop: start a new worktree. |
| `already_running` | Another run holds this worktree. | Leave it. |

An interrupted run needs nothing: the next call resets the torn candidate and
writes one `interrupted` row.

## Slow oracles

For an oracle that takes hours, let `cron` be the clock: each wake runs
`loop.step(worktree, ...)`, which does exactly one iteration. A job whose last
prompt is still waiting is skipped, never stacked. Delete the job when `step`
returns `status: "stopped"`.

## Not here

A kept candidate is only a commit on the loop's branch. Landing, merging and
publishing follow the task's ordinary rules. An oracle that needs more than one
day per score, and a formal model of the controller, are not built.
