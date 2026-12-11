#!/bin/sh
# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
#
# Bootable servitor spike. Precompile a cartridge to Pulley bytecode, build a UEFI image
# that holds it, boot that image headless in QEMU, and check the world it computes equals
# the native Pulley body and the Cranelift body (the home pane's engine), digest for digest.
# Usage: run.sh CART.wasm OUT_DIR. Needs qemu (brew install qemu) and the aarch64-unknown-uefi target.
set -eu
D=$(cd "$(dirname "$0")" && pwd); CART=$1
mkdir -p "$2/esp/EFI/BOOT"; O=$(cd "$2" && pwd)
command -v qemu-system-aarch64 >/dev/null || { echo "test-servitor: qemu-system-aarch64 missing (brew install qemu)"; exit 2; }
FW=$(dirname "$(command -v qemu-system-aarch64)")/../share/qemu/edk2-aarch64-code.fd
rustup target list --installed | grep -q aarch64-unknown-uefi || rustup target add aarch64-unknown-uefi
(cd "$D/precompile" && CARGO_TARGET_DIR=$O/target-host nice cargo build -q --release -j2)
P=$O/target-host/release/servitor-precompile
"$P" compile "$CART" "$O/cart.cwasm"
(cd "$D/uefi" && SERVITOR_CWASM=$O/cart.cwasm CARGO_TARGET_DIR=$O/target-uefi nice cargo build -q --release -j2 --target aarch64-unknown-uefi)
EFI=$O/target-uefi/aarch64-unknown-uefi/release/servitor-uefi.efi
echo "image bytes $(wc -c < "$EFI" | tr -d ' ')"
cp "$EFI" "$O/esp/EFI/BOOT/BOOTAA64.EFI"
cp "$FW" "$O/fw.fd"; truncate -s 64m "$O/fw.fd"; rm -f "$O/vars.fd"; truncate -s 64m "$O/vars.fd"
ACCEL=tcg; [ "$(uname -sm)" = "Darwin arm64" ] && ACCEL=hvf
CPU=max; [ $ACCEL = hvf ] && CPU=host
qemu-system-aarch64 -M virt -accel $ACCEL -cpu $CPU -m 512 -nographic -no-reboot -net none \
  -drive if=pflash,format=raw,readonly=on,file="$O/fw.fd" -drive if=pflash,format=raw,file="$O/vars.fd" \
  -drive format=raw,file=fat:rw:"$O/esp" > "$O/boot.log" 2>&1 & pid=$!
i=0; while [ $i -lt 300 ]; do sleep 1; i=$((i+1)); kill -0 $pid 2>/dev/null || break; grep -aq 'servitor: done\|PANIC' "$O/boot.log" && { sleep 1; break; }; done
kill $pid 2>/dev/null || true
tr -d '\r' < "$O/boot.log" | grep -a -E 'servitor|PANIC|panicked' > "$O/uefi.log" || true
echo "boot seconds $i"; cat "$O/uefi.log"
"$P" run "$O/cart.cwasm" > "$O/native.log"
"$P" jit "$CART" > "$O/jit.log"
for b in uefi native jit; do grep -a digest "$O/$b.log" | sed 's/.*frame/frame/' > "$O/$b.digests"; echo "$b: $(grep -a 'frames in' "$O/$b.log" | sed 's/servitor: //')"; done
[ "$(wc -l < "$O/uefi.digests")" -ge 5 ] || { echo "test-servitor: FAIL, the UEFI body did not finish"; exit 1; }
cmp "$O/uefi.digests" "$O/native.digests" && cmp "$O/uefi.digests" "$O/jit.digests" || { echo "test-servitor: FAIL, worlds differ"; exit 1; }
echo "test-servitor: PASS, uefi == native pulley == cranelift on $(wc -l < "$O/uefi.digests" | tr -d ' ') checkpoints"
