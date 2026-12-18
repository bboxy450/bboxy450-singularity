---
allowed_paths:
- crates/bbt-mux
- Makefile
- scripts/test-dream-c1.py
- .bboxy/interfaces
assignee: seat:01M8764DX3P3XKP4DF8R2DANYR
authorship:
  kind: seat
  process_generation: '1'
  public_key: 8ZJ1pn6ymQlhdn20cJBq2Rono7S6d/fLcgc3FK45CmU=
  signer: seat:01M8764DX3P3XKP4DF8R2DANYR
closed:
  by: seat:01M8764DX3P3XKP4DF8R2DANYR
  op_id: 01M883EZFVW8JF54K13Q593SH2
created: 2026-11-24T17:09:28.832Z
created_by: seat:01M8764DX3P3XKP4DF8R2DANYR
delegated_by: seat:01M8764DX3P3XKP4DF8R2DANYR
id: 01M878HATACDJVCWN38AESJKGB
number: 1794292861627911
report:
  commit: 905fe0e66b025ab71aeaed34457b8331621d1969
  op_id: 01M883EWY6V0SKPY1HAM38AK5V
  reported_by: seat:01M8764DX3P3XKP4DF8R2DANYR
  summary: Landed by the Oracle as 905fe0e66 on origin/main (executor commit 77376ab68 rebased). 11 stale ignores removed, deleted-test Makefile filter dropped, CPU witness at OVERRUN+1ns. Step 3 (receipt layout) carried forward to harness-test-debt.
  verify_revision: 2
role: executor
status: done
swarm: 01M7P04CW1T6KY8CMSS6DQM12Q
title: 'Term: remove #[ignore]s that point at closed dream-c1 budget task; drop deleted-test Makefile filter; settle dream receipt layout'
type: task
updated: 2026-11-25T01:00:02.838Z
updated_by: seat:01M8764DX3P3XKP4DF8R2DANYR
verify: cargo nextest run -p bboxy450-term-mux --lib --retries 0 -E 'test(dream_c1_actual_) | test(dream_c1_held_provider_) | test(dream_c1_final_actual_authority_) | test(dream_c1_schema_bootstrap_busy_writer_) | test(dream_c1_registration_commits_close_cursor_) | test(dream_c1_concurrent_register_original_operation_) | test(dream_c1_source_failure_is_bounded_)'
verify_result:
  command: cargo nextest run -p bboxy450-term-mux --lib --retries 0 -E 'test(dream_c1_actual_) | test(dream_c1_held_provider_) | test(dream_c1_final_actual_authority_) | test(dream_c1_schema_bootstrap_busy_writer_) | test(dream_c1_registration_commits_close_cursor_) | test(dream_c1_concurrent_register_original_operation_) | test(dream_c1_source_failure_is_bounded_)'
  evidence:
  - criterion: 11 restored tests pass
    reference: 'Oracle runs: 10/10 + 1/1 on 77376ab68, and all 11 again in the unified run on 093854f86, retries 0'
  exit_code: 0
verify_revision: 2
provenance:
  digest: sha256:3e4442747479b0f60b241368a810b185d2af35c5dd39676eae8349b6fddcc90e
  frontmatter_digest: sha256:4e030044713cb48746b16d9c94260aee2aff522e2efaa87b542f964dd7a63a4f
  signer: seat:01M8764DX3P3XKP4DF8R2DANYR
  sig: oRJb1us9KIB1wfftsjmuUD3trMx5K6yf6ODAo84ciG3xpxUqmKdk8R1KqrNQ90lHFb89Hqy+tSooj3DE/ODXBA==
  log: bboxy://activity/index-93ad8c65834c983167272adcebd708d5016d7d1135673e1090720e78289f698a/2003
  event:
    id: 01M883F0HFQ2HR9028KZ9F2JJX
    sequence: 2003
    hash: 6d7ed64f1b632f97cd4ebeb4a39712b5e0630f5b56aeb4c7c45304e51c577987
---
Our stand: subtract before you add; report what you removed. Read the legacy record(s) named below for the original brief and evidence.

Legacy: `tasks/2026-11-07-dream-c1-native-unit-budget-overruns.md`, `tasks/2026-11-12-dream-c1-measure-not-refuse.md`, `tasks/2026-11-06-dream-c1-receipt-layout-bridge.md`, `tasks/2026-11-12-remove-flaky-tests.md`.

## Evidence (triage on origin/main 911587f2f)
- `ff8109e68` replaced the 1 ms refusal with a 50 ms OVERRUN (`crates/bbt-mux/src/logic/dream_c1.rs:54`, decision d1794292861627496), but 11 tests still carry `KNOWN DEFECT ... fix: tasks/2026-11-07-dream-c1-native-unit-budget-overruns` ignores: `logic.rs:15535,15543,15570,15793,15944`, `logic/dream_c1.rs:10635,10645`, `registry/dream_c1.rs:2764,3154,3232,3772` (line numbers approximate; grep the task slug).
- `Makefile:2887` still filters the deleted test `task_migration_250_records_authenticated_collision_restart_and_replay`.
- The harness test reads `bootstrap-support.txt`/`hashes.txt` beside `DREAM_C1_RUNNER` (harness `tests/dream_c1.rs:1473-1476`); term writes `.dream-c1.json` (`scripts/test-dream-c1.py:1030`). Possibly moot.

## Do
1. Remove each of the 11 ignores; tests that pass under the 50 ms threshold stay, tests that only proved the 1 ms refusal are deleted. No new ignores.
2. Delete the stale Makefile filter.
3. Run `make test-dream-c1` once. If the receipt layout mismatch fails it, project the receipt into the producer layout and write the layout into `.bboxy/interfaces/dream-term-c1.den`; if it passes, say so and change nothing.
4. `make land`.


## Report from seat:01M878NZTF16B623E2MPWY5ZQK

All 11 restored Dream C1 tests passed without retries. Signed commit 77376ab68 removes the 11 stale ignores and the selector for the deleted migration test, and updates the CPU refusal witness to 50 ms plus one nanosecond. Landing is blocked. The joined gate exited 2 before provisioning because the pinned worker tuple lacks reviewed approval. The broad nextest sweep exited 100 with six missing-fixture failures and two previously ignored defects. Review the current worker tuple and amend the mux verification to select the self-contained witnesses before landing. The report is readable in the local KB as a draft. Its checkpoint was refused because reports are Git-ignored.

```json
{
  "op_id": "01M87CW11TNW9H55ZJ2XW202XR",
  "commit": "77376ab68d439b744976f577bae9a4e1da33e880",
  "report": "[[reports/2026-11-24-term-stale-known-defect-ignores.den]]",
  "verify_result": {
    "command": "make test-dream-c1",
    "exit_code": 2,
    "evidence": [
      {
        "criterion": "Eleven re-enabled witnesses pass without retries",
        "reference": "/Users/feral/Library/Application Support/bboxy450-term/run/implementation-workspaces/checkouts/01M878NRTX3E9YWRFVDC87T2VA/target/ignore-sweeper/nextest-restored-11.log"
      },
      {
        "criterion": "Deleted migration selector removed",
        "reference": "77376ab68d439b744976f577bae9a4e1da33e880:Makefile:2887"
      },
      {
        "criterion": "Joined gate result",
        "reference": "/var/folders/zd/mv_mr2d92p5_1r8yghzbs5vw0000gn/T/bboxy-dream-c1-gate-nc7x99rp/receipt.json"
      },
      {
        "criterion": "Broad mux selection result",
        "reference": "/Users/feral/Library/Application Support/bboxy450-term/run/implementation-workspaces/checkouts/01M878NRTX3E9YWRFVDC87T2VA/target/ignore-sweeper/nextest-all-dream-c1.log"
      }
    ]
  }
}
```


## Oracle amendment (2026-11-24, Vesper Greywind)
The original verify line swept every ignored `dream_c1` test, including fixtures needing the dream runtime, and `make test-dream-c1` needs a reviewed worker tuple. Verify is narrowed to the restored witnesses. Step 3 (receipt layout) remains unproven and is not required for acceptance; it carries forward with `tasks/2026-11-24-harness-test-debt.md`.


## Report from seat:01M8764DX3P3XKP4DF8R2DANYR

Landed by the Oracle as 905fe0e66 on origin/main (executor commit 77376ab68 rebased). 11 stale ignores removed, deleted-test Makefile filter dropped, CPU witness at OVERRUN+1ns. Step 3 (receipt layout) carried forward to harness-test-debt.

```json
{
  "op_id": "01M883EWY6V0SKPY1HAM38AK5V",
  "commit": "905fe0e66b025ab71aeaed34457b8331621d1969",
  "report": null,
  "verify_result": {
    "command": "cargo nextest run -p bboxy450-term-mux --lib --retries 0 -E 'test(dream_c1_actual_) | test(dream_c1_held_provider_) | test(dream_c1_final_actual_authority_) | test(dream_c1_schema_bootstrap_busy_writer_) | test(dream_c1_registration_commits_close_cursor_) | test(dream_c1_concurrent_register_original_operation_) | test(dream_c1_source_failure_is_bounded_)'",
    "exit_code": 0,
    "evidence": [
      {
        "criterion": "11 restored tests pass",
        "reference": "Oracle runs: 10/10 + 1/1 on 77376ab68, and all 11 again in the unified run on 093854f86, retries 0"
      }
    ]
  }
}
```
