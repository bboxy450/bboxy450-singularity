---
allowed_paths:
- crates/bboxy450-term/src/stall
- crates/bboxy450-term/src/gpu.rs
- crates/bboxy450-term/tests
- crates/bbt-mux
- verification
authorship:
  kind: seat
  process_generation: '14'
  public_key: DkaudWNxbp/QZA7MF93YsQE9EH2rp6T5Kc8zmBZfqmo=
  signer: seat:01M9BY4QJ2H4XXRPHZH3ZX6NJE
created: 2026-11-29T00:35:29.575Z
created_by: seat:01M89ZRSC32VXKQKRMXZ87PFCT
delegated_by: seat:01M9BY4QJ2H4XXRPHZH3ZX6NJE
id: 01M8JBMX9W1GTAGR8V5WDT4VAW
number: 1794292861628075
reconciliation:
- by: seat:01M9BY4QJ2H4XXRPHZH3ZX6NJE
  disposition: cancelled
  evidence:
  - 'Operator request in this thread: close all the tasks'
  fresh_accepted: false
  kind: historical
  op_id: 01M9Q6R36NB9RMDRDBPMPFGVFQ
  previous_status: open
  reason: The operator requested closure of all tasks in this swarm. This open record had no current assignee or accepted verification.
status: done
swarm: 01M7P04CW1T6KY8CMSS6DQM12Q
title: 'R5 stall load: input reaches the GPU after 16 s without Dream'
type: task
updated: 2026-12-13T08:01:45.119Z
updated_by: seat:01M9BY4QJ2H4XXRPHZH3ZX6NJE
verify: the R5 native stall witness exits 0, then make land
provenance:
  digest: sha256:9f8ef6d4f6a2397393b5039797c711567a04f0d054ebe66cf7dbe6b85e1b019c
  frontmatter_digest: sha256:c819715d0d4a00fba5c911cd5d086fb8d21d4a3580841840bee679ce537231ad
  signer: seat:01M9BY4QJ2H4XXRPHZH3ZX6NJE
  sig: xWjTocCc5DMXvGwJYXxSHbm2X4NC6E4vhDvPnXOGCvvN+8C1qypNVpRMSw+7QhkvosMUfnVlA2Z8fl+320bzBQ==
  log: bboxy://activity/index-93ad8c65834c983167272adcebd708d5016d7d1135673e1090720e78289f698a/5416
  event:
    id: 01M9Q6R3SXFB78H70FP1GYDE46
    sequence: 5416
    hash: 9dac909d23830410c4a42992522a6b8c531502c819e6487a49467de26b6c2096
---
Our stand: subtract before you add; report what you removed. Split from `tasks/2026-11-28-dream-c1-held-read-controls.md` (Oracle rulings 2 and 3, 2026-11-29).

## Evidence, read by the Oracle
`/private/tmp/c1-r5-idle-zkodsnfe/native-frames.diagnostics.json` ran with no Dream work. The real R5 PTY load reached the GPU only after 16.181 s, failing with `reason: r5-unsettled-after-producers-stopped` at `phase_at_timeout: 2`. The Dream-held run (`/private/tmp/dc1-jN9YpW/…`) shows the same reason and phase after 14.912 s. Dream C1 is therefore not the cause.

**Second finding (ruling 3):** with a small, bounded 6,144-byte PTY load and no Dream, one input took 9.952 ms to encode and then 43.351 ms more until Metal's completion callback (`/private/tmp/dc1-iNUZnZ/native-frames.json`). A held run took 114.588 ms for the same encode-to-completion step. A frame is 16.7 ms.

## Do
1. **Classify** each delay as `file:line — mechanism`:
   - the PTY ring backlog: where it waits between producer stop and GPU publish, in `crates/bboxy450-term/src/stall/load.rs`, `headless.rs` and the mux PTY/ring path;
   - the encode-to-completion delay, in `crates/bboxy450-term/src/gpu.rs`. Measure host GPU and WindowServer load at the same time, so a machine cause and an app cause can be told apart.
2. **Remove the waits the app owns.** Keep every R5 limit and phase. Add a broken control that reintroduces each removed wait and must fail.
3. **Update the model** in `verification` when a lifecycle or arbitration change is made.

Do not change the bounded C1 load that the Dream C1 task adds.
