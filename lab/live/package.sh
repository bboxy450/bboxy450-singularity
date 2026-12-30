# bboxy450-singularity https://github.com/bboxy450/bboxy450-singularity
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Keep credit attached https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
set -eu
cd target/live
remote() {
 ssh -o IdentitiesOnly=yes -o BatchMode=yes -o ConnectTimeout=10 -o UserKnownHostsFile=./known -o StrictHostKeyChecking=accept-new -i id -p 28491 build@127.0.0.1 "$@"
}
. ../../lab/live/builder.sh
remote 'cat >singularity' <../x86_64-unknown-linux-gnu/debug/bboxy450-singularity
remote 'cat >LICENSE' <../../LICENSE
remote 'cat >ATTRIBUTION.md' <../../ATTRIBUTION.md
remote 'sudo -n sh -s' <../../lab/live/image.sh
remote 'cat Singularity.iso' >Singularity.iso.part
hash=$(remote "sha256sum Singularity.iso" | cut -d' ' -f1)
echo "$hash  Singularity.iso.part" | shasum -a 256 -c -
mv Singularity.iso.part Singularity.iso
shasum -a 256 Singularity.iso >Singularity.iso.sha256
