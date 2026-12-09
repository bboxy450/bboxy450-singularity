#!/bin/sh
# bboxy450-term — https://github.com/bboxy450/bboxy450-term
# LicenseRef-bboxy450-Software-License-1.0-Draft; retain accurate source credit on reuse.
# Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
# Restart the installed app and resume every running seat. The app does it itself
# (`ctl app restart`, or "Restart, keep seats" in the palette); this runs the same
# worker in the foreground so a Make run sees its result.
set -eu
bundle_tools="$(dirname "$0")/app-bundle.sh"
APP=$(sh "$bundle_tools" installed "${INSTALL_DIR:-$HOME/Applications}")
BB=$(sh "$bundle_tools" executable "$APP")
RUN="${BBOXY_RUN_DIR:-$HOME/Library/Application Support/bboxy450-term/run}"
exec "$BB" --restart-recover "$RUN"
