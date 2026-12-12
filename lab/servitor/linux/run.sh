#!/bin/sh
# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
#
# Linux servitor witness: the stable pathway. Cross-build bboxy450-servitor as one static
# aarch64 musl binary (Cranelift inside), boot it as PID 1 of a stock Alpine kernel under
# headless QEMU. At boot it runs the lab's fixed host loop (lab/servitor/host.rs, the loop
# the UEFI bodies run) and its world digests must equal the native body's; it answers a
# fixed script of frames and its answer must equal home's byte for byte; then home's
# process-body test runs against it over TCP. QEMU is killed however this script ends. Usage: run.sh CART.wasm OUT_DIR. Needs qemu, clang, llvm-ar.
set -eu
D=$(cd "$(dirname "$0")" && pwd); ROOT=$(cd "$D/../../.." && pwd); CART=$1
mkdir -p "$2/dl" "$2/root/m"; O=$(cd "$2" && pwd)
command -v qemu-system-aarch64 >/dev/null || { echo "test-servitor: qemu-system-aarch64 missing (brew install qemu)"; exit 2; }
AR=$(ls /opt/homebrew/opt/llvm/bin/llvm-ar 2>/dev/null || command -v llvm-ar) || { echo "test-servitor: llvm-ar missing (brew install llvm)"; exit 2; }

# Pinned Alpine 3.21 packages: kernel and its virtio_net module, musl headers for wasmtime's
# one C helper, and a static busybox for PID 1's few commands.
A=https://dl-cdn.alpinelinux.org/alpine/v3.21/main/aarch64
while read -r sum f; do
  [ -f "$O/dl/$f" ] || curl -sfo "$O/dl/$f" "$A/$f"
  echo "$sum  $O/dl/$f" | shasum -a 256 -c -s || { echo "test-servitor: $f checksum differs"; exit 1; }
  mkdir -p "$O/dl/${f%.apk}"; tar -xzf "$O/dl/$f" -C "$O/dl/${f%.apk}" 2>/dev/null || true
done <<SUMS
6765e153d29e3e4a9083fada92b3b84eeaaa772dfa4d06fdbf022ad897e86b6c linux-virt-6.12.120-r0.apk
638945ad611696b7be27f46c4839a3f487ccd1479b648dfe5e2bc87c4710d587 musl-dev-1.2.5-r12.apk
47e3f057ab7742f95245a61d9bd0908f67bcb5660777b9dbab03de1c8eb51b76 busybox-static-1.37.0-r15.apk
SUMS
K=$O/dl/linux-virt-6.12.120-r0; S=$O/dl/musl-dev-1.2.5-r12
rustup target list --installed | grep -q aarch64-unknown-linux-musl || rustup target add aarch64-unknown-linux-musl
(cd "$ROOT" && AR_aarch64_unknown_linux_musl=$AR CC_aarch64_unknown_linux_musl=clang \
  CFLAGS_aarch64_unknown_linux_musl="--target=aarch64-linux-musl --sysroot=$S -isystem $S/usr/include" \
  CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld CARGO_TARGET_DIR=$O/target \
  nice cargo build -q --locked --release -j2 -p bboxy450-wasm --bin bboxy450-servitor --target aarch64-unknown-linux-musl)
BIN=$O/target/aarch64-unknown-linux-musl/release/bboxy450-servitor
(cd "$D/../precompile" && CARGO_TARGET_DIR=$O/target-host nice cargo build -q --release -j2)
(cd "$D/../precompile" && AR_aarch64_unknown_linux_musl=$AR CC_aarch64_unknown_linux_musl=clang \
  CFLAGS_aarch64_unknown_linux_musl="--target=aarch64-linux-musl --sysroot=$S -isystem $S/usr/include" \
  CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld CARGO_TARGET_DIR=$O/target-loop \
  nice cargo build -q --release -j2 --target aarch64-unknown-linux-musl)
LOOP=$O/target-loop/aarch64-unknown-linux-musl/release/servitor-precompile
echo "linux body: static binary $(wc -c < "$BIN" | tr -d ' ') bytes"

# The whole root file system: busybox, three modules, the servitor and its init.
R=$O/root; mkdir -p "$R/bin"
cp "$O/dl/busybox-static-1.37.0-r15/bin/busybox.static" "$R/bin/busybox"
for m in kernel/net/core/failover kernel/drivers/net/net_failover kernel/drivers/net/virtio_net; do
  gunzip -c "$K/lib/modules/"*"/$m.ko.gz" > "$R/m/$(basename $m).ko"; done
# A fixed script of requests (the cartridge, then 120 frames at a fixed clock) and home's
# answer to it. The Linux body answers the same script at boot.
HOME_BIN=${TARGET_DIR:-$ROOT/target}/debug/bboxy450-servitor
"$HOME_BIN" --stage-script "$CART" 120 > "$R/steps.bin"
WANT=$("$HOME_BIN" --stage < "$R/steps.bin" | shasum -a 256 | cut -d' ' -f1)
cp "$BIN" "$R/servitor"; cp "$LOOP" "$R/hostloop"; cp "$CART" "$R/cart.wasm"; cp "$D/init" "$R/init"
chmod 755 "$R/init" "$R/servitor" "$R/hostloop" "$R/bin/busybox"
"$O/target-host/release/servitor-precompile" jit "$CART" | grep -a digest | sed 's/.*frame/frame/' > "$O/home.digests"
(cd "$R" && find . | cpio -o -H newc 2>/dev/null | gzip -1) > "$O/initramfs.gz"

PORT=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
ACCEL=tcg; [ "$(uname -sm)" = "Darwin arm64" ] && ACCEL=hvf
CPU=max; [ $ACCEL = hvf ] && CPU=host
t0=$(date +%s)
qemu-system-aarch64 -M virt -accel $ACCEL -cpu $CPU -smp 2 -m 512 -nographic -no-reboot \
  -kernel "$K/boot/vmlinuz-virt" -initrd "$O/initramfs.gz" -append "console=ttyAMA0 rdinit=/init panic=-1 quiet" \
  -netdev user,id=n,hostfwd=tcp:127.0.0.1:$PORT-:7000 -device virtio-net-pci,netdev=n > "$O/boot.log" 2>&1 & pid=$!
trap 'kill $pid 2>/dev/null || true' EXIT INT TERM
i=0; until grep -aq 'bboxy450-servitor: listening' "$O/boot.log"; do
  sleep 1; i=$((i+1)); kill -0 $pid 2>/dev/null && [ $i -lt 120 ] || { tail -20 "$O/boot.log"; echo "test-servitor: FAIL, the Linux body did not come up"; kill $pid 2>/dev/null; exit 1; }
done
tr -d '\r' < "$O/boot.log" | grep -a 'servitor' || true
echo "linux body: booted and listening in $(( $(date +%s) - t0 )) s"
GOT=$(tr -d '\r' < "$O/boot.log" | sed -n 's/^servitor-linux: stage digest //p')
[ -n "$GOT" ] && [ "$GOT" = "$WANT" ] || { echo "test-servitor: FAIL, Linux frames and worlds differ from home's ($GOT, want $WANT)"; kill $pid 2>/dev/null; exit 1; }
echo "linux body: 120 frames and checkpoints equal home's, digest $GOT"
tr -d '\r' < "$O/boot.log" | grep -a '^servitor-linux: servitor: frame' | sed 's/.*frame/frame/' > "$O/linux.digests"
[ "$(wc -l < "$O/linux.digests")" -ge 5 ] && cmp "$O/linux.digests" "$O/home.digests" || { echo "test-servitor: FAIL, Linux world digests differ from the native body's on the fixed host loop"; exit 1; }
echo "linux body: world digests equal the native body's on $(wc -l < "$O/linux.digests" | tr -d ' ') checkpoints of the fixed host loop (the UEFI bodies' loop)"
set +e
(cd "$ROOT" && . scripts/cache-env.sh && SERVITOR_CART=$CART SERVITOR_REMOTE=127.0.0.1:$PORT NEXTEST_SUCCESS_OUTPUT=immediate \
  sh scripts/quarantine-test.sh --locked -p bboxy450-wasm --target-dir "${TARGET_DIR:-$ROOT/target}" \
  -E 'test(the_process_body_serves_a_servitor_over_stdio)') > "$O/test.log" 2>&1
rc=$?; set -e
grep -a 'servitor:\|PASS\|FAIL' "$O/test.log" | tail -5
# Stop ends PID 1; the kernel panics on purpose and QEMU exits (-no-reboot, panic=-1).
i=0; while kill -0 $pid 2>/dev/null && [ $i -lt 20 ]; do sleep 1; i=$((i+1)); done; kill $pid 2>/dev/null || true
[ $rc = 0 ] || { tail -30 "$O/test.log"; echo "test-servitor: FAIL, Linux body world differs or the link failed"; exit 1; }
echo "test-servitor: PASS, Linux Cranelift body == home on a fixed script, and == home replica over TCP"
