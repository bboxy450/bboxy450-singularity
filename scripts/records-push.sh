#!/bin/sh
# Fail-closed push of .bboxy records (Architect, Creativity): record checks in a
# private target, every fast record-reading invariant, commit the named paths, push, then report the hash
# that is actually on origin/main. Any non-zero step stops everything after it.
# Usage: sh scripts/records-push.sh "<commit message>" <path>...
set -eu
export RUSTC_WRAPPER= RUSTC_WORKSPACE_WRAPPER=  # no compiler cache wrapper, #287 sixth instance (a29f839d)
cd "$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
message=$1; shift
[ "$#" -gt 0 ] || { echo "records-push: no paths" >&2; exit 2; }
target=$(mktemp -d "${TMPDIR:-/tmp}/records-push.XXXXXX")
trap 'rm -rf "$target"' EXIT
CARGO_TARGET_DIR="$target" CARGO_INCREMENTAL=0 cargo test -p bboxy450-doc --locked --test corpus -q
CARGO_TARGET_DIR="$target" CARGO_INCREMENTAL=0 cargo test -p bboxy450-mermaid --locked -q
sh scripts/layering.sh
sh scripts/pending-flags.sh
sh scripts/kill-own-pids.sh
sh scripts/generated-sources.sh
# The e2e checklist page is generated from e2e-acceptance.md section 1 and a bbt-ui test asserts equality;
# run it whenever either side is in the push (Oracle, 2026-10-24: a records-only edit broke main once).
for p in "$@"; do
    case "$p" in
        .bboxy/specs/e2e-acceptance.md|lab/web/e2e.js)
            CARGO_TARGET_DIR="$target" CARGO_INCREMENTAL=0 cargo test -p bboxy450-ui --locked --test e2e_checklist -q
            break ;;
    esac
done
# Every fast invariant that reads records runs here too (Oracle, 2026-10-24: a
# records-only push once broke licenses.sh, which reads licensing.md).
sh scripts/licenses.sh
sh scripts/brand.sh
sh scripts/images.sh
sh scripts/cross-os.sh
sh scripts/never-block.sh
# Commit exact Den paths only. Never fall through to the enclosing code index.
[ -e .bboxy/.git ] || { echo "records-push: initialize .bboxy first" >&2; exit 2; }
for path in "$@"; do
    shift
    case "$path" in
        *'/../'*|.bboxy/reports/*|.bboxy/runs/*|.bboxy/log/*|.bboxy/artifacts/*|.bboxy/plugins/*|.bboxy/plugin-notices/*)
            echo "records-push: local or invalid path" >&2; exit 2 ;;
        .bboxy/*.den|.bboxy/*.md) set -- "$@" "${path#.bboxy/}" ;;
        *) echo "records-push: expected a shareable .bboxy record" >&2; exit 2 ;;
    esac
done
cd .bboxy
[ "$(git rev-parse --show-toplevel)" = "$(pwd -P)" ] || exit 2
git --literal-pathspecs add -- "$@"
git --literal-pathspecs commit -S --only -m "$message" -- "$@"
git push origin HEAD:main
git ls-remote --exit-code origin refs/heads/main
