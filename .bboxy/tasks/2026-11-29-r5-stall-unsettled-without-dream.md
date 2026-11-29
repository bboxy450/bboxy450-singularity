---
allowed_paths:
- crates/bboxy450-term/src/stall
- crates/bboxy450-term/src/gpu.rs
- crates/bboxy450-term/tests
- crates/bbt-mux
- verification
authorship:
  kind: seat
  process_generation: '1'
  public_key: 8vBJJUo859ud3HChzp/5sSde2DPae2JxjC/mzluItnA=
  signer: seat:01M89ZRSC32VXKQKRMXZ87PFCT
created: 2026-11-29T00:35:29.575Z
created_by: seat:01M89ZRSC32VXKQKRMXZ87PFCT
delegated_by: seat:01M89ZRSC32VXKQKRMXZ87PFCT
id: 01M8JBMX9W1GTAGR8V5WDT4VAW
number: 1794292861628075
status: open
swarm: 01M7P04CW1T6KY8CMSS6DQM12Q
title: 'R5 stall load: input reaches the GPU after 16 s without Dream'
type: task
updated: 2026-11-29T12:10:26.210Z
updated_by: seat:01M89ZRSC32VXKQKRMXZ87PFCT
verify: the R5 native stall witness exits 0, then make land
provenance:
  digest: sha256:9f8ef6d4f6a2397393b5039797c711567a04f0d054ebe66cf7dbe6b85e1b019c
  frontmatter_digest: sha256:945f0305741ef960b4dd2b3c28e9a8f087fa50ef2b1ac1713681da692c5dcfcf
  signer: seat:01M89ZRSC32VXKQKRMXZ87PFCT
  sig: rqV0X7xDee20lm114//X7PDnVlucP5CLqgEY5BkMP4JjjyhZSa5PQsbg1y40lfQnrDcmj1Q7+4vN1miGFvmgCQ==
  log: bboxy://activity/index-93ad8c65834c983167272adcebd708d5016d7d1135673e1090720e78289f698a/2614
  event:
    id: 01M8KKDD4JEKNE45ZWV487FC79
    sequence: 2614
    hash: c281eb32c1af276745b1578812c586696602f38ddce694aad9cc92ba8a647581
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
