---
authorship:
  kind: seat
  process_generation: '1'
  public_key: jj23WYYKWdZPDwogvHpQRzQdHPUMxCy3ETsSjM6dYi4=
  signer: seat:01MAJS9P2JKHPQMGPAJXTTXGP3
created: 2026-12-24T01:21:17.680Z
created_by: seat:01MAJS9P2JKHPQMGPAJXTTXGP3
id: 01MAJT6R053E90D398ZWF4T19X
number: 1794292861628899
title: Games that leave something behind
type: research
updated: 2026-12-24T01:21:17.680Z
updated_by: seat:01MAJS9P2JKHPQMGPAJXTTXGP3
provenance:
  digest: sha256:16ff05b33fe7afc89a04d946f715838b55741da98e5547912c8c76059f59716d
  frontmatter_digest: sha256:a857f130893ec510f450785893ea854b76b7115f0d4b5a283ab08c5edcdc0168
  signer: seat:01MAJS9P2JKHPQMGPAJXTTXGP3
  sig: 7EMlOakl3h9MkXroGCOROFnQyeaIpw4SGYQYI9qqae3j1NoaR4SOFGoBNcfzO+Puo2ftueGW6+XJjrDk/eOVCw==
  log: bboxy://activity/index-93ad8c65834c983167272adcebd708d5016d7d1135673e1090720e78289f698a/9523
  event:
    id: 01MAJT6RFJSNFEZ6G8B8QYP118
    sequence: 9523
    hash: 2d88283e01d24a8791b295c5b402835dc1a7af278d835416a722223ab480741a
---
# The round that disappears

[[specs/human-correctness]] · [[research/human-correctness-experiment]] · [[research/human-correctness-market]]

Imagine a feed that gets **shorter** as people play. An author gives it two plausible implementations of a promise. A player commits to an action. If the result teaches the author something, tomorrow's build absorbs that lesson and the level retires. The player can come back to see what changed. No infinite supply of fake problems is required.

## A five-second round called Last Ferry

**0–1 s.** Two little ferries overlap at the dock. Put a passenger on one. Each has a different cutout in its deck. No question about code.

**1–3 s.** Fog crosses the dock. The ferries switch depth. Drag the visible edge to bring your passenger home, or pass. The first placement records your intended target before the hit test runs. Pair a second observer with a replay of that exact move.

**3–5 s.** One ferry sails. Rescue the passenger with one undo if needed. A clean landing makes a tiny island light up. A miss rewinds to reveal the movement. A person can mark the surprising frame. No points for reporting a fault.

**What survives.** A synthetic scene seed, geometry, order, chosen target, hit result, normalized gesture and undo outcome. Compare the chosen target with the actual hit. A mismatch could be a slip, poor visibility, deliberate occlusion or a bad hit rule. Require a pre-existing rule and repeatable violation before calling it a bug. A checker can independently calculate the topmost eligible shape. A checker cannot observe the player's chosen destination from coordinates alone.

**Why play might matter.** The passenger gives someone a reason to care where a gesture lands. The same film watched passively may miss the difference between “I dragged the wrong thing” and “the thing I was dragging changed under me.” If the watcher does as well, keep the film.

## Other playable shapes

| One gesture | Evidence left behind | How it can fool us |
| --- | --- | --- |
| **Post office**. Hang the print you expect after an old fox and new owl arrive backwards. | Candidate latest-selection rule. Repeat with the new print failed. | A stale fallback may be desirable. A finite delay cannot establish starvation. |
| **Last ticket**. Spend or replace a ticket after reconnect. | Prediction under three cues in [[research/human-correctness-experiment]]. | A conspicuous tear gives the answer away. |
| **Tilt**. Freeze the instant the machine cheats. | Short interval to search around a surprise. | Flash and motion attract taps. Include startling legal controls. |
| **Cut the replay**. Pin the star that must survive a save in another tab. | A preservation predicate for a mechanical trace reducer. | Completion counts alone can stay green when content disappears. |
| **Two homes**. Close a dollhouse and choose whether the train inside should keep running. | Distribution of expectations for detach versus stop. | A toy house may imply sleep while a real job implies persistence. |
| **Spot the impostor**. Stamp a returning creature only if it holds the original ticket. | Evidence about perceived identity. | If distinguishing information is hidden, discard the question. |
| **Cheat at the club**. Mark which former member should still receive an old invitation. | A proposed distinction between old outgoing and held incoming messages. | Moral framing can invent a policy. Compare neutral envelopes. |
| **Reverse magic**. Undo a sequence of tile moves and rotations to recover the original mosaic. | A sequence a checker can replay against an exact inverse law. | Rounding or intentionally lossy tools may be outside the law. |
| **The third ending**. Reject both plausible animations and drag the object where it belongs. | A concrete alternative absent from both LLM proposals. | Forced choices conceal this signal. Keep skip distinct. |

## A second route to actual verification

Use a puzzle with a machine-checkable goal. For a reversible editor, start at state S, let the player arrange legal operations P, then have the machine undo exactly P. A surviving difference in the promised projection of S is an executable counterexample. Check the same input on a second runner and shrink it. An LLM can turn the sequence into a proposed regression. The checker owns the verdict even if a bot supplied the move.

This route can contribute directly to verification without any survey. It deserves human time only where automated sequence search stalls. An exhaustive solver on a tiny board is the first opponent. Delete the puzzle when it wins. The other route uses people to discover which parts of S ought to survive in the first place.