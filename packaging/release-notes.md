**New in 0.1.7**

- **Wayland**: tried on GNOME and labwc. On GNOME the window now has a proper title bar, which follows the theme; on labwc it no longer stays small when it opens. Dragging a file onto the window works only on X11: on Wayland use **File → Open video…**.
- The timeline is as wide as the window, and is already in place before you choose a video.
- With the X3 and X4, the timeline and the preview while you drag are much faster if the camera's small copies (`LRV_….lrv`) are next to the videos. **Import** now copies them too.
- The Settings panel no longer covers the corner of the Export and Import windows, with the button to close them.
- The small camera pictures at the bottom right are easier to see.
- New pictures in the [manual](https://github.com/mirkolavalle/gyrex/blob/main/docs/README.md) and on the [web page](https://mirkolavalle.github.io/gyrex/): click one to enlarge it.

**Ubuntu 24.04, Linux Mint 22** (x86_64): download `gyrex_0.1.7-1_amd64.deb` and, from the folder where you saved it, run

    sudo apt install ./gyrex_0.1.7-1_amd64.deb

**Debian 13** (x86_64): it has a package of its own

    sudo apt install ./gyrex_0.1.7-1+deb13_amd64.deb

**Other recent distributions** (x86_64, glibc 2.39 or newer): download the AppImage and run

    chmod +x gyrex-0.1.7-x86_64.AppImage
    ./gyrex-0.1.7-x86_64.AppImage

Works on X11 and Wayland; KDE Plasma on Wayland has not been tried yet. This is an early version: please report problems in Issues.

The AppImage includes FFmpeg, x264, x265 and other libraries, taken unmodified from the Ubuntu 24.04 packages. Their licenses are inside it, in `usr/share/doc`; their source code is available from Ubuntu, for example https://packages.ubuntu.com/source/noble/ffmpeg, https://packages.ubuntu.com/source/noble/x264 and https://packages.ubuntu.com/source/noble/x265.
