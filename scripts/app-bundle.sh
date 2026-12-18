#!/bin/sh
# Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# Copyright 2026 Boxy (bboxy450) and contributors
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
# Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
set -eu

case "$1" in
    installed)
        bundle="$2/Singularity.app"
        previous="$2/bboxy450-singularity.app"
        if [ ! -d "$previous/Contents" ]; then previous="$2/bboxy450-term.app"; fi
        # An upgrade keeps the outer bundle inode used by Dock and Finder.
        if [ ! -e "$bundle" ] && [ -d "$previous/Contents" ]; then
            bundle="$previous"
        fi
        printf '%s\n' "$bundle"
        ;;
    executable)
        name=$(plutil -extract CFBundleExecutable raw -o - "$2/Contents/Info.plist")
        case "$name" in
            bboxy450-singularity|bboxy450-term) printf '%s/Contents/MacOS/%s\n' "$2" "$name" ;;
            *) printf 'Unexpected application executable: %s\n' "$name" >&2; exit 2 ;;
        esac
        ;;
    *) exit 2 ;;
esac
