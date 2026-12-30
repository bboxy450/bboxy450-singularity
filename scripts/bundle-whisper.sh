#!/bin/sh
# bboxy450-term — https://github.com/bboxy450/bboxy450-term
# LicenseRef-bboxy450-Software-License-1.0-Draft; retain accurate source credit on reuse.
# Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
#
# Put a self-contained whisper-cli into an app bundle as Contents/MacOS/whisper-cli,
# so dictation needs no Homebrew. Built from whisper.cpp (MIT,
# https://github.com/ggml-org/whisper.cpp) at the pinned commit with static ggml
# and the Metal library embedded; it links only system frameworks. Its license
# ships as Contents/Resources/whisper.cpp-LICENSE. The build is cached per commit.
# The speech model is not bundled: the app fetches it on first run
# (crates/bbt-mux/src/phone_door.rs, prepare_speech).
#
#   sh scripts/bundle-whisper.sh copy BUNDLE.app
set -eu
tag=v1.9.6
commit=96ec4d9823e9d0211944172da35f9f29134af990

action=$1
contents=$2/Contents
cache=${BBOXY_WHISPER_CACHE:-$HOME/Library/Caches/bboxy450-term/whisper}/$commit

case "$action" in
    copy)
        if [ ! -x "$cache/whisper-cli" ]; then
            work=$(mktemp -d "${TMPDIR:-/tmp}/bboxy-whisper.XXXXXX")
            trap 'rm -rf "$work"' EXIT
            git -c advice.detachedHead=false clone -q --depth 1 --branch "$tag" \
                https://github.com/ggml-org/whisper.cpp "$work/src" 2>/dev/null
            got=$(git -C "$work/src" rev-parse HEAD)
            [ "$got" = "$commit" ] || { echo "bundle-whisper: $tag is $got, pinned $commit" >&2; exit 1; }
            cmake -S "$work/src" -B "$work/build" -G Ninja -DCMAKE_BUILD_TYPE=Release \
                -DBUILD_SHARED_LIBS=OFF -DGGML_METAL=ON -DGGML_METAL_EMBED_LIBRARY=ON \
                -DGGML_NATIVE=OFF -DWHISPER_BUILD_TESTS=OFF -DWHISPER_BUILD_SERVER=OFF \
                -DWHISPER_SDL2=OFF -DCMAKE_OSX_DEPLOYMENT_TARGET=13.0 >"$work/configure.log" 2>&1 \
                || { tail -20 "$work/configure.log" >&2; exit 1; }
            cmake --build "$work/build" --parallel "${BBOXY_CARGO_JOBS:-${CARGO_BUILD_JOBS:-$(getconf _NPROCESSORS_ONLN)}}" --target whisper-cli >"$work/build.log" \
                || { tail -20 "$work/build.log" >&2; exit 1; }
            if otool -L "$work/build/bin/whisper-cli" | tail -n +2 | grep -v -e '^[[:space:]]*/System/' -e '^[[:space:]]*/usr/lib/' >&2; then
                echo 'bundle-whisper: whisper-cli links a library outside the system' >&2; exit 1
            fi
            mkdir -p "$cache"
            cp "$work/src/LICENSE" "$cache/LICENSE"
            cp "$work/build/bin/whisper-cli" "$cache/whisper-cli.tmp"
            mv "$cache/whisper-cli.tmp" "$cache/whisper-cli"
        fi
        cp "$cache/whisper-cli" "$contents/MacOS/whisper-cli"
        cp "$cache/LICENSE" "$contents/Resources/whisper.cpp-LICENSE"
        "$contents/MacOS/whisper-cli" --help >/dev/null 2>&1 \
            || { echo 'bundle-whisper: the bundled whisper-cli does not run' >&2; exit 1; }
        ;;
    *)
        echo "usage: $0 copy BUNDLE.app" >&2
        exit 2
        ;;
esac
