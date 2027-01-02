<p align="center"><img src="packaging/gyrex-256.png" width="128" alt=""></p>

# Gyrex

A native Linux player and exporter for 360° video from Insta360 cameras.

Gyrex opens the original `.insv` files, stitches and stabilizes them live on the GPU, and exports
either a 360° video or a regular flat one framed the way you want. Your original files are never
modified.

> **Status:** early (0.7.0), a personal project developed in spare time. It is used mostly with a
> ONE X2; see [Cameras](#cameras) for what has been tried. The interface is in English and
> Italian.

**[Read the manual](docs/README.md)**: installing, importing, watching, keyframes, speed changes, exporting, shortcuts and common
problems.

<p align="center">
  <a href="https://mirkolavalle.github.io/gyrex/"><img src="docs/site/images/gyrex-demo.webp" width="600" alt="Half a minute with Gyrex: a video is opened from the list, a part of it is marked, the view moves between keyframes, a motorbike is followed, and two vertical videos are exported"></a>
  <br><a href="https://youtu.be/6gdeKs7KmYw">Watch the full video on YouTube</a> (1:25)
</p>

## Features

![Gyrex showing a very wide, curved view of a dirt road from a 360° motorcycle video, with the video list, the color and stabilization panels, and the timeline with three keyframes](docs/site/images/gyrex.jpg)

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
- **Ready-made camera moves**: spiral dives from the little planet, take-offs, full turns, barrel rolls.
- **Follow subject**: draw a box around any subject and the view keeps it in the middle,
  adding the keyframes for you.
  <p>
    <img src="docs/site/images/follow-box.jpg" width="49%" alt="Drawing the box: the video is darkened except inside a blue box around a motorbike seen from behind, with the instructions below">
    <img src="docs/site/images/follow.jpg" width="49%" alt="Following: a dashed green box around the same motorbike further on, and a green line with diamonds growing under the timeline">
  </p>
- **Speed changes**: parts of a video from 0.25× to 16×, with a gradual start and end. Slow motion uses only the frames that
  were recorded, so it needs a video at 50 frames per second or more.
- **Color adjustments** for each video: saturation, contrast and shadows. The file is never modified.
- **Export** the whole video or only the ranges you mark, each in its own file or all joined into one:
  - 360° in 4K or as large as the original, with the metadata that players and YouTube need to recognize it;
  - flat in 16:9, 9:16, 4:5 or 1:1;
  - all the videos of the list in 360°, one after the other, if you want with a small copy of each;
  - H.264 or H.265, on the CPU (x264/x265) or on the GPU (VAAPI on Intel and AMD, NVENC on NVIDIA).
- **Import** from the camera over USB or from its microSD card, with thumbnails and a 360° preview;
  videos you already have are skipped.
- **A list of the videos you are working on**, from any folder, sorted as you like or arranged by hand, with an
  archive for the finished ones.
- **Two graphics cards** can work together: each video goes to the one that decodes it right.
- **Eight color themes** for the interface, seven dark and one light.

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
| **ONE X2** | 76 videos in 4K from a motorcycle, one short 5.7K clip | The camera Gyrex was born for: the only one used every day, and the only one whose import over USB has been tried. |
| **X3** | 2 clips, one recorded while moving | |
| **X4** | 1 clip, recorded while moving | |
| **X5** | 1 clip, recorded on a motorcycle | |
| **X6** | 4 clips, up to 60 fps, from a modified camera with both lenses facing the same way | The shape of the lenses is right, but the seam and the correction of vibrations need a regular video to be checked. Shows 10-bit in 8 bits, exports slowly, no Dolby Vision colors. |

Other modes of these cameras should work too: the lens calibration, the timing of the gyroscope and
the speed of the sensor are read from each file. Not tried at all: X4 Air, ONE X, ONE R, ONE RS.

Recordings split into two files (`_00_` and `_10_`) are treated as a single video: keep both in the
same folder. If you have a camera or a mode that is not in the table, reports are welcome.

## Install

The files are in the [latest release](https://github.com/mirkolavalle/gyrex/releases/latest), for
x86_64. Gyrex works on X11 and Wayland. It is used every day on X11; on Wayland it has been tried on GNOME
and labwc, where only dragging a file onto the window does not work.

Download the file for your system and, from the folder where you saved it, run its command.

**Ubuntu 24.04, Linux Mint 22**

```sh
sudo apt install ./gyrex_0.7.0-1+ubuntu24.04_amd64.deb
```

**Ubuntu 26.04**

```sh
sudo apt install ./gyrex_0.7.0-1+ubuntu26.04_amd64.deb
```

**Debian 13**

```sh
sudo apt install ./gyrex_0.7.0-1+deb13_amd64.deb
```

**Fedora 45**

Gyrex needs [RPM Fusion](https://rpmfusion.org), a well-known community repository with the software that
Fedora does not include, often because of patents. The FFmpeg in Fedora is one of those cases: it is a
reduced version, which cannot read H.265 on the processor, the format of the X4, X5, X6 and of the ONE X2
in 5.7K, and cannot export with x264 and x265. RPM Fusion has the missing part, and `dnf` adds it beside
Fedora's FFmpeg, without replacing it.

Enable its *free* repository, only once (skip this if you already have it):

```sh
sudo dnf install https://mirrors.rpmfusion.org/free/fedora/rpmfusion-free-release-$(rpm -E %fedora).noarch.rpm
```

Then install Gyrex:

```sh
sudo dnf install ./gyrex-0.7.0-1.fc45.x86_64.rpm
```

If `dnf` says `nothing provides libavcodec-freeworld`, RPM Fusion is not enabled yet: run the first command.

`apt` and `dnf` also install the libraries that Gyrex needs.

**Other distributions as recent as Ubuntu 24.04** (glibc 2.39 or newer): download the AppImage and run

```sh
chmod +x gyrex-0.7.0-x86_64.AppImage
./gyrex-0.7.0-x86_64.AppImage
```

FFmpeg is inside. The few libraries it takes from the system are already there on most desktops. If one
is missing, Gyrex does not start and the terminal names it, for example `error while loading shared
libraries: libasound.so.2` (ALSA, the sound library). This installs them all:

```sh
# Fedora
sudo dnf install alsa-lib libdrm libX11 libX11-xcb libxcb libwayland-client fontconfig freetype expat

# Arch Linux
sudo pacman -S --needed alsa-lib libdrm libx11 libxcb wayland fontconfig freetype2 expat

# Debian, Ubuntu
sudo apt install libasound2t64 libdrm2 libx11-6 libxcb1 libwayland-client0 libfontconfig1 libfreetype6 libexpat1
```

The [installation page of the manual](docs/installation.md) explains the rest: what each library is
for, the graphics drivers for Intel, AMD and NVIDIA, how to check that they work, and what to do if
something goes wrong.

## Building

Gyrex needs Rust, FFmpeg and ALSA. It builds on Ubuntu 24.04 and 26.04, Debian 13, Fedora 45 and Arch Linux;
on Ubuntu, with Rust from [rustup](https://rustup.rs):

```sh
sudo apt install git curl gcc pkg-config clang libavcodec-dev libavformat-dev libavutil-dev \
    libswscale-dev libswresample-dev libavfilter-dev libavdevice-dev libasound2-dev
git clone https://github.com/mirkolavalle/gyrex.git
cd gyrex
cargo run --release
```

The commands for the other distributions, and how to build a `.deb`, an `.rpm` or an AppImage, are in
[Building from source](docs/installation.md#building-from-source).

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
| <kbd>T</kbd> | Follow a subject, or stop following it |
| <kbd>I</kbd> <kbd>O</kbd> | Start / end of a range to export (of a speed change with <kbd>Shift</kbd>) |
| <kbd>Ctrl</kbd>+<kbd>O</kbd>, <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>O</kbd> | Open a video / a folder |
| <kbd>Ctrl</kbd>+<kbd>I</kbd> | Import |
| <kbd>Ctrl</kbd>+<kbd>E</kbd> | Export the video, or its ranges |

## Known limits

- Objects very close to the camera can still show a small ripple along the seam: the two lenses see
  them from different positions.
- The ranges of a video can be joined into one file, in order of time and with plain cuts; joining different videos,
  transitions and music are left to video editors.

## How it was made

Gyrex is developed with the help of AI: a person makes the decisions, and every version is tried on real
footage. Keep this in mind when judging how mature it is.

It is written from scratch in Rust, with [egui](https://github.com/emilk/egui),
[wgpu](https://wgpu.rs) and [FFmpeg](https://ffmpeg.org). The file format was worked out from
recorded files, public documentation and open source projects, without reverse engineering
Insta360's software.

## Contributors

Thanks to everyone who helps make Gyrex better:

- [Patrice Bringuier](https://github.com/pbringuier): steadier video with the X3 and X4
  ([#1](https://github.com/mirkolavalle/gyrex/pull/1)), exports that are no longer cut short by a read error
  ([#2](https://github.com/mirkolavalle/gyrex/pull/2)), the export of all the videos in 360°
  ([#4](https://github.com/mirkolavalle/gyrex/pull/4)) and its light copies
  ([#7](https://github.com/mirkolavalle/gyrex/pull/7)), and two fixes in the export and in the player
  ([#5](https://github.com/mirkolavalle/gyrex/issues/5), [#6](https://github.com/mirkolavalle/gyrex/issues/6)).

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
