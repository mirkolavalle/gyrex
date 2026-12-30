#!/usr/bin/env bash
# Builds the package for another system in a container, with its checksum, in
# target/SYSTEM/package.
#
#   packaging/build-container.sh ubuntu24.04|ubuntu26.04|debian13|fedora45
#
# Needs docker and, for the .deb packages, cargo-deb: cargo install cargo-deb
set -euo pipefail

repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$repo"
tools=()
case ${1:-} in
    ubuntu24.04) image=ubuntu:24.04 ;;
    debian13) image=debian:13 ;;
    ubuntu26.04) image=ubuntu:26.04 ;;
    fedora45) image=fedora:45 ;;
    *) sed -n '2,7s/^# \{0,1\}//p' "$0" >&2; exit 1 ;;
esac
if [ "$1" != fedora45 ]; then
    cargo_deb=$(command -v cargo-deb) || { echo "cargo-deb is missing: cargo install cargo-deb" >&2; exit 1; }
    tools=(--volume "$cargo_deb:/usr/local/bin/cargo-deb:ro")
fi

# A copy of the files in git; what was compiled the last time stays, to be faster.
work=$repo/target/$1
mkdir -p "$work/src" "$work/cargo" "$work/package"
find "$work/src" -mindepth 1 -maxdepth 1 ! -name target -exec rm -rf {} +
git ls-files -z | tar --null --files-from=- --create | tar --extract --directory "$work/src"

docker run --rm \
    --volume "$(rustc --print sysroot):/rust:ro" \
    "${tools[@]}" \
    --volume "$work/cargo:/cargo-home" \
    --volume "$work/src:/build" \
    --env CARGO_HOME=/cargo-home --env OWNER="$(id -u):$(id -g)" \
    "$image" bash -euc '
        export PATH=/rust/bin:$PATH DEBIAN_FRONTEND=noninteractive
        trap "chown -R $OWNER /build /cargo-home" EXIT
        if command -v dnf > /dev/null; then
            dnf install -y -q gcc pkgconf-pkg-config clang rpm-build ffmpeg-free-devel alsa-lib-devel > /dev/null
            /build/packaging/build-rpm.sh
        else
            apt-get update -qq
            apt-get install -y -qq --no-install-recommends ca-certificates gcc pkg-config clang dpkg-dev \
                libavcodec-dev libavformat-dev libavutil-dev libswscale-dev libswresample-dev \
                libavfilter-dev libavdevice-dev libasound2-dev > /dev/null
            /build/packaging/build-deb.sh
        fi'

rm -f "$work/package"/*
if [ "$1" = fedora45 ]; then built=rpm; else built=debian; fi
cp "$work/src/target/package/$built"/* "$work/package/"
# the program itself: inside a package it is compressed
if grep -aqF "$HOME/" "$work/src/target/package/release/gyrex"; then
    echo "the package contains paths of $HOME: not to be published" >&2
    exit 1
fi
echo "Ready: $(ls "$work/package"/gyrex*)"
