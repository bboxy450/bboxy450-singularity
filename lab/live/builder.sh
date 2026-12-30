# bboxy450-singularity https://github.com/bboxy450/bboxy450-singularity
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Keep credit attached https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
# Called from package.sh in target/live. Only a throwaway QEMU guest gets root.
if ! test -f builder.pid || ! kill -0 "$(cat builder.pid)" 2>/dev/null; then
    disk=debian-13-genericcloud-arm64.qcow2
    if ! test -f "$disk"; then
        curl --retry 3 -fsSL https://cloud.debian.org/images/cloud/trixie/20261217-2695/debian-13-genericcloud-arm64-20261217-2695.qcow2 -o "$disk"
    fi
    echo 'd9edec26f04bb196caa6d49e351be5b2b1e34db01cfb954b4a70da605b4c64e2128b7520c8ca25e226da2c504ca56c35df186c3ee62368aa62b5a615c283135c  debian-13-genericcloud-arm64.qcow2' | shasum -a 512 -c -
    if ! test -e builder.qcow2; then
        ssh-keygen -q -t ed25519 -N '' -f id
        venv/bin/python ../../lab/live/seed.py
        qemu-img create -f qcow2 -F qcow2 -b "$disk" builder.qcow2 14G
    fi
    qemu-system-aarch64 -accel hvf -machine virt,highmem=off -cpu host -smp 4 -m 3072 \
        -bios /opt/homebrew/share/qemu/edk2-aarch64-code.fd -display none -serial file:console \
        -drive file=builder.qcow2,if=virtio,format=qcow2 -drive file=seed.iso,if=virtio,format=raw,readonly=on \
        -nic user,model=virtio-net-pci,hostfwd=tcp:127.0.0.1:28491-:22 -pidfile builder.pid -daemonize
fi
for i in $(seq 1 30); do
    if remote true 2>/dev/null; then break; fi
    sleep 2
done
remote 'test "$(uname -m)" = aarch64 && test "$(id -un)" = build'
if ! remote 'test -f /live.ready'; then
    remote 'sudo -n sh -se' <<'GUEST'
export DEBIAN_FRONTEND=noninteractive
dpkg --add-architecture amd64
echo "deb https://deb.debian.org/debian trixie main" >/etc/apt/sources.list
if test -f /etc/apt/sources.list.d/debian.sources; then mv /etc/apt/sources.list.d/debian.sources /root/builder.sources; fi
apt-get update -qq
apt-get install -y --no-install-recommends debootstrap qemu-user qemu-user-binfmt squashfs-tools xorriso grub-common mtools dosfstools ca-certificates curl
cd /tmp
apt-get download grub-pc-bin:amd64 grub-efi-amd64-bin:amd64
for f in grub*.deb; do dpkg-deb -x "$f" /; done
test -f /proc/sys/fs/binfmt_misc/qemu-x86_64
if ! test -f /live/etc/debian_version; then
    debootstrap --variant=minbase --arch=amd64 trixie /live https://deb.debian.org/debian
fi
GUEST
    remote 'sudo -n sh -s' <../../lab/live/rootfs.sh
fi
