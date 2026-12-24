#!/usr/bin/env bash
# Builds the Debian/Ubuntu package to publish, with its checksum, in target/package/debian.
#
#   packaging/build-deb.sh
#
# The package needs the FFmpeg version of the system it is built on: the one for Debian has it in
# its name. To build that one from another system: packaging/build-deb-debian.sh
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

out=$CARGO_TARGET_DIR/debian
rm -f "$out"/gyrex_*.deb "$out/SHA256SUMS"
# shellcheck source=/dev/null
revision=$(. /etc/os-release; [ "$ID" = debian ] && echo "1+deb$VERSION_ID" || echo 1)
cargo deb --locked --deb-revision "$revision"

cd "$out"
deb=$(ls gyrex_*.deb)
if dpkg-deb --fsys-tarfile "$deb" | grep -aqF "$HOME/"; then
    echo "the package still contains paths of $HOME: not to be published" >&2
    exit 1
fi
sha256sum "$deb" > SHA256SUMS
echo "Ready: $out/$deb"
