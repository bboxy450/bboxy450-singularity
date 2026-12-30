# bboxy450-singularity https://github.com/bboxy450/bboxy450-singularity
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Keep credit attached https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
set -eu
tools=$PWD/target/live
if ! test -x "$tools/venv/bin/cargo-zigbuild"; then
    uv venv "$tools/venv"
    uv pip install --python "$tools/venv/bin/python" ziglang==0.14.1 pycdlib==1.23.0 cargo-zigbuild==0.25.1
fi
if ! test -e .bboxy; then
    ln -s crates/bboxy450-term/release-inputs/.bboxy .bboxy
    trap 'unlink .bboxy' EXIT
fi
export PATH="$tools/venv/bin:$PATH"
unset RUSTC_WRAPPER
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=false CARGO_PROFILE_DEV_OVERFLOW_CHECKS=false
cargo zigbuild --target x86_64-unknown-linux-gnu.2.36 --locked -j 5 -p bboxy450-term --bin bboxy450-singularity
file target/x86_64-unknown-linux-gnu/debug/bboxy450-singularity
file target/x86_64-unknown-linux-gnu/debug/bboxy450-singularity | grep 'ELF 64-bit.*x86-64'
cargo tree --locked --target x86_64-unknown-linux-gnu -p bboxy450-term >"$tools/tree"
grep -q 'wayland-client v' "$tools/tree"
