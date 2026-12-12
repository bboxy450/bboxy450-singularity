#!/bin/sh
# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
#
# macOS helper witness. The signed app runs under the hardened runtime, which refuses
# executable memory, so its own cartridges are interpreted. A helper process signed with
# packaging/macos/servitor.entitlements may run Cranelift code. This signs a copy of
# bboxy450-servitor that way (ad hoc, no Keychain) and runs the process-body test on it.
# Usage: macos-helper.sh CART.wasm SERVITOR_BINARY OUT_DIR TARGET_DIR.
set -eu
[ "$(uname -s)" = Darwin ] || { echo "test-servitor: macOS helper skipped, not macOS"; exit 0; }
D=$(cd "$(dirname "$0")" && pwd); ROOT=$(cd "$D/../.." && pwd)
mkdir -p "$3"; O=$(cd "$3" && pwd)
cp "$2" "$O/bboxy450-servitor"
codesign --force --sign - --options runtime --timestamp=none \
  --entitlements "$ROOT/packaging/macos/servitor.entitlements" "$O/bboxy450-servitor" 2>/dev/null
codesign -d -v "$O/bboxy450-servitor" 2>&1 | grep -q 'flags=.*runtime' || { echo "test-servitor: FAIL, helper is not under the hardened runtime"; exit 1; }
# The control: the same binary under the hardened runtime with no entitlement may not run
# machine code. It must never say hello, and a stage given it must play in-process.
cp "$2" "$O/forbidden"; codesign --force --sign - --options runtime --timestamp=none "$O/forbidden" 2>/dev/null
(cd "$ROOT" && . scripts/cache-env.sh && SERVITOR_CART=$1 SERVITOR_BIN=$O/bboxy450-servitor SERVITOR_FORBIDDEN_BIN=$O/forbidden \
  sh scripts/quarantine-test.sh --locked -p bboxy450-wasm --target-dir "$4" \
  -E 'test(the_process_body_serves_a_servitor_over_stdio) | test(stage)') > "$O/test.log" 2>&1 \
  || { tail -30 "$O/test.log"; echo "test-servitor: FAIL, the hardened-runtime helper did not run the cartridge"; exit 1; }
echo "test-servitor: PASS, macOS hardened-runtime helper runs Cranelift code; without its entitlement it is refused and the pane plays in-process"
