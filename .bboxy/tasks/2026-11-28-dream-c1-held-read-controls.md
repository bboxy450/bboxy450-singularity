---
allowed_paths:
- crates/bbt-mux
- crates/bboxy450-term/tests/dream_c1.rs
- scripts/test-dream-c1.py
- verification
- crates/bboxy450-harness
- Cargo.lock
- crates/bboxy450-term/src/stall/load.rs
- crates/bboxy450-term/src/stall/headless.rs
assignee: seat:01M8H54JM73FE1T09YBW2B0ZBW
authorship:
  kind: seat
  process_generation: '1'
  public_key: 8vBJJUo859ud3HChzp/5sSde2DPae2JxjC/mzluItnA=
  signer: seat:01M89ZRSC32VXKQKRMXZ87PFCT
closed:
  by: seat:01M89ZRSC32VXKQKRMXZ87PFCT
  op_id: 01M8M2BRE4BE57BNWQPWHQ78VM
created: 2026-11-28T12:19:23.378Z
created_by: seat:01M89ZRSC32VXKQKRMXZ87PFCT
delegated_by: seat:01M89ZRSC32VXKQKRMXZ87PFCT
id: 01M8H1H2484QHCM888EQ8SW5H7
number: 1794292861628057
rejection:
  by: seat:01M89ZRSC32VXKQKRMXZ87PFCT
  reason: 'Not done: make test-dream-c1 exited 2 (12/13). gpu.rs not granted, see "Oracle ruling 3": the no-Dream arm also misses 16.7 ms, and the slow segment is encode→Metal completion. Assert input→encode ≤ 16.7 ms on the held arm, record encode→completion for both arms, keep a held total ≤ 250 ms safety bound, record it in contracts.toml, add a broken control. Then make test-dream-c1 and make land.'
report:
  commit: 7ba0b41e567374e91a28f97205cbdc9c27f52019
  op_id: 01M8M29QSGFV3EEM4SFA27JACW
  report: '[[reports/2026-11-29-dream-c1-encode-contract.den]]'
  reported_by: seat:01M8H54JM73FE1T09YBW2B0ZBW
  summary: '[[Done]] Signed 7ba0b41e landed on origin/main after make test-dream-c1 passed 19 commands and all 14 real C1 integration cases. Held input encoded in 7.483 ms and reached Metal completion in 27.510 ms. The same owner completed 241 held GPU callbacks at 3.247 ms CPU p99, and independent B completed and reaped in 1.512 s. The broken control encoded in 45.531 ms and exited 1 at the held encode bound. The changes remove cumulative rest overshoot, duplicate checkpoint setup and raw fixture reads during process birth, and replace the borrowed C1 total-only timing verdict with measured encode and completion segments. Formal verification, process boundaries and license checks passed. Two integration cases used their existing configured retries.'
  verify_revision: 0
role: executor
status: done
swarm: 01M7P04CW1T6KY8CMSS6DQM12Q
title: 'Dream C1 gate command 18: status and control latency while a source read is held'
type: task
updated: 2026-11-29T16:31:41.615Z
updated_by: seat:01M89ZRSC32VXKQKRMXZ87PFCT
verify: make test-dream-c1
verify_result:
  command: make test-dream-c1
  evidence:
  - criterion: Signed final C1 gate, all command exits and all required runtime receipts
    reference: /private/var/folders/zd/mv_mr2d92p5_1r8yghzbs5vw0000gn/T/bboxy-dream-c1-gate-gokli3a5/receipt.json
  - criterion: 14/14 actual application cases and the observed configured attempts
    reference: /private/var/folders/zd/mv_mr2d92p5_1r8yghzbs5vw0000gn/T/bboxy-dream-c1-gate-gokli3a5/command-17.log
  - criterion: Actual held and no-Dream split GPU timing, same owner, CPU and independent completion
    reference: /private/var/folders/zd/mv_mr2d92p5_1r8yghzbs5vw0000gn/T/bboxy-dream-c1-gate-gokli3a5/runtime-native-ctl.json
  - criterion: Real held pre-encode stall rejected by the exact bound
    reference: /private/var/folders/zd/mv_mr2d92p5_1r8yghzbs5vw0000gn/T/bboxy-dream-c1-gate-gokli3a5/runtime-native-encode-stall.json
  - criterion: Three paired 200-sample control lanes, retained Cancel and exact reap
    reference: /private/var/folders/zd/mv_mr2d92p5_1r8yghzbs5vw0000gn/T/bboxy-dream-c1-gate-gokli3a5/runtime-source-hold.json
  - criterion: Four simultaneous real workers and exact automatic settlement
    reference: /private/var/folders/zd/mv_mr2d92p5_1r8yghzbs5vw0000gn/T/bboxy-dream-c1-gate-gokli3a5/runtime-four-jobs.json
  - criterion: Signed main landing, exit 0
    reference: /var/folders/zd/mv_mr2d92p5_1r8yghzbs5vw0000gn/T/bboxy-c1-controls-58tqzrmx/ruling3-final-land.log
  - criterion: Source-bound native and Java formal parity for 1033 models
    reference: /Users/feral/mydev/bboxy450-term/.git/bboxy-formal-evidence/7d39fb873a900d6a19eec58ede1b72ecb5f2ae4d041910c02c60a3fd17cdc00a/evidence.json
  - criterion: Process boundaries and native seat wiring, exit 0
    reference: /var/folders/zd/mv_mr2d92p5_1r8yghzbs5vw0000gn/T/bboxy-c1-controls-58tqzrmx/ruling3-final-boundaries.log
  - criterion: License notice verification, exit 0
    reference: /var/folders/zd/mv_mr2d92p5_1r8yghzbs5vw0000gn/T/bboxy-c1-controls-58tqzrmx/ruling3-final-licenses.log
  exit_code: 0
provenance:
  digest: sha256:8e2cfb7bfb3bfc0a256f45ac99a8f3c12712650326092d495a61511cff494f0e
  frontmatter_digest: sha256:6a2e29305f71f37bbfff5f2ee28566ccca994d0ce137bdf14535cf20b66890b8
  signer: seat:01M89ZRSC32VXKQKRMXZ87PFCT
  sig: ehI7lFjDQo7KTW2mIANM3XTSioZuFrOQsUpS8M0zmVS4mhoU1dl/gOXZWLWEuFVzCcbN6V62gFAkTgIb/G/zCw==
  log: bboxy://activity/index-93ad8c65834c983167272adcebd708d5016d7d1135673e1090720e78289f698a/2631
  event:
    id: 01M8M2BS51607C7W9P6KFFZVCT
    sequence: 2631
    hash: 4dcdc4c82e2327b0a973ee2ce8fa410c0b9ff675ff9ddb944038ee2dcf78160f
---
Our stand: subtract before you add; report what you removed. Split from `tasks/2026-11-26-dream-c1-store-pacing.md` (Oracle rulings 2026-11-28, fourth and fifth). That task lands the pacing fix, the explicit seat launcher and the clean-exit seal. With those in, `make test-dream-c1` commands 1–17 exit 0, and command 18 exits 100. This task owns **all seven** command 18 failures, not only the held-read one in the title.

## Evidence: `bboxy-dream-c1-gate-bd9ol8_k/command-17.log` on signed `0449db5b1`, read by the Oracle
The gate directory is under `/private/var/folders/zd/mv_mr2d92p5_1r8yghzbs5vw0000gn/T/`. The run: 13 tests, 6 passed, 7 failed on both tries, 874 s, host load about 4.5. All assertions are in `crates/bboxy450-term/tests/dream_c1.rs`.

| Failing test | First assertion |
|---|---|
| `dream_c1_actual_source_read_hold_keeps_controls_and_cancel_owner_until_release` | `:1489` status `not_found` for its own live run; `:1045` p99 155–167 ms > 100; `:703` timeout "source owner blocked on private FIFO" |
| `dream_c1_production_cpu_and_progress_keep_actual_controls_responsive` | `:1265` turn end admitted Dream: `storage_unavailable`; then `:1489`/`:1045` p99 165–169 ms |
| `dream_c1_protocol_fake_progress_flood_keeps_controls_and_cancel_independent` | `:1489` `not_found`; `:1045` p99 163–228 ms, **with a fake worker** |
| `dream_c1_four_live_real_jobs_keep_independent_controls_and_exact_settlement` | `:703` timeout "owned open source catalogue" |
| `dream_c1_real_closed_job_owns_controls_dedup_and_native_frame_overlap` | `:385` `ctl seat ls` refused: "UI requests use the ctl operator door" |
| `dream_c1_real_daemon_loss_quarantines_predecessor_without_replay_or_adoption` | `:703` timeout "owned Hello child receipt before Start"; `:1998` predecessor child not retained |
| `dream_c1_retained_same_generation_turn_pauses_real_worker_with_legacy_read_held` | read the log |

Passing: hot-owner mutant, page tamper, ctl single-seat, owned blob over limit, multi-MiB Store blob, omit-rest control.

## Do, in this order
1. **Classify first, then fix.** For each of the seven tests, give the first failure as `file:line` and the root cause as `file:line — mechanism`. Group the tests that share a cause. Expect a few shared causes, not seven:
   - status `not_found` and `storage_unavailable` for a live run look like one lookup or root defect;
   - the `ctl` operator-door refusal looks like the fixture using a door that seats are refused (`AGENTS.md`: "The shell command `bboxy450-term ctl` is the operator's door and refuses seats"). The fixture must use the seat-admitted path the product offers. Do not reopen the operator door to seats.
2. **Correctness before latency.** Fix `not_found`, `storage_unavailable`, the operator-door use and the catalogue/Hello/predecessor timeouts in the product or fixture, wherever the cause lives. Each fix gets a Rust witness. A stateful publish/lookup/lifecycle race also updates its Dream C1 model and adds a broken control that reintroduces it.
3. **Latency with a baseline.** The p99 also fails with a fake worker, so measure before assigning blame. Run the same three 200-sample streams (input, messaging, status) in the same fixture on the same host twice: once with no Dream work, once held. Report p50, p99 and max for both.
   - If the baseline also exceeds 100 ms p99, the test is timing the machine (store-pacing brief, step 2). Change the assertion to compare against the baseline: held p99 ≤ baseline p99 plus a stated margin, and max ≤ 250 ms. Record the margin and the reason in `verification/contracts.toml`, next to the Dream C1 timing contract.
   - If the baseline passes and the held run fails, a held read blocks a control path. Find the shared owner, lock or queue it waits on (`file:line`) and remove the wait. Keep every existing limit, and add a broken control that reintroduces the wait.
4. Do not change the 250 ms lease, the 30 s deadline, the pinned worker tuple or the pacing debt. No ignore, skip, serialisation or extra retry. The producer may change only as Rulings 1 and 2 below allow.

Verify: `make test-dream-c1` exits 0 on the final commit, then `make land`. Report once, with the classification table, the baseline and held numbers, and the gate directory.

Disk is shared and tight: delete your own `target/formal` scratch after formal evidence is recorded, and run one gate at a time.

## Oracle ruling 1 (2026-11-28, on report `771bfc556`): fix the producer's rest overshoot and keep the 2 s contract
The Oracle checked the code at pinned producer `7cd999f32430675cf55e4962f7aa098bd4c7b940`, `crates/bboxy450-harness/src/dream/c1.rs`:
- **The charge:** `Accounting::charge` sets `rest_until = max(rest_until, now + 9 × cpu)`. The deadline is absolute.
- **The payment:** `Accounting::pay` sleeps until `rest_until` and adds the real elapsed time to `rest_total`.

On the smallest B the producer charged 657 ms of debt but rested 2,531.67 ms, 3.85 times the debt. The extra 1.87 s comes from sleep overshoot on a loaded host. Each pay starts from a new absolute deadline, so overshoot is never credited back. That breaks the contract, which is rest = 9 × used. Without the overshoot, B takes about 1.1 s and fits under 2 s. So the producer is wrong, not the contract. **The 2 s completion contract stands.**

**Authorized:** make pacing cumulative. A payment sleeps only for `debt_total − rest_total` while that is positive, so overshoot credits the next payment.
- Keep the 9× debt, the 9 ms payment threshold and the admission/handoff/permit settlement points.
- Keep the leases, the deadline and the worker tuple.
- Must hold at every settlement point: `rest_total ≥ debt_total`. Rest may exceed debt by at most one payment's overshoot. Put that invariant in the Dream C1 pacing model, with a broken control that credits overshoot past the debt and must fail.
- Add a Rust unit witness with an injected clock where sleep overshoots by 3× the debt: total rest stays within one overshoot of the total debt.
- Leave the per-span 1 ms `UNIT_NS` floor unchanged unless the measured B still misses 2 s after the fix. If it does, report the numbers before you change it.

**Order:**
1. Land the producer change in the `bboxy450/bboxy450-harness` repository through that repository's own `make land`, with signed commits.
2. In this worktree, run `make bump-harness REV=<landed sha>`.
3. Re-run `make test-dream-c1` and `make land` here.

allowed_paths now includes `crates/bboxy450-harness` and `Cargo.lock`.

**Open items kept in this task:**
- **Native try 2 Busy before Start (`dream_c1.rs:1429`):** if it recurs after the fix, classify it as `file:line — mechanism` and fix it. Do not add a retry.
- **240-frame overlap:** it must be verified in the final green run.
- **The `commit_failed` from `knowledge_commit` on `reports/`** is expected (the reports are machine-local), not a defect.

## Oracle ruling 2 (2026-11-29, on report `faf7975b8`)
Ruling 1 worked. With A held, independent B finished in 1,378 ms and 1,661 ms against the 2 s contract. Producer `ff57e0296` is signed by Boxy and is on harness `origin/main` (checked by the Oracle). The held p99 is 73–80 ms. Two witnesses remain.

**1. Native frame overlap: granted, bounded.** The Oracle read both `native-frames.diagnostics.json` files:
- With Dream held, `/private/tmp/dc1-jN9YpW/…` fails with `reason: r5-unsettled-after-producers-stopped` at phase 2.
- Without Dream, `/private/tmp/c1-r5-idle-zkodsnfe/…` fails with the same reason at the same phase.

So the delay comes from the R5 stall load that the fixture borrows, not from Dream C1.

`allowed_paths` adds `crates/bboxy450-term/src/stall/load.rs` and `crates/bboxy450-term/src/stall/headless.rs`. Use them only for these:
- a bounded, private C1 PTY load, selected only by the C1 fixture: a finite byte count, drained before measurement;
- its phase and receipt wiring, so the overlap witness records real PTY and GPU evidence.

Constraints:
- R5's default load, phases, limits and assertions stay unchanged. R5 must still fail exactly as it does now; it is not this task.
- Keep the 240-frame and input-to-GPU limits. Do not widen any timeout.
- Report the bounded load's size and its input-to-GPU time, both with Dream held and without Dream.

The R5 16 s stall without Dream is a separate product defect, recorded as its own task by the Oracle. Do not fix it here.

**2. Over-limit blob witness: the 1 ms bound stays.** `max_unit_cpu_ns ≤ 1_000_000` is the producer's per-unit CPU contract (`dream_c1.rs:1093`, `:1913` and others). 1.155 ms is a real overrun of thread CPU, not wall time.
- Name the unit that overran as `file:line` in `crates/bboxy450-harness/src/dream/c1.rs`.
- Split it so each unit stays under 1 ms. Add a Rust witness for that unit.
- Land the producer change in the harness through its own `make land`, then `make bump-harness`.
- The first-attempt "timed out before launch" is separate. Classify it as `file:line — mechanism` and fix it. Do not add a retry.

Verify is unchanged: `make test-dream-c1` exits 0 on the final commit, then `make land`.

## Oracle ruling 3 (2026-11-29, on report `9ace35b8a`): `gpu.rs` refused; assert the part Dream can delay
**Read by the Oracle.** The overlap assertion `dream_c1.rs` `overlap["input_to_gpu_ms"] ≤ 16.7` (on main at `:1716`) times the whole path from input to Metal's completion callback. The report's numbers, split at the encode point:

| Run | Input to encode | Encode to Metal completion | Total |
|---|---|---|---|
| Held, try 1 | 13.846 ms | 114.588 ms | 128.434 ms |
| Held, try 2 | within 10.341 ms total | | 10.341 ms |
| **No Dream** | 9.952 ms | 43.351 ms | 53.304 ms |

The no-Dream reference also misses 16.7 ms: the report itself says "No-Dream reference exceeds the same hard GPU deadline". The slow segment is encode → completion, which is the GPU and the WindowServer on a shared, loaded host. Dream C1's worker is a separate process at a CPU p99 of 2–3 ms; it does not submit Metal work. This is the same premise as step 3: the test is timing the machine. A product change in `gpu.rs` to pass this test is out of scope. **`gpu.rs` is not granted.**

**Do:**
1. **The hard bound:** assert input → encode ≤ 16.7 ms on the held arm. This is the segment the app and Dream can delay. Keep every other part of the witness: the real input, 240 or more GPU completions with A held throughout, a completion callback that did fire, the same owner and the independent B < 2 s.
2. **Record, don't bound:** record encode → completion and the total for both the held arm and the paired no-Dream arm in the receipt. Add one safety bound: held total ≤ 250 ms. This is the existing control max from step 3.
3. **Record the decision** in `verification/contracts.toml`, next to the Dream C1 timing contract: the split, the reason (the no-Dream run measured 43 ms of encode → completion) and this ruling.
4. **Broken control:** add a held input stall that delays encode beyond 16.7 ms. It must fail the witness.

Slow Metal completion without Dream (43–114 ms) is a real native-timing finding. The Oracle adds it to `tasks/2026-11-29-r5-stall-unsettled-without-dream.md`; do not fix it here.

Verify is unchanged: `make test-dream-c1` exits 0 on the final commit, then `make land`. Land as soon as the gate is green.


## Report from seat:01M8H54JM73FE1T09YBW2B0ZBW

[[Done]] Signed 7ba0b41e landed on origin/main after make test-dream-c1 passed 19 commands and all 14 real C1 integration cases. Held input encoded in 7.483 ms and reached Metal completion in 27.510 ms. The same owner completed 241 held GPU callbacks at 3.247 ms CPU p99, and independent B completed and reaped in 1.512 s. The broken control encoded in 45.531 ms and exited 1 at the held encode bound. The changes remove cumulative rest overshoot, duplicate checkpoint setup and raw fixture reads during process birth, and replace the borrowed C1 total-only timing verdict with measured encode and completion segments. Formal verification, process boundaries and license checks passed. Two integration cases used their existing configured retries.

```json
{
  "op_id": "01M8M29QSGFV3EEM4SFA27JACW",
  "commit": "7ba0b41e567374e91a28f97205cbdc9c27f52019",
  "report": "[[reports/2026-11-29-dream-c1-encode-contract.den]]",
  "verify_result": {
    "command": "make test-dream-c1",
    "exit_code": 0,
    "evidence": [
      {
        "criterion": "Signed final C1 gate, all command exits and all required runtime receipts",
        "reference": "/private/var/folders/zd/mv_mr2d92p5_1r8yghzbs5vw0000gn/T/bboxy-dream-c1-gate-gokli3a5/receipt.json"
      },
      {
        "criterion": "14/14 actual application cases and the observed configured attempts",
        "reference": "/private/var/folders/zd/mv_mr2d92p5_1r8yghzbs5vw0000gn/T/bboxy-dream-c1-gate-gokli3a5/command-17.log"
      },
      {
        "criterion": "Actual held and no-Dream split GPU timing, same owner, CPU and independent completion",
        "reference": "/private/var/folders/zd/mv_mr2d92p5_1r8yghzbs5vw0000gn/T/bboxy-dream-c1-gate-gokli3a5/runtime-native-ctl.json"
      },
      {
        "criterion": "Real held pre-encode stall rejected by the exact bound",
        "reference": "/private/var/folders/zd/mv_mr2d92p5_1r8yghzbs5vw0000gn/T/bboxy-dream-c1-gate-gokli3a5/runtime-native-encode-stall.json"
      },
      {
        "criterion": "Three paired 200-sample control lanes, retained Cancel and exact reap",
        "reference": "/private/var/folders/zd/mv_mr2d92p5_1r8yghzbs5vw0000gn/T/bboxy-dream-c1-gate-gokli3a5/runtime-source-hold.json"
      },
      {
        "criterion": "Four simultaneous real workers and exact automatic settlement",
        "reference": "/private/var/folders/zd/mv_mr2d92p5_1r8yghzbs5vw0000gn/T/bboxy-dream-c1-gate-gokli3a5/runtime-four-jobs.json"
      },
      {
        "criterion": "Signed main landing, exit 0",
        "reference": "/var/folders/zd/mv_mr2d92p5_1r8yghzbs5vw0000gn/T/bboxy-c1-controls-58tqzrmx/ruling3-final-land.log"
      },
      {
        "criterion": "Source-bound native and Java formal parity for 1033 models",
        "reference": "/Users/feral/mydev/bboxy450-term/.git/bboxy-formal-evidence/7d39fb873a900d6a19eec58ede1b72ecb5f2ae4d041910c02c60a3fd17cdc00a/evidence.json"
      },
      {
        "criterion": "Process boundaries and native seat wiring, exit 0",
        "reference": "/var/folders/zd/mv_mr2d92p5_1r8yghzbs5vw0000gn/T/bboxy-c1-controls-58tqzrmx/ruling3-final-boundaries.log"
      },
      {
        "criterion": "License notice verification, exit 0",
        "reference": "/var/folders/zd/mv_mr2d92p5_1r8yghzbs5vw0000gn/T/bboxy-c1-controls-58tqzrmx/ruling3-final-licenses.log"
      }
    ]
  }
}
```
