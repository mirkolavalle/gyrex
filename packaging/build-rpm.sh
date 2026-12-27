#!/usr/bin/env bash
# Builds the Fedora package to publish, with its checksum, in target/package/rpm.
#
#   packaging/build-rpm.sh
#
# The package needs the FFmpeg version of the Fedora it is built on. To build it from another
# system: packaging/build-container.sh fedora45
# Needs rpm-build: sudo dnf install rpm-build
set -euo pipefail

repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$repo"
command -v rpmbuild > /dev/null || { echo "rpmbuild is missing: sudo dnf install rpm-build" >&2; exit 1; }

# neutral names instead of the folders of whoever builds it, as in build-deb.sh
cargo_home=${CARGO_HOME:-$HOME/.cargo}
rustup_home=${RUSTUP_HOME:-$HOME/.rustup}
export CARGO_TARGET_DIR=$repo/target/package
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$repo=/gyrex --remap-path-prefix=$cargo_home=/cargo --remap-path-prefix=$rustup_home=/rustup"
cargo build --release --locked
program=$CARGO_TARGET_DIR/release/gyrex
if grep -aqF "$HOME/" "$program"; then
    echo "the program still contains paths of $HOME: not to be published" >&2
    exit 1
fi

out=$CARGO_TARGET_DIR/rpm
rm -rf "$out"
mkdir -p "$out"
version=$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
rpmbuild -bb --quiet --define "_topdir $work" --define "_rpmdir $out" --define "_build_name_fmt %{NAME}-%{VERSION}-%{RELEASE}.%{ARCH}.rpm" \
    --define "gyrex_version $version" --define "gyrex_source $repo" --define "gyrex_program $program" packaging/gyrex.spec

cd "$out"
rpm=$(ls gyrex-*.rpm)
sha256sum "$rpm" > SHA256SUMS
echo "Ready: $out/$rpm"
