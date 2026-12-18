#!/bin/sh
# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
# License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
# Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
#
# Build what a Linux machine needs to host seats: bboxy450-term-remote and the
# headless bboxy450-harness (ACP only, no window), for x86_64 and aarch64, into
# OUT/Linux-<cpu>/ where `bboxy450-term-remote install` and attach look
# (crates/bboxy450-term-remote/src/install.rs). One container, cargo-zigbuild,
# glibc 2.28 or newer on the machine; nothing is installed on this host. The
# worktree is mounted read-only and the build lives in a named volume.
set -eu
out=${1:?usage: build-remote-linux.sh OUT_DIR [CPU...]}
shift
[ $# -gt 0 ] || set -- x86_64 aarch64
engine=${BBOXY_CONTAINER:-docker}
image=${BBOXY_ZIGBUILD_IMAGE:-ghcr.io/rust-cross/cargo-zigbuild:latest}
root=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$out"
out=$(cd "$out" && pwd)
for cpu in "$@"; do
  triple=$cpu-unknown-linux-gnu
  mkdir -p "$out/Linux-$cpu"
  "$engine" run --rm --cpus "${BBOXY_REMOTE_BUILD_CPUS:-4}" \
    -v "$root":/src:ro -v "$out/Linux-$cpu":/out \
    -v bboxy450-remote-cargo:/usr/local/cargo/registry -v bboxy450-remote-target:/target \
    -e CARGO_TARGET_DIR=/target -e CARGO_BUILD_BUILD_DIR=/target/build -w /src "$image" sh -ec "
      rustup target add $triple >/dev/null 2>&1
      cargo zigbuild --locked --release --target $triple.2.28 \
        -p bboxy450-term-remote -p bboxy450-harness --no-default-features \
        --features bboxy450-harness/acp,bboxy450-harness/acp-agent 2>&1 | grep -E '^(error|warning: unused|\s+Finished)' | cut -c1-400 || true
      cp /target/$triple/release/bboxy450-term-remote /target/$triple/release/bboxy450-harness /out/"
  for name in bboxy450-term-remote bboxy450-harness; do
    test -s "$out/Linux-$cpu/$name" || { echo "build-remote-linux: $name for $cpu was not built" >&2; exit 1; }
  done
  echo "built $out/Linux-$cpu"
done
