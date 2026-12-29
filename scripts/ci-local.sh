#!/bin/sh
# bboxy450-term — https://github.com/bboxy450/bboxy450-term
# LicenseRef-bboxy450-Software-License-1.0-Draft; keep accurate source credit on reuse.
# Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
# Local CI: the same gates as .github/workflows/ci.yml, run before every handoff and acceptance.
# Run it in a clean worktree of the commit being handed off, never in the shared tree:
#   git worktree add --detach /tmp/ci-<name> <sha>; cd there; sh scripts/ci-local.sh
# Usage: sh scripts/ci-local.sh [--parity] [--slow]
# The watcher's --after-tests continuation reports post-test checks only.
# --parity runs visual parity; --slow also runs the scale gates.
set -eu
make sync-den
printf 'ci-local: Den %s\n' "$(git -C .bboxy rev-parse HEAD)"
sh "$(dirname "$0")/qos.sh" utility python3 -I "$(dirname "$0")/harness-submodule.py"
gate_clean() {
    [ -z "$(git status --porcelain --untracked-files=no)" ] &&
    [ -z "$(git ls-files --others --exclude-standard -- crates scripts verification lab design .cargo Cargo.toml Cargo.lock build.rs)" ]
}
if ! gate_clean; then echo 'ci-local: dirty source tree; no exact-SHA proof' >&2; exit 2; fi
if [ "${BBOXY_GATE_SLOT:-}" != none ]; then
    ci_entry=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
    exec python3 -I "$ci_entry/landing.py" ci-local "$@"
fi
after_tests=false
if [ "${1:-}" = --after-tests ]; then
    after_tests=true
    shift
fi
ci_source_root=$(git rev-parse --show-toplevel)
ci_source=$(git rev-parse HEAD)
cd "$ci_source_root"
ci_target=${CARGO_TARGET_DIR:-${BBOXY_CARGO_TARGET_DIR:-target}}
case "$ci_target" in /*) ;; *) ci_target="$ci_source_root/$ci_target" ;; esac
unset CARGO_TARGET_DIR
gate_sha=$ci_source
gate_mode=normal
[ "$#" -eq 0 ] || gate_mode=extended
[ "$after_tests" = false ] || gate_mode=after-tests
printf 'ci-local: source %s %s\n' "$gate_sha" "$gate_mode"
export BBOXY_CARGO_TARGET_DIR="$ci_target"
# The full gate builds eight wide (16 cores); a gate slot or caller may set its own.
export BBOXY_CARGO_JOBS="${BBOXY_CARGO_JOBS:-8}"
# shellcheck source=scripts/cache-env.sh
. ./scripts/cache-env.sh
# Keep profile environment identical across gates; it is part of the cache key.
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_PROFILE_DEV_OPT_LEVEL=1 CARGO_PROFILE_TEST_OPT_LEVEL=1 CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=true CARGO_PROFILE_TEST_DEBUG_ASSERTIONS=true
printf 'ci-local: checkout %s target %s\n' "$(pwd -P)" "$BBOXY_CARGO_TARGET_DIR"
# Resource observation has no cost threshold and is never a readiness gate.
ledger_helper="$(pwd)/scripts/resource-ledger.py"
BBOXY_LEDGER_AGENT=${BBOXY_LEDGER_AGENT:-worktree:$(pwd -P)}
BBOXY_LEDGER_BRANCH=${BBOXY_LEDGER_BRANCH:-$(git branch --show-current)}
BBOXY_LEDGER_SHA=$gate_sha
export BBOXY_LEDGER_AGENT BBOXY_LEDGER_BRANCH BBOXY_LEDGER_SHA
trace_check() {
    python3 -I "$ci_source_root/scripts/landing.py" trace-command -- "$@"
}
run_check() {
    trace_check "$@"
    "$@"
}
ledger() {
    ledger_stage=$1
    shift
    trace_check "$@"
    if [ -f "$ledger_helper" ]; then
        python3 -I "$ledger_helper" run "$ledger_stage" -- "$@"
    else
        "$@"
    fi
}
if [ -f "$ledger_helper" ]; then
    BBOXY_LEDGER_SAMPLER=$(python3 -I "$ledger_helper" start $$) || BBOXY_LEDGER_SAMPLER=''
    export BBOXY_LEDGER_SAMPLER
fi
# Stages the --after-tests continuation skips.
full() {
    if [ "$after_tests" = false ]; then ledger "$@"; fi
}
# Fail fast: every stage still runs, cheapest and most often red first. Scans and
# lints precede the test suites; the model check precedes the longer native
# harness stage; the capability control, which has not failed, runs last.
# Aggregate orchestration stays unclamped for explicit timing gates. Clamp
# ordinary interpreted leaves here; Cargo and Make classify their own trees.
full smoke sh scripts/qos.sh utility sh scripts/layering.sh
full integration python3 -I scripts/test-landing.py
if [ -f "$ledger_helper" ]; then
    full integration sh scripts/qos.sh utility python3 -I scripts/test-resource-ledger.py
fi
full integration sh scripts/qos.sh utility python3 -I scripts/test-landing-budget-controls.py --out "$BBOXY_CARGO_TARGET_DIR/landing-budget-controls"
ledger integration make test-capability-scan TARGET_DIR="$BBOXY_CARGO_TARGET_DIR"
full build cargo build --workspace --locked --target-dir "$BBOXY_CARGO_TARGET_DIR"
full build cargo clippy --workspace --all-targets --locked --target-dir "$BBOXY_CARGO_TARGET_DIR" -- -D warnings
ledger smoke sh scripts/qos.sh utility sh scripts/ui-lint.sh
# The workspace suite excludes the harness; test-harness-source below runs the
# whole harness suite from this workspace's source, the build that ships.
# Its CLOEXEC fixture and term-facing seats run in test-harness-native.
# The Dream C1 family asserts 1 ms per-unit CPU budgets on optimized code; it runs
# in its own gate, make test-dream-c1 (same filters, dream-c1-fixture profile), not
# here. scripts/landing.py DREAM_C1_GATE_TESTS names the same family.
dream='(package(bboxy450-term-mux) & (test(dream_c1) | test(dream_public_))) | (package(bboxy450-harness-wake-up) & (test(dream_c1) | test(dream_bootstrap) | binary(dream_c1) | binary(dream_bootstrap)))'
# Run the head-of-line, knowledge responsiveness and shutdown watchdog timing
# tests alone after the parallel suite. Both stages name the same workspace to
# reuse the build. Explicit targets skip a second doctest pass.
timed='package(bboxy450-term-mux) & (test(/^(logic::hol_tests::|logic::knowledge_responsiveness_tests::)/) | test(=logic::idle_command_tests::current_thread_shutdown_and_drop_have_an_external_watchdog))'
# The suite records each observed result; an invariant whose exact test passed
# here, first try, on this source and target, is not run again below.
coverage="$BBOXY_CARGO_TARGET_DIR/ci-local-coverage.json"
rm -f -- "$coverage"
export BBOXY_PRESUBMIT_ATTEMPT="ci-local.$$"
# Only the explicit replay target below selects a session directory.
unset BBOXY_SMOKE_SESSIONS
# The gate profile (.config/nextest.toml) runs six tests at once, integration
# binaries two at once as before, and the timing witnesses one at a time.
full unit env NEXTEST_PROFILE=gate BBOXY_PRESUBMIT_COVERAGE="$coverage" sh scripts/quarantine-test.sh --workspace --exclude bboxy450-harness --locked -E "not ($timed) & not ($dream)"
full unit env NEXTEST_TEST_THREADS=1 sh scripts/quarantine-test.sh --workspace --exclude bboxy450-harness --locked --lib --bins --tests -E "$timed"
ledger integration make test-formal TARGET_DIR="$BBOXY_CARGO_TARGET_DIR" FORMAL_REUSE=0
ledger integration make test-harness-source TARGET_DIR="$BBOXY_CARGO_TARGET_DIR"
ledger integration make test-harness-native TARGET_DIR="$BBOXY_CARGO_TARGET_DIR"
# Saved operator sessions are an explicit smoke input. Fixture tests run above.
if [ -n "${SESSIONS_DIR:-}" ]; then
    ledger integration make test-real-sessions "SESSIONS_DIR=$SESSIONS_DIR" TARGET_DIR="$BBOXY_CARGO_TARGET_DIR"
fi
# This real exec-environment control restores and hashes its source before
# returning; no other compilation runs while the broken variant is present.
ledger integration make test-capability-control TARGET_DIR="$BBOXY_CARGO_TARGET_DIR"
ledger build cargo build -p bboxy450-term --locked --target-dir "$BBOXY_CARGO_TARGET_DIR"
smoke_bin="$BBOXY_CARGO_TARGET_DIR/debug/bboxy450-singularity"
case "$smoke_bin" in
  /*) ;;
  *) smoke_bin="$(pwd)/$smoke_bin" ;;
esac
smoke_run=$(mktemp -d "${TMPDIR:-/tmp}/bboxy-smoke.XXXXXX")
# The real GUI has its own fixture inputs, as well as its own identity and sockets.
# Checkout/build provenance events are work, not an idle fixture.
mkdir "$smoke_run/repository" "$smoke_run/home"
if ledger smoke sh scripts/qos.sh utility env -i PATH="$PATH" TERM="${TERM:-xterm-256color}" LANG="${LANG:-en_US.UTF-8}" TMPDIR="${TMPDIR:-/tmp}" \
  HOME="$smoke_run/home" CODEX_HOME="$smoke_run/home/.codex" CLAUDE_CONFIG_DIR="$smoke_run/home/.claude" ZDOTDIR="$smoke_run/home" \
  "$smoke_bin" --headless --smoke --ctl --unattended --test-account "$smoke_run/account" \
  --run-dir "$smoke_run/run" --repository "$smoke_run/repository" </dev/null; then
  rm -rf -- "$smoke_run"
else
  smoke_status=$?
  echo "smoke failed; private run retained at $smoke_run" >&2
  exit "$smoke_status"
fi
# Full CI and the standalone gallery use the same unfiltered Make workflow.
for ci_option in "$@"; do
    if [ "$ci_option" = --parity ]; then
        ledger integration make parity-gallery TARGET_DIR="$BBOXY_CARGO_TARGET_DIR"
        set -- "$@" --covered-check 'sh scripts/parity.sh'
        break
    fi
done
# Invariants whose check is a stage above are not run a second time.
if [ "$after_tests" = false ]; then
    set -- "$@" --covered-tests "$coverage" --covered-check 'sh scripts/layering.sh' \
        --covered-check 'cargo clippy --workspace --all-targets --locked -- -D warnings'
fi
run_check sh scripts/invariants.sh "$@" --covered-check 'sh scripts/ui-lint.sh'
if ! gate_clean || [ "$(git rev-parse HEAD)" != "$gate_sha" ]; then
    echo 'ci-local: source changed during gate; no exact-SHA proof' >&2; exit 2
fi
if [ "$after_tests" = true ]; then
    echo "ci-local: post-test checks passed"
else
    echo "ci-local: all gates passed"
fi
printf 'ci-local: result %s %s 0\n' "$gate_sha" "$gate_mode"
