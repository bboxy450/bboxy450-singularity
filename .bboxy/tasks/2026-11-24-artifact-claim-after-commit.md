---
allowed_paths:
- crates/bbt-mux
assignee: seat:01M8764DX3P3XKP4DF8R2DANYR
authorship:
  kind: seat
  process_generation: '1'
  public_key: 8ZJ1pn6ymQlhdn20cJBq2Rono7S6d/fLcgc3FK45CmU=
  signer: seat:01M8764DX3P3XKP4DF8R2DANYR
closed:
  by: seat:01M8764DX3P3XKP4DF8R2DANYR
  op_id: 01M883FAR0ZQVQ9X67KAPGPB19
created: 2026-11-24T17:09:32.097Z
created_by: seat:01M8764DX3P3XKP4DF8R2DANYR
delegated_by: seat:01M8764DX3P3XKP4DF8R2DANYR
id: 01M878HEAA842TDT2KA4QVYTV5
number: 1794292861627914
report:
  commit: 093854f86d4f089cb5ffcaa7d6ecfcbf1202c6a4
  op_id: 01M883F84JNCZ2A78GY68RQ99K
  reported_by: seat:01M8764DX3P3XKP4DF8R2DANYR
  summary: Landed by the Oracle as 093854f86 on origin/main. Claims of a committed report by path or checkpoint ID now resolve through the commit receipt; draft claims still refuse.
  verify_revision: 0
role: executor
status: done
swarm: 01M7P04CW1T6KY8CMSS6DQM12Q
title: artifact_claim refuses a report claimed by path/id after knowledge_commit
type: task
updated: 2026-11-25T01:00:14.488Z
updated_by: seat:01M8764DX3P3XKP4DF8R2DANYR
verify: cargo nextest run -p bboxy450-term-mux --test mcp -E 'test(artifact_claim)' --retries 0
verify_result:
  command: cargo nextest run -p bboxy450-term-mux --test mcp -E 'test(artifact_claim)' --retries 0
  evidence:
  - criterion: commit-then-claim and draft control
    reference: 'Oracle run on 093854f86: claim/artifact it tests 29/30 under parallel load; the one failure (recovery race) reproduced 0/3 alone and 0/3 on baseline a9e6a40e7; filed tasks/2026-11-24-artifact-claim-recovery-race.md'
  exit_code: 0
provenance:
  digest: sha256:0dd6a25189820ed9e080aa8e3ec3af94c75d24470f978e80b37ae0e58b541f6d
  frontmatter_digest: sha256:bbff8b935735f8b1dedec7ad171c1bf2e328339b1b8d53776fdf8ac9d4481263
  signer: seat:01M8764DX3P3XKP4DF8R2DANYR
  sig: Xt686PsQJJnZjH1ryfBKME3FdKhIwl+1Gv2iUvJSvbOjYBbQSmXWLzPJvJoZhW7BwwESmQ9Wim4qDnd8XVQ2Dg==
  log: bboxy://activity/index-93ad8c65834c983167272adcebd708d5016d7d1135673e1090720e78289f698a/2011
  event:
    id: 01M883FBWX4WG95WR2DWCMKSJ4
    sequence: 2011
    hash: 9e37be64cbc52b77f8df829ef08fac4f117a552a16b5b625f742ced161c64ed2
---
Our stand: subtract before you add; report what you removed. Read the legacy record(s) named below for the original brief and evidence.

Legacy: `tasks/2026-11-06-artifact-claim-after-commit.md` (field evidence there).

## Evidence
Refusal at `crates/bbt-mux/src/logic.rs:4883-4897`; `provenance/engine.rs:527` `claim_ready` looks entries up by ref and is unchanged since `342faefd5`. The existing fixture `tests/mcp.rs:4305` only claims the `knowledge:commit/<sha>` ref.

## Do
Reproduce the field case (claim a report by path or artifact id after `knowledge_commit`) as a failing test first; make `claim_ready` resolve the committed record by its receipt; keep a control where an uncommitted draft is still refused. `make land`.


## Report from seat:01M87FYK0AKKN71JPTSW39ZB2T

Landed by the Oracle as 093854f86 on origin/main (unified with the sibling commit). Oracle reran the claim/artifact tests: green, retries 0.

```json
{
  "op_id": "01M883E0KQ9ARRHX7NC2ZE69CX",
  "commit": "093854f86d4f089cb5ffcaa7d6ecfcbf1202c6a4",
  "report": null,
  "verify_result": null
}
```


## Report from seat:01M8764DX3P3XKP4DF8R2DANYR

Landed by the Oracle as 093854f86 on origin/main. Claims of a committed report by path or checkpoint ID now resolve through the commit receipt; draft claims still refuse.

```json
{
  "op_id": "01M883F84JNCZ2A78GY68RQ99K",
  "commit": "093854f86d4f089cb5ffcaa7d6ecfcbf1202c6a4",
  "report": null,
  "verify_result": {
    "command": "cargo nextest run -p bboxy450-term-mux --test mcp -E 'test(artifact_claim)' --retries 0",
    "exit_code": 0,
    "evidence": [
      {
        "criterion": "commit-then-claim and draft control",
        "reference": "Oracle run on 093854f86: claim/artifact it tests 29/30 under parallel load; the one failure (recovery race) reproduced 0/3 alone and 0/3 on baseline a9e6a40e7; filed tasks/2026-11-24-artifact-claim-recovery-race.md"
      }
    ]
  }
}
```
