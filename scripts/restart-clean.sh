#!/bin/sh
# bboxy450-term — https://github.com/bboxy450/bboxy450-term
# LicenseRef-bboxy450-Software-License-1.0-Draft; retain accurate source credit on reuse.
# Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
# Hard clean restart: stop the window, logic and supervisor, then open the
# installed app with nothing resumed. Every running seat ends; none is
# relaunched (scripts/restart-recover.sh is the one that keeps them). Only the
# exact owner PIDs of this run directory are signalled.
#
# From a seat, run it through launchd so the restart cannot kill its launcher:
#   launchctl submit -l lol.bboxy450.restart -- /bin/sh -c \
#     'cd <checkout> && make restart > /tmp/restart.log 2>&1; launchctl remove lol.bboxy450.restart'
set -eu
bundle_tools="$(dirname "$0")/app-bundle.sh"
APP=$(sh "$bundle_tools" installed "${INSTALL_DIR:-$HOME/Applications}")
BB=$(sh "$bundle_tools" executable "$APP")
RUN="${BBOXY_RUN_DIR:-$HOME/Library/Application Support/bboxy450-term/run}"
owner() { python3 -c 'import json,sys;print(json.load(open(sys.argv[1]))["process"]["pid"])' "$RUN/$1.owner.json" 2>/dev/null || true; }
ours() { ps -o command= -p "$1" 2>/dev/null | grep -qF "$BB"; }
gone() { i=0; while kill -0 "$1" 2>/dev/null; do i=$((i + 1)); [ $i -gt 300 ] && return 1; sleep 0.1; done; }
pids=""
for name in gui logic supervisor; do
    p=$(owner "$name")
    [ -n "$p" ] && ours "$p" && pids="$pids $p"
done
echo "restart: stopping$pids"
# The app's own stop first; a part that is still there after 30 s is killed.
"$BB" ctl app stop >/dev/null 2>&1 || true
for p in $pids; do
    if ! gone "$p"; then
        echo "restart: pid $p did not stop; killing it" >&2
        kill -KILL "$p" 2>/dev/null || true
        gone "$p"
    fi
done
open "$APP"
i=0
until "$BB" ctl app status >/dev/null 2>&1; do
    i=$((i + 1))
    [ $i -gt 180 ] && { echo "restart: app did not come back" >&2; exit 1; }
    sleep 1
done
echo "restart: app is up ($("$BB" --version 2>/dev/null | head -1))"
