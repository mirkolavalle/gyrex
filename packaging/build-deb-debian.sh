#!/usr/bin/env bash
# Builds the package for Debian 13 from any system, in a container, with its checksum, in
# target/debian13/package.
#
#   packaging/build-deb-debian.sh
#
# Needs docker, and cargo-deb: cargo install cargo-deb
set -euo pipefail

repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$repo"
cargo_deb=$(command -v cargo-deb) || { echo "cargo-deb is missing: cargo install cargo-deb" >&2; exit 1; }

# A copy of the files in git; what was compiled the last time stays, to be faster.
work=$repo/target/debian13
mkdir -p "$work/src" "$work/cargo" "$work/package"
find "$work/src" -mindepth 1 -maxdepth 1 ! -name target -exec rm -rf {} +
git ls-files -z | tar --null --files-from=- --create | tar --extract --directory "$work/src"

docker run --rm \
    --volume "$(rustc --print sysroot):/rust:ro" \
    --volume "$cargo_deb:/usr/local/bin/cargo-deb:ro" \
    --volume "$work/cargo:/cargo-home" \
    --volume "$work/src:/build" \
    --env CARGO_HOME=/cargo-home --env OWNER="$(id -u):$(id -g)" \
    debian:13 bash -euc '
        export PATH=/rust/bin:$PATH DEBIAN_FRONTEND=noninteractive
        trap "chown -R $OWNER /build /cargo-home" EXIT
        apt-get update -qq
        apt-get install -y -qq --no-install-recommends ca-certificates gcc pkg-config clang dpkg-dev \
            libavcodec-dev libavformat-dev libavutil-dev libswscale-dev libswresample-dev \
            libavfilter-dev libavdevice-dev libasound2-dev > /dev/null
        /build/packaging/build-deb.sh'

rm -f "$work/package"/*
cp "$work/src/target/package/debian"/* "$work/package/"
if dpkg-deb --fsys-tarfile "$work/package"/*.deb | grep -aqF "$HOME/"; then
    echo "the package contains paths of $HOME: not to be published" >&2
    exit 1
fi
echo "Ready: $(ls "$work/package"/*.deb)"
