**New in 0.1.8**

- **Follow a subject**: draw a box around anything in the video, and the view follows it by itself. The result is ordinary keyframes, that you can correct one by one, colored by how sure Gyrex is. Press **T**, or **Follow subject** under the timeline. How it works, and where it can lose the subject, is in the [manual](https://github.com/mirkolavalle/gyrex/blob/main/docs/following.md).
- **NVIDIA cards**: the frames go from decoding to the screen without passing through the computer's memory. On the card tried, 8K videos of the X6 now play at their full 50 and 60 frames a second, instead of in slow motion.
- **Two graphics cards** now help each other: one plays while the other searches for the subject, or decodes what the first cannot. The 10K videos of the X6, which an NVIDIA card showed with stripes, are now right, although with that card chosen they lose some frames.
- Exporting the 10-bit videos of the X6 takes about a quarter less time (measured on Intel).
- When copying the frames from the graphics card takes too long, the video skips some instead of slowing down.
- If a graphics card stops answering while it decodes, Gyrex goes on without it after 5 seconds, instead of waiting forever. It also no longer crashes now and then when you close it with an NVIDIA card in use.

**Ubuntu 24.04, Linux Mint 22** (x86_64): download `gyrex_0.1.8-1_amd64.deb` and, from the folder where you saved it, run

    sudo apt install ./gyrex_0.1.8-1_amd64.deb

**Debian 13** (x86_64): it has a package of its own

    sudo apt install ./gyrex_0.1.8-1+deb13_amd64.deb

**Other recent distributions** (x86_64, glibc 2.39 or newer): download the AppImage and run

    chmod +x gyrex-0.1.8-x86_64.AppImage
    ./gyrex-0.1.8-x86_64.AppImage

Works on X11 and Wayland; KDE Plasma on Wayland has not been tried yet. This is an early version: please report problems in Issues.

The AppImage includes FFmpeg, x264, x265 and other libraries, taken unmodified from the Ubuntu 24.04 packages. Their licenses are inside it, in `usr/share/doc`; their source code is available from Ubuntu, for example https://packages.ubuntu.com/source/noble/ffmpeg, https://packages.ubuntu.com/source/noble/x264 and https://packages.ubuntu.com/source/noble/x265.
