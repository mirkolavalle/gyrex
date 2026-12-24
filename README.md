<p align="center"><img src="packaging/gyrex-256.png" width="128" alt=""></p>

# Gyrex

A native Linux player and exporter for 360° video from Insta360 cameras.

Gyrex opens the original `.insv` files, stitches and stabilizes them live on the GPU, and exports
either a 360° video or a regular flat one framed the way you want. Your original files are never
modified.

> **Status:** early (0.1.4), a personal project developed in spare time. It is used mostly with a
> ONE X2; see [Cameras](#cameras) for what has been tried. The interface is in English and
> Italian.

![Gyrex showing a very wide, curved view of a dirt road from a 360° motorcycle video, with the video list, the color and stabilization panels, and the timeline with three keyframes](assets/screenshot.jpg)

## Features

- **Watch** `.insv` files in 360° without converting them first: look around, zoom, roll. Zooming all the
  way out gives a "little planet" when looking down, or a tunnel around the sky
  when looking up.
- **Stabilization** from the camera's gyroscope, with a level horizon or a locked direction, using the
  timing stored in each file.
- **Rolling shutter correction**: the sensor reads the image row by row while the camera moves, so
  vibrations bend it. Each row is straightened with the gyroscope, which leaves less wobble in bumpy
  footage.
- **Stitching** based on the factory lens calibration stored in the file, plus a dynamic seam that
  adapts frame by frame to nearby objects.
- **Reframing** with keyframes: direction, zoom and roll, with a choice of easing curves.
- **Color adjustments** for each video: saturation, contrast and shadows. The file is never modified.
- **Export** the whole video or a range:
  - 360° at 3840×1920, with the metadata that players and YouTube need to recognize it;
  - flat in 16:9, 9:16, 4:5 or 1:1;
  - H.264 or H.265, on the CPU (x264/x265) or on the GPU (VAAPI on Intel and AMD, NVENC on NVIDIA).
- **Import** from the camera over USB or from its microSD card, with thumbnails and a 360° preview;
  videos you already have are skipped.

The export uses the same shader as the player, so what you see is what you get.

## Cameras

What has been tried on each camera, on real files:

| Camera | Recording mode | Playback | Stitching | Level horizon | Rolling shutter | Export |
|---|---|:-:|:-:|:-:|:-:|:-:|
| **ONE X2** | 4K | ✅ | ✅ | ✅ | ✅ | ✅ |
| | 5.7K (two files) | ✅ | ✅ | ✅ | ➖ | ✅ |
| **X3** | 5.7K (two files) | ✅ | ✅ | ✅ | ✅ | ✅ |
| **X4** | 8K, 30 fps | ✅ | ✅ | ✅ | ✅ | ✅ |
| **X5** | 8K, 25 fps | ✅ | ✅ | ✅ | ✅ | ✅ |
| **X6** | 8K, 50 fps, 10-bit | 🟡 | ➖ | 🟡 | ➖ | 🟡 |

✅ tried and working · 🟡 works with limits, see below · ➖ applied, but not checked yet

| Camera | Tried on | Notes |
|---|---|---|
| **ONE X2** | 76 videos in 4K from a motorcycle, one short 5.7K clip | The author's camera, the only one used every day and the only one whose import over USB has been tried. |
| **X3** | 2 clips, one recorded while moving | |
| **X4** | 1 clip, recorded while moving | |
| **X5** | 1 clip, recorded on a motorcycle | |
| **X6** | 4 clips, up to 60 fps, from a modified camera with both lenses facing the same way | The shape of the lenses is right, but the seam and the correction of vibrations need a regular video to be checked. Skips a few frames, shows 10-bit in 8 bits, exports slowly, no Dolby Vision colors. |

Other modes of these cameras should work too: the lens calibration, the timing of the gyroscope and
the speed of the sensor are read from each file. Not tried at all: X4 Air, ONE X, ONE R, ONE RS.

Recordings split into two files (`_00_` and `_10_`) are treated as a single video: keep both in the
same folder. If you have a camera or a mode that is not in the table, reports are welcome.

## Install

Both files are in the [latest release](https://github.com/mirkolavalle/gyrex/releases/latest), for
x86_64. It works on X11 desktops: it is developed on one (Xfce). Wayland support is built in but has
not been tried yet.

### Ubuntu 24.04, Linux Mint 22: `.deb`

Download the `.deb` and install it from the folder where you saved it:

```sh
sudo apt install ./gyrex_0.1.4-1_amd64.deb
```

Gyrex then appears in the applications menu and opens `.insv` files with a double click. To remove it:
`sudo apt remove gyrex`.

The package uses the system's FFmpeg 6.1, so it does not install on Debian or on Ubuntu releases with
another FFmpeg version: there, use the AppImage.

### Other distributions: AppImage

One file of about 100 MB with FFmpeg inside, nothing to install. It needs a distribution as recent as
Ubuntu 24.04 (glibc 2.39 or newer):

```sh
chmod +x gyrex-0.1.4-x86_64.AppImage
./gyrex-0.1.4-x86_64.AppImage
```

It opens and plays a video on clean Debian 13, Fedora 45 and Arch Linux systems, tried in containers
without a real graphics card. The drivers of the card (Vulkan, and VA-API or NVIDIA's) are those of
the system.

## Building

Gyrex is developed on Ubuntu 24.04 (x86_64) with FFmpeg 6.1 and Rust 1.100. It needs a GPU with
Vulkan drivers; so far it has been run on Intel graphics and on one NVIDIA card (T550, with NVIDIA's
proprietary driver), not yet on AMD. With more than one card, choose which to use in the settings.

Install Rust with [rustup](https://rustup.rs), then the libraries:

```sh
sudo apt install pkg-config clang libavcodec-dev libavformat-dev libavutil-dev \
    libswscale-dev libswresample-dev libavfilter-dev libavdevice-dev libasound2-dev
```

From the project folder:

```sh
cargo run --release                  # start the app
cargo run --release -- VIDEO.insv    # open a video, or a folder
```

To build and install a Debian/Ubuntu package, which also adds the menu entry and opens `.insv`
files with a double click:

```sh
cargo install cargo-deb
packaging/build-deb.sh
sudo apt install ./target/package/debian/gyrex_0.1.4-1_amd64.deb
```

`packaging/build-appimage.sh` builds the AppImage; it needs
[linuxdeploy](https://github.com/linuxdeploy/linuxdeploy) and
[appimagetool](https://github.com/AppImage/appimagetool).

## Controls

| Input | Action |
|---|---|
| Drag, <kbd>W</kbd> <kbd>A</kbd> <kbd>S</kbd> <kbd>D</kbd> | Look around |
| Mouse wheel, slider on the video, <kbd>+</kbd> <kbd>-</kbd> | Zoom (finer with <kbd>Shift</kbd> on wheel and slider) |
| <kbd>Shift</kbd> + drag, <kbd>Q</kbd> <kbd>E</kbd> | Roll |
| <kbd>0</kbd> | Reset the view |
| <kbd>Space</kbd> | Play / pause |
| <kbd>←</kbd> <kbd>→</kbd> | Back / forward 5 s (30 s with <kbd>Shift</kbd>) |
| <kbd>P</kbd> <kbd>N</kbd> | Previous / next video |
| <kbd>M</kbd> | Mute |
| <kbd>G</kbd> | Stabilization: off, horizon, locked |
| <kbd>R</kbd> | Rolling shutter correction on or off |
| <kbd>K</kbd> / <kbd>J</kbd> | Dynamic seam on or off / show the seam |
| <kbd>F</kbd> | Add or update a keyframe |
| <kbd>,</kbd> <kbd>.</kbd> | Previous / next keyframe |
| <kbd>I</kbd> <kbd>O</kbd> | Start / end of the range to export |
| <kbd>Ctrl</kbd>+<kbd>O</kbd>, <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>O</kbd> | Open a video / a folder |
| <kbd>Ctrl</kbd>+<kbd>I</kbd> | Import |
| <kbd>Ctrl</kbd>+<kbd>E</kbd>, <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>E</kbd> | Export the range / the whole video |

## Known limits

- Objects very close to the camera can still show a small ripple along the seam: the two lenses see
  them from different positions.
- 360° export is always 3840×1920, even from 5.7K files.
- One range per export; editing and joining clips is left to video editors.

## How it was made

Gyrex is developed with the help of AI: the author decides what it does and tries it on real ONE X2
footage. Keep this in mind when judging how mature it is.

It is written from scratch in Rust, with [egui](https://github.com/emilk/egui),
[wgpu](https://wgpu.rs) and [FFmpeg](https://ffmpeg.org). The file format was worked out from
recorded files, public documentation and open source projects, without reverse engineering
Insta360's software.

## License

Code: [GPL-3.0-or-later](LICENSE). The camera pictures have their own Creative Commons licenses,
listed in [`assets/CREDITS.md`](assets/CREDITS.md).

The AppImage includes FFmpeg, x264, x265 and other libraries, taken unmodified from the Ubuntu 24.04
packages. Their licenses are inside it, in `usr/share/doc`; their source code is available from
Ubuntu, for example [FFmpeg](https://packages.ubuntu.com/source/noble/ffmpeg),
[x264](https://packages.ubuntu.com/source/noble/x264) and
[x265](https://packages.ubuntu.com/source/noble/x265).

Gyrex is an independent project, not affiliated with or endorsed by Insta360. Insta360 and its
product names are trademarks of their owner.
