# bboxy450-singularity https://github.com/bboxy450/bboxy450-singularity
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Keep credit attached https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
set -eu
test -f /live.ready
test "$(id -u)" = 0
test -d /live/usr/lib/x86_64-linux-gnu
install -m755 /home/build/singularity /live/usr/local/bin/bboxy450-singularity
chroot /live /lib64/ld-linux-x86-64.so.2 --list /usr/local/bin/bboxy450-singularity
install -d /live/etc/network /live/usr/share/doc/bboxy450-singularity
cp /home/build/LICENSE /home/build/ATTRIBUTION.md /live/usr/share/doc/bboxy450-singularity/
cat >/live/etc/systemd/system/singularity.service <<'UNIT'
[Unit]
Description=Singularity Wayland session
After=systemd-user-sessions.service systemd-logind.service dbus.service
Wants=systemd-logind.service
Conflicts=getty@tty1.service
StartLimitBurst=3
StartLimitIntervalSec=60

[Service]
User=eden
PAMName=login
WorkingDirectory=/home/eden
TTYPath=/dev/tty1
StandardInput=tty
StandardOutput=journal+console
StandardError=journal+console
TTYReset=yes
TTYVHangup=yes
TTYVTDisallocate=yes
UtmpIdentifier=tty1
Environment=XDG_SESSION_TYPE=wayland
Environment=WINIT_UNIX_BACKEND=wayland
Environment=WLR_RENDERER_ALLOW_SOFTWARE=1
Environment=WLR_NO_HARDWARE_CURSORS=1
Environment=LIBSEAT_BACKEND=logind
Environment=SHELL=/bin/bash
Environment=BBOXY_LIVE_SESSION=1
ExecStart=/usr/bin/dbus-run-session -- /usr/bin/cage -- /usr/local/bin/bboxy450-singularity
Restart=always
RestartSec=3
UNIT
cd /live/etc/systemd/system
mkdir -p multi-user.target.wants
ln -sfn ../singularity.service multi-user.target.wants/singularity.service
ln -sfn /dev/null getty@tty1.service
ln -sfn /dev/null serial-getty@ttyS0.service
ln -sfn /dev/null getty@.service
cd /
mkdir -p /iso/boot/grub /iso/live
cp /live/boot/vmlinuz-*amd64 /iso/live/vmlinuz
cp /live/boot/initrd.img-*amd64 /iso/live/initrd.img
cat >/iso/boot/grub/grub.cfg <<'GRUB'
set default=0
set timeout=1
menuentry 'Singularity Live' {
    linux /live/vmlinuz boot=live components console=tty0 console=ttyS0,115200n8 systemd.show_status=1
    initrd /live/initrd.img
}
GRUB
mksquashfs /live /iso/live/filesystem.squashfs -noappend -no-progress -comp zstd -Xcompression-level 4 -wildcards -e 'boot/*' 'dev/*' 'proc/*' 'sys/*' 'run/*' 'tmp/*' 'var/cache/apt/*' 'var/lib/apt/lists/*' 'var/log/*'
grub-mkrescue -o /home/build/Singularity.iso /iso -- -volid SINGULARITY
xorriso -indev /home/build/Singularity.iso -report_el_torito plain -report_system_area plain
sha256sum /home/build/Singularity.iso
