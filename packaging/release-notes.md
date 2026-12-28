**New in 0.3.1**

Thanks to @pbringuier, who found and fixed the first two!

- **Exports are no longer cut short when the disk stops answering**: a video that could not be read to the end was saved as complete. Now the export goes on if the fault passes, or stops with an error (#2).
- **Steadier video with the X3 and X4**, most of all in long clips: the stabilization uses the exact time of every gyroscope sample (#1).
- **The last frame of an exported video is always shown**: some players left it out.
- **The sound of the player comes back by itself** after a read error, or a warning says that it stopped.

**Ubuntu 24.04, Linux Mint 22** (x86_64): download `gyrex_0.3.1-1_amd64.deb` and, from the folder where you saved it, run

    sudo apt install ./gyrex_0.3.1-1_amd64.deb

**Ubuntu 26.04** (x86_64): it has a package of its own

    sudo apt install ./gyrex_0.3.1-1+ubuntu26.04_amd64.deb

**Debian 13** (x86_64): it has a package of its own

    sudo apt install ./gyrex_0.3.1-1+deb13_amd64.deb

**Fedora 45** (x86_64): the first command enables the *free* repository of RPM Fusion, needed for the video formats of these cameras; skip it if you already have it

    sudo dnf install https://mirrors.rpmfusion.org/free/fedora/rpmfusion-free-release-$(rpm -E %fedora).noarch.rpm
    sudo dnf install ./gyrex-0.3.1-1.fc45.x86_64.rpm

**Other recent distributions** (x86_64, glibc 2.39 or newer): download the AppImage and run

    chmod +x gyrex-0.3.1-x86_64.AppImage
    ./gyrex-0.3.1-x86_64.AppImage

Works on X11 and Wayland; KDE Plasma on Wayland has not been tried yet. This is an early version: please report problems in Issues.

The AppImage includes FFmpeg, x264, x265 and other libraries, taken unmodified from the Ubuntu 24.04 packages. Their licenses are inside it, in `usr/share/doc`; their source code is available from Ubuntu, for example https://packages.ubuntu.com/source/noble/ffmpeg, https://packages.ubuntu.com/source/noble/x264 and https://packages.ubuntu.com/source/noble/x265.
