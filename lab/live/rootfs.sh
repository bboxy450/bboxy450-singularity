# bboxy450-singularity https://github.com/bboxy450/bboxy450-singularity
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Keep credit attached https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
# Run only inside a disposable Debian 13 builder, never on the host OS.
set -eu
test "$(id -u)" = 0
test "$(cat /live/etc/debian_version | cut -d. -f1)" = 13
test "$(chroot /live dpkg --print-architecture)" = amd64
for path in dev proc sys; do
  mountpoint -q /live/$path || mount --bind /$path /live/$path
done
trap 'for path in sys proc dev; do umount /live/$path; done' EXIT
cp -L /etc/resolv.conf /live/etc/resolv.conf
mkdir -p /live/etc/ssl/certs
cp /etc/ssl/certs/ca-certificates.crt /live/etc/ssl/certs/ca-certificates.crt
echo 'deb https://deb.debian.org/debian trixie main' >/live/etc/apt/sources.list
printf '#!/bin/sh\nexit 101\n' >/live/usr/sbin/policy-rc.d
chmod 755 /live/usr/sbin/policy-rc.d
mkdir -p /live/etc/initramfs-tools/conf.d
echo 'COMPRESS=zstd' >/live/etc/initramfs-tools/conf.d/compress
chroot /live /bin/sh -ec '
export DEBIAN_FRONTEND=noninteractive
apt-get -o Acquire::Retries=3 update
apt-get -y --no-install-recommends -o Dpkg::Options::=--force-unsafe-io install \
  systemd-sysv systemd-timesyncd dbus-user-session libpam-systemd udev kmod \
  live-boot initramfs-tools busybox zstd linux-image-amd64 \
  cage libgl1-mesa-dri libegl1 libgl1 libgles2 mesa-vulkan-drivers libvulkan1 \
  libwayland-client0 libxkbcommon0 libxkbcommon-x11-0 libxcursor1 libfontconfig1 \
  fonts-dejavu-core fonts-noto-color-emoji ca-certificates bash zsh git python3 \
  iproute2 network-manager xkb-data libinput10 dbus-x11
apt-get clean
id eden >/dev/null 2>&1 || useradd -m -s /bin/bash -G video,render,audio eden
passwd -l root
echo singularity >/etc/hostname
echo "127.0.1.1 singularity" >> /etc/hosts
rm -f /usr/sbin/policy-rc.d /var/lib/dbus/machine-id
: >/etc/machine-id
ln -s /etc/machine-id /var/lib/dbus/machine-id
ls -lh /boot
lsinitramfs /boot/initrd.img-* | grep -Fx scripts/live
'
touch /live.ready
