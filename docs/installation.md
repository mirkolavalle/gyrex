# Installation

[Manual](README.md) · next: [Importing from the camera](importing.md)

- [What you need](#what-you-need)
- [Which file to download](#which-file-to-download)
- [Ubuntu, Linux Mint, Debian: the .deb packages](#ubuntu-linux-mint-debian-the-deb-packages)
- [Fedora: the .rpm package](#fedora-the-rpm-package)
- [Other distributions: the AppImage](#other-distributions-the-appimage)
- [Graphics drivers](#graphics-drivers)
- [Checking the download](#checking-the-download)
- [Building from source](#building-from-source)

## What you need

| Part | What Gyrex needs |
|---|---|
| **Processor** | 64-bit Intel or AMD (x86_64) |
| **System** | A Linux distribution as recent as Ubuntu 24.04, that is with glibc 2.39 or newer. `ldd --version` shows yours on the first line |
| **Graphics card** | One with Vulkan drivers: Gyrex draws everything on the card. Used so far on Intel graphics and on one NVIDIA card with NVIDIA's own driver; not yet on AMD |
| **Video decoding on the card** | Not required, but 8K files need it to play smoothly. Without it, Gyrex decodes on the processor |
| **Desktop** | X11 or Wayland. Used every day on X11 (XFCE); on Wayland tried on GNOME 46 and labwc, not yet on KDE Plasma. [What changes on Wayland](troubleshooting.md#starting-gyrex) |

## Which file to download

Everything is on the [latest release](https://github.com/mirkolavalle/gyrex/releases/latest) page, under
**Assets**:

| File | For |
|---|---|
| `gyrex_0.5.1-1+ubuntu24.04_amd64.deb` | Ubuntu 24.04, Linux Mint 22 and others based on Ubuntu 24.04 |
| `gyrex_0.5.1-1+ubuntu26.04_amd64.deb` | Ubuntu 26.04 and others based on it |
| `gyrex_0.5.1-1+deb13_amd64.deb` | Debian 13 and others based on it |
| `gyrex-0.5.1-1.fc45.x86_64.rpm` | Fedora 45 |
| `gyrex-0.5.1-x86_64.AppImage` | any other distribution that is recent enough, such as Arch Linux |
| `SHA256SUMS` | [checking the download](#checking-the-download), optional |
| `gyrex-0.5.1-x86_64.AppImage.zsync` | used by programs that update AppImages; you do not need to download it |

The commands on this page use version 0.5.1: with a newer one, change the number.

They all do the same things. The `.deb` and `.rpm` packages are much smaller (6 or 7 MB instead of
100) because they use the libraries of your system, and they add Gyrex to the applications menu. The
AppImage brings most libraries with it, so it does not depend on the versions your distribution has.

## Ubuntu, Linux Mint, Debian: the .deb packages

There are three, because each one works only with the FFmpeg version of its system: 6.1 in Ubuntu 24.04
and Linux Mint 22, 8.0 in Ubuntu 26.04, 7.1 in Debian 13. Download the right one and open a terminal in
the folder where you saved it.

**Ubuntu 24.04, Linux Mint 22**

```sh
sudo apt install ./gyrex_0.5.1-1+ubuntu24.04_amd64.deb
```

**Ubuntu 26.04**

```sh
sudo apt install ./gyrex_0.5.1-1+ubuntu26.04_amd64.deb
```

**Debian 13**

```sh
sudo apt install ./gyrex_0.5.1-1+deb13_amd64.deb
```

The `./` matters: without it, `apt` looks for a package with that name online. `apt` also downloads the
libraries that are missing, so you do not have to install anything by hand.

Start **Gyrex** from the applications menu, or double-click an `.insv` file.

- **Update:** download the new package and install it with the same command.
- **Remove:** `sudo apt remove gyrex`, then `sudo apt autoremove` for the libraries that nothing else
  uses.

### What gets installed with it

Most desktop systems already have nearly all of these.

| Packages | What Gyrex uses them for |
|---|---|
| Ubuntu 24.04: `libavcodec60` `libavformat60` `libavutil58` `libavdevice60` `libswscale7` `libswresample4`<br>Ubuntu 26.04: `libavcodec62` `libavformat62` `libavutil60` `libavdevice62` `libswscale9` `libswresample6`<br>Debian: `libavcodec61` `libavformat61` `libavutil59` `libavdevice61` `libswscale8` `libswresample5` | FFmpeg: reading, decoding and encoding video and audio. It brings in x264 and x265, used to export on the processor |
| `libasound2t64` | sound |
| `libvulkan1` | reaching the graphics card through its Vulkan driver |
| `libegl1` | OpenGL, the fallback when there is no Vulkan |
| `libx11-6` `libx11-xcb1` `libxcursor1` `libxi6` | window, pointer and mouse on X11 |
| `libwayland-client0` `libwayland-egl1` | the same on Wayland |
| `libxkbcommon0` `libxkbcommon-x11-0` | keyboard layouts |

These are *recommended*: `apt` installs them by default, but Gyrex also installs without them.

| Packages | Without them |
|---|---|
| `mesa-vulkan-drivers` (or another Vulkan driver) | on Intel and AMD, Gyrex falls back to OpenGL: it starts, but this has not been tried with videos |
| `va-driver-all` (or another VA-API driver) | Intel and AMD cards cannot decode or encode video, and the processor does it |
| `xdg-desktop-portal` | the windows for choosing files and folders open only if `zenity` is installed |

If you usually install with `--no-install-recommends`, add the ones you need yourself.

### If something goes wrong

- **Some dependencies cannot be installed, such as `libavcodec60`, `libavcodec61` or `libavcodec62`.**
  The package is for another system. The file name should have `+ubuntu24.04` on Ubuntu 24.04 and Linux
  Mint 22, `+ubuntu26.04` on Ubuntu 26.04 and `+deb13` on Debian 13. On any other system use the AppImage. On
  Ubuntu the *universe* repository, where FFmpeg is, may also be turned off:
  `sudo add-apt-repository universe` turns it on.
- **You moved from Ubuntu 24.04 to 26.04.** Install the package for 26.04: the old one asks for an FFmpeg
  that is no longer there.
- **"Download is performed unsandboxed as root".** Harmless: it only means that the file is in your
  home folder.
- **You used `dpkg -i` and it complains about dependencies.** `sudo apt install -f` downloads them and
  completes the installation.

## Fedora: the .rpm package

It is for Fedora 45, with FFmpeg 9.0. The FFmpeg in Fedora's own repositories cannot read H.265 on the
processor, nor export with x264 and x265, so Gyrex also asks for a part that is in
[RPM Fusion](https://rpmfusion.org/Configuration). If you do not have it yet, enable its *free*
repository, once:

```sh
sudo dnf install https://mirrors.rpmfusion.org/free/fedora/rpmfusion-free-release-$(rpm -E %fedora).noarch.rpm
```

Then, from the folder where you saved the package:

```sh
sudo dnf install ./gyrex-0.5.1-1.fc45.x86_64.rpm
```

`dnf` downloads the libraries that are missing. Start **Gyrex** from the applications menu, or
double-click an `.insv` file.

- **Update:** download the new package and install it with the same command.
- **Remove:** `sudo dnf remove gyrex`.
- **"nothing provides libavcodec-freeworld".** RPM Fusion is not enabled: run the first command.
- **It asks for another version of `libavcodec.so`.** The package is for another Fedora: use the AppImage.
- **Graphics card:** the drivers are in [the table below](#graphics-drivers).

The package was tried in a clean container, by playing and exporting a video on the processor: not yet on
a computer with Fedora.

## Other distributions: the AppImage

It is a single file, with nothing to install. Make it executable once, then start it:

```sh
chmod +x gyrex-0.5.1-x86_64.AppImage
./gyrex-0.5.1-x86_64.AppImage
```

To open a video or a folder directly, add its path:

```sh
./gyrex-0.5.1-x86_64.AppImage ~/Videos/VID_example.insv
```

- **Update:** download the new file and delete the old one. The file also contains the information that
  update programs such as [AppImageUpdate](https://github.com/AppImageCommunity/AppImageUpdate) need to
  download only the parts that changed.
- **Remove:** delete the file.
- **Menu entry and double click:** the AppImage does not add them by itself. Programs that manage
  AppImages can do it.

### What is inside, and what comes from your system

FFmpeg, x264, x265 and most other libraries are inside. A few must be those of your system, because
they work together with its drivers, its windows and its sound: ALSA, libdrm, X11, Wayland, fontconfig
and FreeType. Most desktops already have them. On a minimal system one may be missing: Gyrex does not
start, and the terminal names it, for example `error while loading shared libraries: libasound.so.2`
(ALSA, the sound library). This installs them all:

**Debian 13**

```sh
sudo apt install libasound2t64 libdrm2 libx11-6 libxcb1 libwayland-client0 \
    libfontconfig1 libfreetype6 libexpat1
```

**Fedora**

```sh
sudo dnf install alsa-lib libdrm libX11 libX11-xcb libxcb libwayland-client \
    fontconfig freetype expat
```

**Arch Linux**

```sh
sudo pacman -S --needed alsa-lib libdrm libx11 libxcb wayland fontconfig freetype2 expat
```

You also need:

- the [drivers of your graphics card](#graphics-drivers), which are never inside an AppImage;
- `xdg-desktop-portal` with the part for your desktop, such as `xdg-desktop-portal-gtk`: Gyrex asks it
  to open the windows for choosing files. Without it, it tries `zenity`.

With these packages and a Vulkan driver the AppImage starts on clean Debian 13, Fedora 45 and Arch Linux
systems. That was tried in containers, without a real graphics card or sound; the `.deb` for Debian 13 was
tried in the same way, by playing a video.

### If something goes wrong

- **It complains about FUSE.** AppImages use it to open themselves. Install your distribution's `fuse3`
  package, or do without:

  ```sh
  ./gyrex-0.5.1-x86_64.AppImage --appimage-extract-and-run
  ```

  This unpacks it into a temporary folder every time, so it takes a little longer to start.
- **"version `GLIBC_2.39' not found".** Your distribution is older than Ubuntu 24.04. The AppImage
  cannot run there; building from source may work, but it has not been tried on older systems.
- **"Permission denied".** The `chmod +x` command is missing, or the file is on a disk that does not
  allow programs to run.

## Graphics drivers

Gyrex uses two separate things of the graphics card:

- **Vulkan**, to draw: stitching, stabilization, the view and the exported frames. Without a Vulkan
  driver it falls back to OpenGL, which has not been tried with videos.
- **Hardware decoding and encoding**, to read the videos and for the "Fast" export. Intel and AMD cards
  offer it through VA-API, NVIDIA cards through NVDEC and NVENC. Without it the processor does the
  work.

| Card | Ubuntu, Mint, Debian | Fedora | Arch Linux |
|---|---|---|---|
| **Intel** | `mesa-vulkan-drivers` `intel-media-va-driver` | `mesa-vulkan-drivers` `libva-intel-media-driver` | `vulkan-intel` `intel-media-driver` |
| **AMD** | `mesa-vulkan-drivers` `mesa-va-drivers` | `mesa-vulkan-drivers` `mesa-va-drivers-freeworld` | `vulkan-radeon` `mesa` |
| **NVIDIA** | NVIDIA's own driver, on Ubuntu with `sudo ubuntu-drivers install` | NVIDIA's own driver, from RPM Fusion | NVIDIA's own driver, with `nvidia-utils` |

- `intel-media-va-driver` is for Intel graphics from 2014 (Broadwell) on. Older ones use
  `i965-va-driver`.
- `mesa-va-drivers-freeworld` is in [RPM Fusion](https://rpmfusion.org/Configuration): Fedora's own
  drivers for AMD leave out H.264 and H.265, the formats of these cameras.
- With NVIDIA, Gyrex has not been tried with the open source `nouveau` driver.
- Only Ubuntu 24.04 with Intel and NVIDIA has been tried on real cards. For the other systems the table
  lists the packages that provide the same drivers.

### Checking that they work

```sh
vulkaninfo --summary
vainfo
```

They are in `vulkan-tools` and `vainfo` on Ubuntu and Debian; in `vulkan-tools` and `libva-utils` on
Fedora and Arch Linux.

- **`vulkaninfo`** should name your graphics card. If it only names `llvmpipe`, the processor is drawing
  in place of the card: Gyrex starts, but it is very slow.
- **`vainfo`** is for Intel and AMD. Lines with `H264` or `HEVC` that end in `VLD` are formats the card
  can decode; those that end in `EncSlice` or `EncSliceLP` are formats it can encode. For NVIDIA use
  `nvidia-smi`, which shows whether the driver is working.

The ONE X2 in 4K and the X3 record in H.264; the ONE X2 in 5.7K, the X4, the X5 and the X6 in H.265 (HEVC).
The X6 needs 10-bit H.265: look for `HEVCMain10`.

### Two graphics cards

Many laptops have two. Gyrex decodes and draws on the same one, and prefers the one the screen is
connected to. The other helps with work beside playback. To pick the other, use **File → Settings… → Graphics card**; the change takes effect the
next time you start Gyrex.

## Checking the download

Optional: it tells you whether the files arrived complete and unchanged. Download `SHA256SUMS` into the
same folder, then:

```sh
sha256sum -c --ignore-missing SHA256SUMS
```

Every file you downloaded should be followed by `OK`. If one says `FAILED`, download it again.

## Building from source

Useful if there is no package for your system, or to try changes that are not released yet. Gyrex builds
and passes its tests on Ubuntu 24.04 (FFmpeg 6.1) and 26.04 (FFmpeg 8.0), Debian 13 (FFmpeg 7.1), Fedora
45 (FFmpeg 9.0) and Arch Linux (FFmpeg 9.1). It is developed and used on the first.

### 1. Libraries and tools

**Ubuntu, Linux Mint 22, Debian 13**

```sh
sudo apt install git curl gcc pkg-config clang libavcodec-dev libavformat-dev libavutil-dev \
    libswscale-dev libswresample-dev libavfilter-dev libavdevice-dev libasound2-dev
```

**Fedora**, after enabling [RPM Fusion](https://rpmfusion.org/Configuration) (the *free* repository):

```sh
sudo dnf install --allowerasing git curl gcc pkgconf-pkg-config clang ffmpeg-devel alsa-lib-devel
```

The FFmpeg in Fedora's own repositories, `ffmpeg-free`, is enough to build Gyrex but not to use it well:
it cannot decode H.265 on the processor and has no x264 or x265 for exporting. `--allowerasing` lets
`dnf` replace it with the complete one.

**Arch Linux**

```sh
sudo pacman -S --needed git curl gcc pkgconf clang ffmpeg alsa-lib
```

| What | Why |
|---|---|
| `gcc` | links the program |
| `pkg-config` | finds the libraries |
| `clang` | reads FFmpeg's headers to connect them to Rust |
| FFmpeg development files | video and audio |
| ALSA development files | sound |

To run Gyrex you also need the [drivers of the graphics card](#graphics-drivers).

### 2. Rust

Gyrex is written in Rust and developed with version 1.100. Distributions often have an older one: it is
better to install it with [rustup](https://rustup.rs), which keeps it in your home folder.

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Then open a new terminal, so that it finds `cargo`.

### 3. Build and start

```sh
git clone https://github.com/mirkolavalle/gyrex.git
cd gyrex
cargo run --release
```

The first time it downloads the Rust libraries and takes a few minutes; afterwards, only what changed is
built again. To open a video or a folder:

```sh
cargo run --release -- ~/Videos/VID_example.insv
```

`--release` matters: without it the program is slower, especially with 8K files.

The program is `target/release/gyrex`. You can copy it elsewhere on the same computer, but it
only works with the FFmpeg version it was built with: after a big update of the system, build it again.

To run the tests: `cargo test --release`.

**To update**, from the same folder: `git pull`, then `cargo run --release`.

### A .deb or .rpm package

On Ubuntu and Debian you can build a package for your own system, with the menu entry and the
double click on `.insv` files:

```sh
cargo install cargo-deb
packaging/build-deb.sh
sudo apt install ./target/package/debian/gyrex_*.deb
```

On Fedora:

```sh
sudo dnf install rpm-build
packaging/build-rpm.sh
sudo dnf install ./target/package/rpm/gyrex-*.rpm
```

The package is tied to the FFmpeg version of the system that built it, which is why there are several. To
build one for another system use `packaging/build-container.sh` with `ubuntu24.04`, `ubuntu26.04`, `debian13` or
`fedora45`: it needs Docker, and leaves the package in `target/`, for example in
`target/fedora45/package`.

### An AppImage

`packaging/build-appimage.sh` builds one in `target/package/appimage`. It needs
[linuxdeploy](https://github.com/linuxdeploy/linuxdeploy) and
[appimagetool](https://github.com/AppImage/appimagetool): download their AppImages, make them executable
and say where they are.

```sh
LINUXDEPLOY=~/tools/linuxdeploy-x86_64.AppImage \
APPIMAGETOOL=~/tools/appimagetool-x86_64.AppImage \
packaging/build-appimage.sh
```

An AppImage runs on systems as recent as the one that built it, or newer. This has only been done on
Ubuntu 24.04.
