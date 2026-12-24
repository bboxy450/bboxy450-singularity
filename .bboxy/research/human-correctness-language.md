---
authorship:
  kind: seat
  process_generation: '1'
  public_key: jj23WYYKWdZPDwogvHpQRzQdHPUMxCy3ETsSjM6dYi4=
  signer: seat:01MAJS9P2JKHPQMGPAJXTTXGP3
created: 2026-12-24T01:25:16.187Z
created_by: seat:01MAJS9P2JKHPQMGPAJXTTXGP3
id: 01MAJTDXVBP7P4AA37YG3T2P2C
number: 1794292861628927
title: A language made of differences
type: research
updated: 2026-12-24T01:25:16.187Z
updated_by: seat:01MAJS9P2JKHPQMGPAJXTTXGP3
provenance:
  digest: sha256:e6c45494d1fe92c60318e30b2bb18a8249fdd7ea7d2d7361436411179e668530
  frontmatter_digest: sha256:0dfc159e0ba0efa2b53b892d819a34c19b2c81ab11cf3810ae1f7e59eae2ff8b
  signer: seat:01MAJS9P2JKHPQMGPAJXTTXGP3
  sig: OO4lnezCaqMAaLfci563v2AzW7LIGRxAfbvukm04Y9VsZSC6NbzR+2MqFIE5FjPCT0zAx+d0Me0dH6wif0DjBw==
  log: bboxy://activity/index-93ad8c65834c983167272adcebd708d5016d7d1135673e1090720e78289f698a/9625
  event:
    id: 01MAJTE1CFSRJBCPE2FZG0GYSC
    sequence: 9625
    hash: 748f36497eab54e706c2014054931f1857877fbce87afeaeb362924991c46421
---
# What if the prompt is the first test case?

[[specs/human-correctness]] · [[research/human-correctness-atlas]] · [[research/human-correctness-experiment]]

You tell an agent, “Keep my work safe when I leave.” The agent brings back two short futures, each obeying those words. In one, a long job keeps running while the window is gone. In the other it pauses, preserving the checkpoint and your budget. You drag the running job onto the shared desk and the paused job onto your private desk. Someone else draws a third desk.

The source a person edits is now a collection of examples, exceptions and unresolved alternatives. An agent proposes the smallest rule consistent with them, renders a case where it differs from a rival, and lets the person reject both. A child can point. An engineer can inspect the trace. Neither must read the other's representation to contribute.

[Sketch-n-Sketch](https://ravichugh.github.io/sketch-n-sketch/) is a precedent for relating direct manipulation to source. [Jury Learning](https://arxiv.org/abs/2202.02950) explores how whose judgments count changes outcomes. [Pluralistic alignment](https://arxiv.org/abs/2402.05070) distinguishes ways to preserve a plurality of values. The following exercise is our own.

## A tiny language, explored in memory

Imagine window close with two observable bits, active work and a shared desk. “Stay” means continue computing. “Pause” retains the job without running it. Neither deletes it. This is a hypothetical language exercise. The [current detach contract](https://github.com/bboxy450/bboxy450-singularity/blob/01eb7f762b150f14cd427f8a58d9c621db669f2c/verification/contracts.toml#L349-L354) preserves the owner. Nothing here changes it.

| Candidate rule | Idle private | Idle shared | Active private | Active shared |
| --- | --- | --- | --- | --- |
| Always stay | 1 | 1 | 1 | 1 |
| Always pause | 0 | 0 | 0 | 0 |
| Shared | 0 | 1 | 0 | 1 |
| Active | 0 | 0 | 1 | 1 |
| Either | 0 | 1 | 1 | 1 |
| Both | 0 | 0 | 0 | 1 |

I enumerated all 16 subsets of the four scenes. Only the full set distinguishes all six policies if everyone sees the same scenes. Then I enumerated useful binary splits recursively. Each split costs one question per surviving rule. Minimize worst depth, then total questions over the six rules. The best adaptive tree needs **at most three scenes**, 16 answers across six equally weighted paths, or 2.67 on average. The first idle-shared scene splits the possibilities three to three.

```mermaid
flowchart TD
  S["Idle and shared • stay?"] -->|yes| I["Idle and private • stay?"]
  S -->|no| A["Active and private • stay?"]
  I -->|yes| Y["Always stay"]
  I -->|no| B["Active and private • stay?"]
  B -->|yes| E["Either"]
  B -->|no| C["Shared"]
  A -->|yes| D["Active"]
  A -->|no| H["Active and shared • stay?"]
  H -->|yes| F["Both"]
  H -->|no| N["Always pause"]
```

The result assumes consistent binary answers and exactly these six rules. A seventh answer, “only if battery charge is high”, is more interesting than a quick fit. Capture the missing variable. Keep undecided cases open. Test a withheld scene before treating the inferred rule as provisional source. The calculation measures distinguishability, not human comprehension.

## What the language would have to remember

- A scene and the observable facts a person could actually see.
- A commitment, prohibition, exception or explicit unknown, scoped to a person or context.
- An alternative scene that would separate two live interpretations.
- A shared constraint both interpretations must preserve, such as retaining the underlying work.
- A machine-checkable result linked to that constraint, model, revision and assumptions.

A counterexample to the inferred rule edits the language. A counterexample to an agreed constraint opens a defect. A conflict between people creates branches. Do not average the branches into a behavior nobody wanted.

**Next experiment.** Give one group a blank prompt and another the same prompt plus this adaptive storyboard. Invite both to draw an exception. Compare how often each can predict the resulting behavior one day later, how often the system admits an unrepresented rule, and how many edits are needed to repair a wrong inference. A longer dialogue can be the better interface if it preserves a distinction the short one erased.