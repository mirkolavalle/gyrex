#!/usr/bin/env bash
# Builds the AppImage to publish, with its checksum, in target/package/appimage.
#
#   packaging/build-appimage.sh
#
# It takes FFmpeg and the other libraries from the system it is built on, and runs on systems of
# the same age or newer. Needs linuxdeploy and appimagetool: in PATH, or their paths in
# LINUXDEPLOY and APPIMAGETOOL. With the path of a runtime (the part that starts an AppImage) in
# APPIMAGE_RUNTIME, appimagetool uses that one instead of downloading the latest.
set -euo pipefail

repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$repo"
linuxdeploy=${LINUXDEPLOY:-$(command -v linuxdeploy || true)}
appimagetool=${APPIMAGETOOL:-$(command -v appimagetool || true)}
[ -x "$linuxdeploy" ] || { echo "linuxdeploy is missing: https://github.com/linuxdeploy/linuxdeploy/releases" >&2; exit 1; }
[ -x "$appimagetool" ] || { echo "appimagetool is missing: https://github.com/AppImage/appimagetool/releases" >&2; exit 1; }

# As in build-deb.sh: neutral names instead of the folders of whoever builds it.
cargo_home=${CARGO_HOME:-$HOME/.cargo}
rustup_home=${RUSTUP_HOME:-$HOME/.rustup}
export CARGO_TARGET_DIR=$repo/target/package
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$repo=/gyrex --remap-path-prefix=$cargo_home=/cargo --remap-path-prefix=$rustup_home=/rustup"
cargo build --release --locked

version=$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)
out=$CARGO_TARGET_DIR/appimage
dir=$out/AppDir
rm -rf "$out"
mkdir -p "$dir/usr/share/mime/packages"
cp packaging/gyrex.xml "$dir/usr/share/mime/packages/"

# Libraries that must be those of the system, because they work with its drivers or its sound and
# window servers: left out, with a spare copy for the systems without them (see AppRun).
declare -A fallback=(
    [va]="libva.so.2 libva-drm.so.2 libva-x11.so.2"
    [vdpau]="libvdpau.so.1"
    [vulkan]="libvulkan.so.1"
    [opencl]="libOpenCL.so.1"
    [gl]="libGL.so.1 libGLX.so.0 libGLdispatch.so.0"
    [gbm]="libgbm.so.1"
    [jack]="libjack.so.0 libdb-5.3.so"
    [usb]="libusb-1.0.so.0"
    [xcb-dri3]="libxcb-dri3.so.0"
    [x11-xcb]="libX11-xcb.so.1"
    [xkbcommon]="libxkbcommon.so.0 libxkbcommon-x11.so.0 libxcb-xkb.so.1"
    [gmp]="libgmp.so.10"
    [com_err]="libcom_err.so.2"
    [fribidi]="libfribidi.so.0"
    [harfbuzz]="libharfbuzz.so.0 libgraphite2.so.3"
    [gpg-error]="libgpg-error.so.0"
)
exclude=()
# some are opened only when the program runs: those are found by the second command
libraries=$(ldd "$CARGO_TARGET_DIR/release/gyrex"; PATH="$PATH:/usr/sbin:/sbin" ldconfig -p | sed -n 's/ (libc6,x86-64[^)]*)//p')
for group in "${!fallback[@]}"; do
    mkdir -p "$dir/usr/fallback/$group"
    for lib in ${fallback[$group]}; do
        path=$(awk -v lib="$lib" '$1 == lib { print $3; exit }' <<< "$libraries")
        [ -n "$path" ] || { echo "$lib not found" >&2; exit 1; }
        cp -L "$path" "$dir/usr/fallback/$group/$lib"
        exclude+=(--exclude-library "$lib")
    done
done

"$linuxdeploy" --appdir "$dir" \
    --executable "$CARGO_TARGET_DIR/release/gyrex" \
    --desktop-file packaging/gyrex.desktop \
    --icon-file packaging/gyrex.svg \
    --custom-apprun packaging/AppRun \
    "${exclude[@]}" > "$out/linuxdeploy.log" 2>&1 || { tail -20 "$out/linuxdeploy.log" >&2; exit 1; }
install -Dm644 LICENSE "$dir/usr/share/doc/gyrex/copyright"

# Every library needed must be in the AppImage, or be one that any Linux desktop has.
system="ld-linux-x86-64.so.2 libc.so.6 libm.so.6 libdl.so.2 libpthread.so.0 librt.so.1 libresolv.so.2
    libgcc_s.so.1 libstdc++.so.6 libz.so.1 libexpat.so.1 libfontconfig.so.1 libfreetype.so.6
    libasound.so.2 libdrm.so.2 libX11.so.6 libxcb.so.1 libwayland-client.so.0"
missing=$(comm -23 \
    <(find "$dir/usr" -type f \( -name '*.so*' -o -name gyrex \) -exec objdump -p {} + 2> /dev/null | awk '$1 == "NEEDED" { print $2 }' | sort -u) \
    <({ find "$dir/usr" -name '*.so*' -printf '%f\n'; tr -s ' \n' '\n' <<< "$system"; } | sort -u))
[ -z "$missing" ] || { echo "libraries neither in the AppImage nor in every system: $missing" >&2; exit 1; }

if grep -rqaF "$HOME/" "$dir"; then
    echo "the AppImage would contain paths of $HOME: not to be published" >&2
    exit 1
fi

cd "$out"
image=gyrex-$version-x86_64.AppImage
ARCH=x86_64 "$appimagetool" --no-appstream ${APPIMAGE_RUNTIME:+--runtime-file "$APPIMAGE_RUNTIME"} \
    --updateinformation "gh-releases-zsync|mirkolavalle|gyrex|latest|gyrex-*x86_64.AppImage.zsync" \
    "$dir" "$image"
sha256sum "$image" > SHA256SUMS
echo "Ready: $out/$image"
