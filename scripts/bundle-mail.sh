#!/bin/sh
# bboxy450-term — https://github.com/bboxy450/bboxy450-term
# LicenseRef-bboxy450-Software-License-1.0-Draft; retain accurate source credit on reuse.
# Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
#
# Put the pinned bboxy-mail client (https://github.com/bboxy450/bboxy450-mail-worker)
# into an app bundle as Contents/MacOS/bboxy-mail. The SHA-256 below is the
# pin: it was taken from the release asset after its detached .asc verified
# against publisher key 9B07E849480C68328CA20684844ECC0587DE7AB0. To move the
# pin, verify the new asset's .asc the same way and replace both lines.
#
#   sh scripts/bundle-mail.sh copy BUNDLE.app   fetch once (cached), check, copy
#   sh scripts/bundle-mail.sh check BUNDLE.app  fail unless the bundled file matches the pin
set -eu
version=v0.2.1
sha256=ed0ca25d23d9c2adaf84a2c442c422a23854e6e424c8495891106002bf8502b2
asset=bboxy-mail-darwin-arm64
url=https://github.com/bboxy450/bboxy450-mail-worker/releases/download/$version/$asset

action=$1
target=$2/Contents/MacOS/bboxy-mail
digest() { shasum -a 256 "$1" | cut -d' ' -f1; }

case "$action" in
    copy)
        test "$(uname -m)" = arm64 || { echo "bundle-mail: only $asset is published" >&2; exit 2; }
        cache=${BBOXY_MAIL_CACHE:-$HOME/Library/Caches/bboxy450-term/mail}/$version
        mkdir -p "$cache"
        if [ ! -f "$cache/$asset" ] || [ "$(digest "$cache/$asset")" != "$sha256" ]; then
            partial=$(mktemp "$cache/.$asset.XXXXXX")
            trap 'rm -f "$partial"' EXIT
            curl -fsSL --retry 2 -o "$partial" "$url"
            got=$(digest "$partial")
            [ "$got" = "$sha256" ] || { echo "bundle-mail: $url has sha256 $got, pinned $sha256" >&2; exit 1; }
            mv "$partial" "$cache/$asset"
            trap - EXIT
        fi
        cp "$cache/$asset" "$target"
        chmod 755 "$target"
        ;;
    check)
        # A signed bundle re-signs the binary, which changes its bytes; compare
        # the version it reports instead of the digest there.
        test -x "$target" || { echo "bundle-mail: $target is missing" >&2; exit 1; }
        reported=$("$target" --version)
        [ "$reported" = "bboxy450-mail-worker ${version#v}" ] || { echo "bundle-mail: $target reports '$reported', pinned $version" >&2; exit 1; }
        # The mail tools pass --mailbox to each of these (crates/bbt-mux/src/mcp/mail.rs).
        # 0.3.0 shipped a client without it and every mail tool failed.
        for command in attachment changes draft grant inbox info install-swarm pane pause read receipt resume revoke send setup show-draft thread triage wait; do
            "$target" "$command" --help 2>&1 | grep -q -- --mailbox || { echo "bundle-mail: $target $command has no --mailbox" >&2; exit 1; }
        done
        ;;
    *)
        echo "usage: $0 copy|check BUNDLE.app" >&2
        exit 2
        ;;
esac
