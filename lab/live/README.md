# Singularity Live

[Singularity.den](Singularity.den) is the execution graph. The three profiles call fixed Make targets. No prompt text becomes a shell command and no model account is needed. The host wrapper supplies these ACP profiles to the released e-den in a private temporary home, leaving installed profiles alone.

## Build

Use a dedicated checkout with submodules initialized on Apple silicon. Install stable Rust with the x86_64-unknown-linux-gnu target, Homebrew QEMU, Python 3.11+, uv, Git, Make and OpenSSH. Allow disk space for the Rust build, the Debian guest and the ISO. With Electric Den 0.4.0 on PATH, run this from the checkout.

```sh
make live-iso
```

To use a specific binary, set EDEN to its absolute path. The wrapper runs e-den on the grimoire. Direct execution of the file in another environment needs the three local profiles. See runner.py for their command bindings.

* Desktop cross-compiles the full windowed application with Cargo Zigbuild. On a clean checkout it temporarily links the packaged acceptance input. Linux uses wgpu FIFO presentation. Metal remains on macOS.
* Image uses an isolated arm64 Debian 13 QEMU builder, a loopback SSH port (28491), Debian amd64 packages and user-mode emulation. The disk image and temporary SSH key stay under target/live. Only this disposable VM runs the root provisioning scripts. Never run rootfs.sh or image.sh on the host. The Debian base image is pinned. Debian package updates and timestamps can change the final checksum.
* Boot attaches the ISO as read-only virtual USB with no network. The BIOS and UEFI tests require a Wayland presentation marker from the application and a nonblank framebuffer. Inspect bios.ppm and uefi.ppm. A verified boot does not establish physical GPU, keyboard, Wi-Fi or audio compatibility.

The output is target/live/Singularity.iso with Singularity.iso.sha256, events.jsonl and logs in the same directory. To stop the cached builder after a run, from target/live use the following command for this checkout's guest.

```sh
ssh -o IdentitiesOnly=yes -o UserKnownHostsFile=./known -o StrictHostKeyChecking=yes -i id -p 28491 build@127.0.0.1 sudo -n poweroff
```

## Use

Verify the checksum with `shasum -a 256 -c Singularity.iso.sha256`. Write the ISO as a disk image to an expendable USB stick. Writing replaces the stick's contents. Select it from the boot menu of an x86-64 PC with Secure Boot disabled. This is a development image with unsigned boot components. It cannot boot Apple silicon.

Debian live-boot uses a temporary writable overlay. systemd starts a local unprivileged eden session under Cage with Singularity as its only top-level application. Exiting the app restarts the session. There is no installer or persistence. No developer account, project transcript, provider credential or builder SSH key belongs in the live filesystem. Treat this as a development console, not a locked kiosk. Agents need separate provider setup. Desktop menu integration and notifications are unavailable on Linux.
