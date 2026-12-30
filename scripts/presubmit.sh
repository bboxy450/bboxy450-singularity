#!/bin/sh
# BUILD is capped at 30 minutes; test/invariant RUN time is bounded at 15 minutes.
set -eu
dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
if [ "${1:-}" = --worker ]; then
    shift
    if [ -f "$dir/cache-env.sh" ]; then
        # shellcheck source=scripts/cache-env.sh
        . "$dir/cache-env.sh"
    else
        export RUSTC_WRAPPER='' RUSTC_WORKSPACE_WRAPPER=''
    fi
    # Match Make's unattended fixture concurrency even when land invokes us directly.
    export RUST_TEST_THREADS=${RUST_TEST_THREADS:-2}
    exec python3 -I "$dir/landing.py" presubmit-worker "$@"
fi
exec python3 -I "$dir/landing.py" presubmit "$@"
