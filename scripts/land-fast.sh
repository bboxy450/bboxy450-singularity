#!/bin/sh
# Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
# LicenseRef-bboxy450-Software-License-1.0-Draft; credit copied/adapted/translated reuse.
# Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
# Lean landing (LAND.md), the default: rebase, lint and test the crates the diff
# touches (their lib/bin tests, plus each changed integration-test file), compile-
# check every crate that depends on them, push. LAND_MODE=wide also tests every
# dependent (scripts/affected.sh); Cargo.toml/Cargo.lock/toolchain changes select
# all. Niced, shared kache. The full gate stays available as `make land-full`.
set -eu
if [ "${BBOXY_LAND_COST_TREE:-}" != 1 ]; then
    export BBOXY_LAND_COST_TREE=1
    exec python3 -I "$(dirname "$0")/landing.py" cost "${BBOXY_CARGO_TARGET_DIR:-${TARGET_DIR:-target}}" total sh "$0" "$@"
fi
export GIT_TERMINAL_PROMPT=0
cd "$(git rev-parse --show-toplevel)"
BBOXY_CARGO_JOBS=${BBOXY_CARGO_JOBS:-2}
export BBOXY_CARGO_JOBS
# shellcheck source=scripts/cache-env.sh
. ./scripts/cache-env.sh
run() {
    echo "land: $*"
    python3 -I scripts/landing.py cost "${BBOXY_CARGO_TARGET_DIR:-${TARGET_DIR:-target}}" "$1" "$@"
}

test -z "$(git status --porcelain --untracked-files=no)" || { echo "land: commit or stash your changes first" >&2; exit 2; }
python3 -I scripts/landing.py disk-budget 10 land || exit 2
git fetch -q origin main
git rebase -q origin/main || { git rebase --abort; echo "land: rebase conflict; resolve it and run make land again" >&2; exit 78; }
test -n "$(git rev-list origin/main..HEAD)" || { echo "land: nothing to land"; exit 0; }
for revision in $(git rev-list origin/main..HEAD); do
    git verify-commit "$revision" 2>/dev/null || { echo "land: unsigned commit $revision" >&2; exit 2; }
done
python3 -I scripts/landing.py trace origin/main..HEAD || exit 2
run make init-submodules || { echo "land: pinned submodule initialization failed" >&2; exit 77; }

changed=$(git diff --name-only origin/main...HEAD)
crates=$(sh scripts/affected.sh origin/main..HEAD --crates)
packages=''
for crate in $crates; do packages="$packages -p $crate"; done
echo "land: affected: ${crates:-none}"
LAND_MODE=${LAND_MODE:-lean}
case "$LAND_MODE" in lean|wide) ;; *) echo "land: LAND_MODE must be lean or wide" >&2; exit 2 ;; esac

# `gate || ...` suspends `set -e` inside the function: every check returns explicitly.
lean_gate() {
    plan=$(python3 -I scripts/landing.py lean origin/main..HEAD "$@") || return 1
    echo "land: lean plan:"; printf '%s\n' "$plan" | sed 's/^/  /'
    touched=$(printf '%s\n' "$plan" | awk '($1=="test" || $1=="full") && !seen[$2]++ {printf " -p %s", $2}')
    if [ -n "$touched" ]; then
        # shellcheck disable=SC2086
        run cargo clippy --locked -q $touched --all-targets -- -D warnings || return 1
    fi
    printf '%s\n' "$plan" | while read -r kind name selection; do
        # shellcheck disable=SC2086
        case "$kind" in
            harness-check)
                # Library only, with the term consumers' feature union. The
                # harness Makefile owns its standalone integration fixtures.
                run python3 -I scripts/landing.py lean-check "$name" -- "$selection" || exit 1 ;;
            harness-test)
                run python3 -I scripts/landing.py lean-test "$name" -- "$selection" || exit 1 ;;
            full|test)
                # Real-process tests run the crate's executable; build it as wide runs do.
                case " $selection " in
                    *" --bins "*) run cargo build --locked -q -p "$name" --bins || exit 1 ;;
                esac
                # Decode the planner's quoted argv without shell evaluation.
                run python3 -I scripts/landing.py lean-test "$name" -- "$selection" || exit 1 ;;
            check) run cargo check --locked -q $(printf -- '-p %s ' $name $selection) || exit 1 ;;
        esac
    done || return 1
    if printf '%s\n' "$changed" | grep -Fxq 'crates/bboxy450-term/tests/swarm_workdir/rich_detach.rs'; then
        run make test-rich-app-input || return 1
    fi
}

gate() {
    bump=$(python3 -I scripts/landing.py harness-bump origin/main..HEAD) || return 1
    if [ "$LAND_MODE" = lean ]; then
        lean_gate || return 1
    elif [ "$bump" = yes ]; then
        # Wide still tests every affected term crate. A pointer update never
        # implicitly adopts the harness repository's fixture environment.
        lean_gate --wide || return 1
    elif [ -n "$packages" ]; then
        # shellcheck disable=SC2086
        run cargo clippy --locked -q $packages --all-targets -- -D warnings || return 1
        # nextest runs every affected test binary concurrently, then doctests.
        # shellcheck disable=SC2086
        run sh scripts/quarantine-test.sh --locked $packages || return 1
    fi
    if printf '%s\n' "$changed" | grep -q '^\.bboxy/'; then
        run cargo test --locked -q -p bboxy450-doc --test corpus || return 1
    fi
    if printf '%s\n' "$changed" | grep -qE '^(crates/bboxy450-cef/|crates/bboxy450-term/src/(app_browser|browser_host|browser_surface)\.rs|crates/bbt-proto/src/gui/browser\.rs|crates/bbt-mux/src/(logic|mcp)/browser([/.])|scripts/(bundle|test)-browser\.|packaging/macos/|Makefile$)'; then
        run make test-browser || return 1
    fi
    if printf '%s\n' "$changed" | grep -qE '(^|/)models(/|\.rs$)|^verification/'; then
        run make test-formal FORMAL_REUSE=1 || return 1
    fi
}
gate || { echo "land: gate failed; fix and run make land again" >&2; exit 77; }

for attempt in 1 2 3 4 5; do
    if git push -q origin HEAD:main; then
        echo "LANDED $(git rev-parse HEAD)"; exit 0
    fi
    echo "land: main moved (attempt $attempt); rebasing and rechecking the affected crates"
    git fetch -q origin main
    git rebase -q origin/main || { git rebase --abort; echo "land: rebase conflict after main moved" >&2; exit 78; }
    run make init-submodules || { echo "land: pinned submodule initialization failed" >&2; exit 77; }
    changed=$(git diff --name-only origin/main...HEAD)
    crates=$(sh scripts/affected.sh origin/main..HEAD --crates)
    packages=''
    for crate in $crates; do packages="$packages -p $crate"; done
    gate || { echo "land: main moved and the current-source gate failed" >&2; exit 77; }
done
echo "land: main kept moving; run make land again" >&2
exit 75
