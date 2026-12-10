#!/bin/sh
# One-off setup of the `lightamer-ci` container on QNAP: packages, then the
# pinned Rust toolchain. What must survive a rebuild lives on the volume
# (/mnt/lightamer); the packages do not, so this script is how they come back.
#
# Run it from the Mac through Scripts/gate-runner.py, never by typing into the
# container. Pack this file as `ci-setup.tar` in the local gate directory
# (without macOS extended attributes, Docker refuses them):
#   COPYFILE_DISABLE=1 tar --no-xattrs -cf ci-setup.tar -C Scripts ci-setup.sh
#   python3 Scripts/gate-runner.py put ci-setup /mnt/lightamer/setup
#   python3 Scripts/gate-runner.py start 'sh /mnt/lightamer/setup/ci-setup.sh'
# Progress: /mnt/lightamer/setup/setup.log; result: /mnt/lightamer/setup/setup.rc
set -eu

VOL=/mnt/lightamer
mkdir -p "$VOL/setup" "$VOL/src" "$VOL/target" "$VOL/rs"
exec > "$VOL/setup/setup.log" 2>&1
rm -f "$VOL/setup/setup.rc"
finish() {
    echo "$1" > "$VOL/setup/setup.rc"
}
trap 'finish $?' EXIT

echo "start $(date '+%F %T')"
export DEBIAN_FRONTEND=noninteractive

# Build tools and the native libraries the workspace links: lcms2 (colour),
# glib (lensfun), libpng and zlib (rawspeed), libjpeg-turbo and pugixml (rawspeed).
apt-get update
apt-get install -y --no-install-recommends \
    build-essential cmake pkg-config git curl ca-certificates \
    liblcms2-dev libglib2.0-dev libpng-dev zlib1g-dev libjpeg-dev libpugixml-dev

# Rust: the official installer, checked against its published checksum. The
# version is the one rust-toolchain.toml pins; rustup reads it from there.
WORK=$(mktemp -d)
DIST=https://static.rust-lang.org/rustup/dist/x86_64-unknown-linux-gnu
curl -sSf -o "$WORK/rustup-init" "$DIST/rustup-init"
curl -sSf -o "$WORK/rustup-init.sha256" "$DIST/rustup-init.sha256"
expected=$(cut -d' ' -f1 "$WORK/rustup-init.sha256")
actual=$(sha256sum "$WORK/rustup-init" | cut -d' ' -f1)
if [ "$expected" != "$actual" ]; then
    echo "rustup-init: checksum mismatch"
    exit 1
fi
chmod +x "$WORK/rustup-init"
"$WORK/rustup-init" -y --no-modify-path --profile minimal \
    --default-toolchain 1.100.0 --component rustfmt --component clippy
rm -rf "$WORK"

cargo --version
rustc --version
cargo fmt --version
cargo clippy --version
cmake --version | head -1
g++ --version | head -1
for p in lcms2 glib-2.0 libpng zlib libjpeg pugixml; do
    printf '%s %s\n' "$p" "$(pkg-config --modversion "$p")"
done
echo "end $(date '+%F %T')"
