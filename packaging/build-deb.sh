#!/usr/bin/env bash
# Builds the Debian/Ubuntu package to publish, with its checksum, in target/package/debian.
#
#   packaging/build-deb.sh
#
# The package needs the FFmpeg version of the system it is built on, which is in its name except for
# Ubuntu 24.04. To build it for another system: packaging/build-container.sh
# While the version in Cargo.toml ends with -dev the package is not to be published: it goes in
# target/package/dev with date and time in its version, which comes before the final one
# (0.3.0~dev20270131.0930 < 0.3.0), so each package installs over the previous one.
# Needs cargo-deb: cargo install cargo-deb
set -euo pipefail

repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$repo"
command -v cargo-deb > /dev/null || { echo "cargo-deb is missing: cargo install cargo-deb" >&2; exit 1; }

# The compiler writes the paths of the sources in the program, for the error messages: neutral names
# instead of the folders of whoever builds it. A folder of its own, because other flags mean
# building everything again.
cargo_home=${CARGO_HOME:-$HOME/.cargo}
rustup_home=${RUSTUP_HOME:-$HOME/.rustup}
export CARGO_TARGET_DIR=$repo/target/package
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$repo=/gyrex --remap-path-prefix=$cargo_home=/cargo --remap-path-prefix=$rustup_home=/rustup"

version=$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)
case $version in
    *-dev) out=$CARGO_TARGET_DIR/dev ;;
    *) out=$CARGO_TARGET_DIR/debian ;;
esac
mkdir -p "$out"
rm -f "$out"/gyrex_*.deb "$out/SHA256SUMS"
# shellcheck source=/dev/null
revision=$(. /etc/os-release
    case $ID$VERSION_ID in
        debian*) echo "1+deb$VERSION_ID" ;;
        ubuntu26.04) echo "1+ubuntu$VERSION_ID" ;;
        *) echo 1 ;;
    esac)
case $version in
    *-dev) cargo deb --locked --output "$out/" --deb-version "${version%-dev}~dev$(date +%Y%m%d.%H%M)-$revision" ;;
    *) cargo deb --locked --deb-revision "$revision" ;;
esac

cd "$out"
deb=$(ls gyrex_*.deb)
if dpkg-deb --fsys-tarfile "$deb" | grep -aqF "$HOME/"; then
    echo "the package still contains paths of $HOME: not to be published" >&2
    exit 1
fi
sha256sum "$deb" > SHA256SUMS
echo "Ready: $out/$deb"
