#!/usr/bin/env bash
# Installs the .deb or the .rpm in this clean system and starts Gyrex on a fake screen; then the same
# with the AppImage, if there is one.
#
#   packaging/ci/check-packages.sh FOLDER
set -euo pipefail
folder=$(cd "$1" && pwd)
export DEBIAN_FRONTEND=noninteractive

package=$(find "$folder" -name '*.deb' -o -name '*.rpm')
image=$(find "$folder" -name '*.AppImage')
if command -v dnf > /dev/null; then
    # FFmpeg with the formats of the cameras is there
    dnf install -y -q "https://mirrors.rpmfusion.org/free/fedora/rpmfusion-free-release-$(rpm -E %fedora).noarch.rpm" > /dev/null
    get() { dnf install -y -q --setopt=install_weak_deps=False "$@" > /dev/null; }
    screen_tools=(xorg-x11-server-Xvfb xdotool mesa-vulkan-drivers)
else
    apt-get update -qq
    get() { apt-get install -y -qq --no-install-recommends "$@" > /dev/null; }
    screen_tools=(xvfb xdotool mesa-vulkan-drivers)
fi
# the package alone first, so that a missing dependency shows
get "$package"
if ldd /usr/bin/gyrex | grep "not found"; then echo "libraries missing after installing $package" >&2; exit 1; fi
get "${screen_tools[@]}"

export DISPLAY=:9 XDG_RUNTIME_DIR=/tmp/run
mkdir -p "$XDG_RUNTIME_DIR"; chmod 700 "$XDG_RUNTIME_DIR"
Xvfb :9 -screen 0 1280x800x24 > /dev/null 2>&1 &
screen=$!
trap 'kill $screen' EXIT
sleep 2

# the window appears and the program is still running a few seconds later
starts() {
    "$@" > /tmp/gyrex.log 2>&1 &
    local program=$! window=
    for _ in $(seq 30); do
        window=$(xdotool search --onlyvisible --name '^Gyrex$' 2> /dev/null || true)
        [ -z "$window" ] || break
        sleep 1
    done
    sleep 3
    if [ -z "$window" ] || ! kill -0 $program 2> /dev/null; then
        echo "Gyrex did not start: $*" >&2; cat /tmp/gyrex.log >&2; exit 1
    fi
    kill $program; wait $program 2> /dev/null || true
    echo "starts: $*"
}
starts gyrex
if [ -n "$image" ]; then
    chmod +x "$image"
    (cd /tmp && "$image" --appimage-extract > /dev/null)
    # without the package, whose libraries would hide the ones missing in the AppImage
    apt-get purge -y -qq --autoremove gyrex > /dev/null
    # the libraries that the manual asks for
    apt-get install -y -qq --no-install-recommends libasound2t64 libdrm2 libx11-6 libxcb1 \
        libwayland-client0 libfontconfig1 libfreetype6 libexpat1 > /dev/null
    starts /tmp/squashfs-root/AppRun
fi
