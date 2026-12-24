---
authorship:
  kind: seat
  process_generation: '1'
  public_key: jj23WYYKWdZPDwogvHpQRzQdHPUMxCy3ETsSjM6dYi4=
  signer: seat:01MAJS9P2JKHPQMGPAJXTTXGP3
created: 2026-12-24T01:35:04.342Z
created_by: seat:01MAJS9P2JKHPQMGPAJXTTXGP3
id: 01MAJTZZ91F4XM9QBVWTVHWRDR
number: 1794292861628937
title: Ghost Parade • a world where players invent the tests
type: research
updated: 2026-12-24T01:35:04.342Z
updated_by: seat:01MAJS9P2JKHPQMGPAJXTTXGP3
provenance:
  digest: sha256:3bb856479004284f8dcd9ca9ce09f957dfa7e81f9c210f34f062347ef3aafe3d
  frontmatter_digest: sha256:d84add7c71261b3285a139108460799dd5ab4a75907888861f1585046b080b48
  signer: seat:01MAJS9P2JKHPQMGPAJXTTXGP3
  sig: eXQFtgaQ5rA0Sgqyj7pXEYz0ZNbtuCHhHt3i9yyDEH4kGC1AzR/5GdCwA7MQ1yo0O/e21Yu4wHWRIwzVgdvyBQ==
  log: bboxy://activity/index-93ad8c65834c983167272adcebd708d5016d7d1135673e1090720e78289f698a/9764
  event:
    id: 01MAJTZZR293JYQ0VAKKWGHJEC
    sequence: 9764
    hash: 5beb6a8955cebdfb4f147e1439b508565fdac0bb57c7a10b025ec1dc6ee6b554
---
# Ghost Parade

[[specs/human-correctness]] · [[research/human-correctness-atlas]] · [[research/human-correctness-games]] · [[research/human-correctness-market]]

You and a friend build a dragon on a floating street. You make its head. She hangs a chain of lanterns from its tail. One player builds a winding railway to deliver parts. Another builds a shortcut through a cloud. At the bell, your street folds up like paper and the next parade takes its place.

Yesterday's dragon head lands on today's body.

Everyone wants to know how you did that. A friend grabs the tiny wind-up copy of your parade, changes just one stretch of track, and sends it back. Now it happens on every beat.

**That wind-up toy is a replay someone wanted to share.** The puzzle is making the impossible float. The social reward is someone remixing the trick. No quiz interrupts the parade.

## What a creator builds

- A **street** is a short, remixable level. Its maker chooses a local tradition, such as “every lantern comes back when the dragon sneezes”. Another street can celebrate losing lanterns.
- A **part** has visible behavior and an inspectable contract. A winding track delays delivery. A bell opens a new edition of the float. An echo tunnel resends the same part. Two players can create timings neither could perform alone.
- A **souvenir** is a tiny working scene. Pull its string and replay the trick. Lift a piece away to see whether the trick survives. A computer can shrink the same sequence, but the maker decides which effect is worth saving.

A creator can build a street just for fun. Only parts with a declared mapping to an isolated test subject generate claims about other software. A decoration can remain a decoration.

## Behind the curtain

```mermaid
flowchart TD
  B["Builders arrange tracks and bells"] --> R["Local synthetic replay"]
  R --> W["Wind-up souvenir for friends"]
  R -->|opt in| I["Independent replay on pinned component"]
  I -->|violates existing rule| C["Reduce and check counterexample"]
  I -->|behavior allowed| Q["What did the creator want to preserve?"]
  Q --> F["Fork the street rule"]
  C --> P["Regression fixture"]
  F --> B
```

Use a local sandbox with synthetic pieces. A future Singularity servitor could run a street and show its replay one event at a time. Closing the street stops capture. Only an explicitly saved recipe survives. A no-contribution session gets the same game. Make the purpose visible on joining and sharing. A public remix and a software-test contribution are separate choices. No raw chats, voice, personal inventories, production accounts, private assets or real transactions. Start any human study with consenting adults.

A test recipe needs the component revision, selected rule, initial state, stock part IDs, simulated actors, causal order, virtual timing if relevant, and the observable outcome. Treat creator content as data. A separate runner reconstructs the sequence and checks the rule on the actual component. Reject recipes that need an impossible operation, a different implementation, missing scheduling information or an unavailable prior version. A visual glitch alone is evidence about the renderer at most.

## The four parades experiment

[StreamToView](https://github.com/bboxy450/bboxy450-singularity/blob/01eb7f762b150f14cd427f8a58d9c621db669f2c/verification/contracts.toml#L119-L124) already protects ordered updates to the current view. Its [Rust witness](https://github.com/bboxy450/bboxy450-singularity/blob/01eb7f762b150f14cd427f8a58d9c621db669f2c/crates/bbt-ui/tests/toolkit.rs#L17-L35) covers a stale update after a view is replaced. This is a calibration case. It earns zero new-bug credit.

I enumerated a smaller analogy in Python. Initially edition 0 is empty and an old head D, index 0, is in flight. R opens empty edition 1. N delivers its new head at index 0. S delivers its scales at index 1. R precedes N precedes S. D may arrive anywhere. An update appends only at the next index. The intact model additionally requires the current edition. The deliberately broken one ignores edition. Each step is atomic. No retries or liveness claims.

| Order | With edition check | Without edition check |
| --- | --- | --- |
| D R N S | New head, new scales | New head, new scales |
| R D N S | New head, new scales | **Old head, new scales** |
| R N D S | New head, new scales | New head, new scales |
| R N S D | New head, new scales | New head, new scales |

Assertions passed for all four orders. Counting two pieces misses the only corruption. An automated explorer wins this tiny search. The experiment ran against a toy model. The real component was inspected, not executed. No new product failure was found.

## The argument that changed the world

Twelve existing CoT seats independently imagined worlds. Ten centered on duplicating an object, bypassing a rule or a disputed trade. The others explored a workshop door and a parade dragon's undo. Three seats then challenged the parade after seeing the four-order result. One wanted to keep the ghost as art. One wanted a labelled exception. One asked what happens when yesterday's coauthor withdraws permission.

Keep the stale update forbidden. Let the creator deliberately import a permitted copy as a **new** part in today's edition. Both floats might look identical. One is accidental contamination, the other an authored quotation. If permission disappears, replace the quoted asset with a generic locally created silhouette. The two histories now predict different outcomes. A creator has supplied a new case for a checker to explore.

**Try to disprove it.** Place the two otherwise identical floats on paper. Hand the coauthor a card that withdraws yesterday's contribution. Let the builder show what should disappear. Repeat with a plain editor example. If the art metaphor invents an expectation that disappears outside the story, keep the idea local to the game.

## Other worlds can coexist

| World | What brings friends back | What could transfer |
| --- | --- | --- |
| Moonkeepers | Two crews try to steal the one moon during a blackout. | Verify committed ownership on the same handoff component. Two glowing avatars may be a harmless animation. |
| The workshop that sleeps | Slam the door while a friend's elaborate machine is running. Each neighborhood can choose its own bedtime rule. | Compare choices to a real detach decision. A preference is not a process-lifecycle guarantee. |
| Lantern surgery | Undo one builder's work without dropping another's lanterns. Stitch a lantern through two supports. | Test dependency-sensitive undo against a shared editor engine. Independent and dependent edits need separate controls. |
| Impossible post | Builders publish a ghost run of a letter arriving before its own stamp. Friends try to beat it. | A replay can distinguish a presentation shortcut from a forbidden transition. Check the model and application separately. |

## What might grow around it

A studio could commission a festival around a difficult component. Creators could license reusable streets. A sponsor could fund the parade without buying its verdict. Credit the street builder, remix author and independent reproducer separately. No payout per anomaly or time spent. Keep an ordinary free-play festival even if testing finds nothing. See [[research/human-correctness-market]].

Compare a machine explorer, a machine given the same player-authored streets, and friends actually playing them at matched cost. If the second arm wins, the value is level design. If the third wins, identify the extra strategy. If none add discoveries, measure enjoyment separately and drop claims about testing. Compare new properties against a plain storyboard with identical information. A rule is interesting when it changes a prediction on a held-out history.

Three independent possibilities survive. People might search better, invent better problems for machines, or choose which consequences deserve a rule. A world can succeed on any combination, including delight alone.