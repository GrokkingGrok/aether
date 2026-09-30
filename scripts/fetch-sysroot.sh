#!/bin/bash
# Headers for the wgpu/winit build, extracted without root.
# pkg-config files are missing on this machine; the shared libraries are not.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
dest="$root/.sysroot"
workdir=$(mktemp -d)
trap 'rm -rf "$workdir"' EXIT
mkdir -p "$dest"
cd "$workdir"
dnf download --arch x86_64 libxkbcommon-devel wayland-devel
for rpm in ./*.rpm; do
    rpm2cpio "$rpm" | (cd "$dest" && cpio -idm)
done
echo "sysroot ready at $dest"
