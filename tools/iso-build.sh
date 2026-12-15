#!/usr/bin/env bash
# iso-build.sh — build the Aura adOS installer ISO (task 007). Runs on Arch
# (the VM): needs archiso. Starts from Arch's releng profile and changes
# only what Aura needs — every change is listed below.
#
#   tools/iso-build.sh [out-dir]      default ~/iso-out
#
#   1. names: ISO "auraos", label AURAOS_YYYYMM, boot entries
#      "Aura adOS installer" (wording "based on Arch Linux" only)
#   2. aura-install starts by itself on tty1 (root's .zlogin)
#   3. the Aura OS source rides along in /usr/share/aura-os-src, from
#      the tracked desktop source
set -euo pipefail

REPO="$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)"
out="${1:-$HOME/iso-out}"
mkdir -p "$out"
out=$(realpath "$out")
build=$(mktemp -d "$out/.build.XXXXXXXX")
prof="$build/profile"
work="$build/work"

command -v mkarchiso >/dev/null || { echo "iso-build: install archiso first" >&2; exit 1; }

cp -r /usr/share/archiso/configs/releng "$prof"

# 1. names
label="AURAOS_$(date +%Y%m)"
sed -i -E "s|^iso_name=.*|iso_name=\"auraos\"|;
           s|^iso_label=.*|iso_label=\"$label\"|;
           s|^iso_publisher=.*|iso_publisher=\"Aura adOS\"|;
           s|^iso_application=.*|iso_application=\"Aura adOS installer (based on Arch Linux)\"|" "$prof/profiledef.sh"
grep -rl 'Arch Linux install medium' "$prof"/{efiboot,grub,syslinux} 2>/dev/null \
    | xargs -r sed -i 's/Arch Linux install medium/Aura adOS installer/g'

# 2. the installer + auto-start (+ lspci, which it uses to pick GPU drivers)
for pkg in pciutils python curl alsa-utils rsync; do
    grep -qx "$pkg" "$prof/packages.x86_64" || echo "$pkg" >> "$prof/packages.x86_64"
done
if [[ -n ${AURA_ISO_CACHE:-} ]]; then
    sed -i "s|^#CacheDir .*|CacheDir = $AURA_ISO_CACHE|" "$prof/pacman.conf"
fi
sed -i "s/^airootfs_image_tool_options=.*/airootfs_image_tool_options=('-comp' 'zstd' '-Xcompression-level' '6' '-processors' '4')/" "$prof/profiledef.sh"
git -C "$REPO" archive HEAD:iso/airootfs | tar -x -C "$prof/airootfs"
sed -i 's|^file_permissions=(|file_permissions=(\n  ["/usr/local/bin/aurora-apps"]="0:0:755"\n  ["/usr/local/bin/aura-install"]="0:0:755"|' "$prof/profiledef.sh"
cat >> "$prof/airootfs/root/.zlogin" <<'EOF'

# Aura adOS: the installer on the first console
if [[ $(tty) == /dev/tty1 && -z ${AURA_INSTALL_DONE:-} ]]; then
    export AURA_INSTALL_DONE=1
    /usr/local/bin/aura-install
fi
EOF

# 3. the source, without the VM disk and build dirs
mkdir -p "$prof/airootfs/usr/share/aura-os-src"
git -C "$REPO" archive HEAD -- bin config assets themes install lib rust term tools install.sh LICENSE THIRD-PARTY-NOTICES.md |
    tar -x -C "$prof/airootfs/usr/share/aura-os-src"
git -C "$REPO" rev-parse HEAD > "$prof/airootfs/usr/share/aura-os-src/REVISION"

sudo mkarchiso -v -w "$work" -o "$out" "$prof"
sudo rm -rf -- "$build"
cd "$out" && sha256sum auraos-*.iso > SHA256SUMS && ls -lh auraos-*.iso && cat SHA256SUMS
