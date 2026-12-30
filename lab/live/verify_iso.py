# bboxy450-singularity https://github.com/bboxy450/bboxy450-singularity
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Keep credit attached https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Boot only the generated ISO on a virtual USB bus. No host disks or network."""
from pathlib import Path
import hashlib
import subprocess
import time
import sys
import shutil

out = Path(__file__).resolve().parents[2] / "target/live"
image = out / "Singularity.iso"
with image.open("rb") as stream:
    digest = hashlib.file_digest(stream, "sha256").hexdigest()
assert digest == (out / "Singularity.iso.sha256").read_text().split()[0]
firmware = "uefi" if "--uefi" in sys.argv else "bios"
serial = out / (firmware + ".log")
shot = out / (firmware + ".ppm")
shot.unlink(missing_ok=True)
serial.write_text("")
cmd = [
    "qemu-system-x86_64", "-machine", "q35,accel=tcg", "-cpu", "max",
    "-smp", "4", "-m", "3072", "-nic", "none", "-display", "none",
    "-vga", "none", "-device", "virtio-vga,xres=1024,yres=768",
    "-device", "qemu-xhci,id=usb", "-drive",
    "if=none,id=stick,format=raw,readonly=on,file=Singularity.iso",
    "-device", "usb-storage,bus=usb.0,drive=stick,bootindex=1",
    "-no-reboot", "-serial", "file:" + serial.name, "-monitor", "stdio",
]
if firmware == "uefi":
    rom = Path(shutil.which("qemu-system-x86_64")).resolve().parents[1] / "share/qemu"
    shutil.copyfile(rom / "edk2-i386-vars.fd", out / "test-vars.fd")
    cmd += ["-drive", f"if=pflash,format=raw,unit=0,readonly=on,file={rom}/edk2-x86_64-code.fd",
            "-drive", "if=pflash,format=raw,unit=1,file=test-vars.fd"]
with subprocess.Popen(cmd, cwd=out, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL) as vm:
    def monitor(command):
        vm.stdin.write((command + "\n").encode())
        vm.stdin.flush()

    try:
        limit = time.monotonic() + 600
        while time.monotonic() < limit:
            assert vm.poll() is None, "QEMU exited early"
            text = serial.read_text(errors="replace")
            if "Singularity Wayland frame presented:" in text:
                print(next(line for line in text.splitlines() if "Singularity Wayland frame presented:" in line))
                time.sleep(6)
                break
            if any(msg in text for msg in ["Kernel panic", "Start request repeated too quickly", "Unable to find a medium", "Failed to start singularity.service"]):
                raise RuntimeError(text[-1200:])
            time.sleep(2)
        else:
            raise RuntimeError("no Wayland frame in 600 seconds")
        monitor("screendump " + shot.name)
        time.sleep(2)
        pixels = shot.read_bytes().split(b"\n", 3)[-1]
        assert len(pixels) >= 640 * 480 * 3
        assert len(set(pixels)) > 32, "blank display"
        print(firmware, digest, image.name, "virtual USB first frame verified")
    finally:
        if vm.poll() is None:
            monitor("screendump last.ppm")
            monitor("quit")
            try:
                vm.wait(timeout=8)
            except subprocess.TimeoutExpired:
                vm.kill()
                vm.wait()
