#!/usr/bin/env bash
# Installs what is needed to build the packages in a clean container of Ubuntu, Debian or Fedora.
# With "appimage" as argument, also what the AppImage needs. Fixed versions, with their checksums.
set -euo pipefail

rust=1.100.1
cargo_deb=3.8.0
export DEBIAN_FRONTEND=noninteractive

packages=(ca-certificates curl gcc pkg-config clang dpkg-dev libavcodec-dev libavformat-dev
    libavutil-dev libswscale-dev libswresample-dev libavfilter-dev libavdevice-dev libasound2-dev)
if [ "${1:-}" = appimage ]; then
    # `file` for appimagetool; the libraries are those opened when the program runs, copied in the AppImage
    packages+=(binutils file libvulkan1 libgl1 libegl1 libgbm1 libxkbcommon0 libxkbcommon-x11-0
        libwayland-client0 libwayland-egl1 libx11-xcb1 libxcursor1 libxi6)
fi
if command -v dnf > /dev/null; then
    dnf install -y -q gcc pkgconf-pkg-config clang rpm-build ffmpeg-free-devel alsa-lib-devel > /dev/null
else
    apt-get update -qq
    apt-get install -y -qq --no-install-recommends "${packages[@]}" > /dev/null
fi

curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
    | sh -s -- -y --profile minimal --default-toolchain "$rust" --no-modify-path
bin=${CARGO_HOME:-$HOME/.cargo}/bin
export PATH=$bin:$PATH
command -v dnf > /dev/null || cargo install cargo-deb --version "$cargo_deb" --locked --quiet

# for the next steps of the workflow
say() { if [ -n "${GITHUB_ENV:-}" ]; then echo "$1" >> "$GITHUB_ENV"; else echo "export $1"; fi; }
[ -z "${GITHUB_PATH:-}" ] || echo "$bin" >> "$GITHUB_PATH"

if [ "${1:-}" = appimage ]; then
    tools=${RUNNER_TEMP:-/tmp}/appimage-tools
    mkdir -p "$tools"
    get() {
        curl --proto '=https' -sSfL -o "$tools/$1" "$2"
        echo "$3  $tools/$1" | sha256sum --check --quiet
        chmod +x "$tools/$1"
    }
    get linuxdeploy https://github.com/linuxdeploy/linuxdeploy/releases/download/1-alpha-20251107-1/linuxdeploy-x86_64.AppImage \
        c20cd71e3a4e3b80c3483cef793cda3f4e990aca14014d23c544ca3ce1270b4d
    get appimagetool https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage \
        ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
    get runtime https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 \
        2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
    say "LINUXDEPLOY=$tools/linuxdeploy"
    say "APPIMAGETOOL=$tools/appimagetool"
    say "APPIMAGE_RUNTIME=$tools/runtime"
    # there is no FUSE in a container
    say "APPIMAGE_EXTRACT_AND_RUN=1"
fi
