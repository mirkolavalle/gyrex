**New in 0.5.0**

Thanks to @pbringuier, who wrote the light copies, and found and fixed the two problems below!

- **Also a light copy (1920×960)** when you export all the videos in 360°: beside each video a small `NAME_360_light.mp4`, to look through the videos and choose the shots. Each video is decoded and stitched only once for both files (#7).
- **Changing the size of the window during an export** could close Gyrex. Now the export goes on (#5).
- **Opening a video no longer lets out a bit of its sound** before you press Play (#6).
- The package for Ubuntu 24.04 now has the system in its name, like the others.

**Ubuntu 24.04, Linux Mint 22** (x86_64): download `gyrex_0.5.0-1+ubuntu24.04_amd64.deb` and, from the folder where you saved it, run

    sudo apt install ./gyrex_0.5.0-1+ubuntu24.04_amd64.deb

**Ubuntu 26.04** (x86_64): it has a package of its own

    sudo apt install ./gyrex_0.5.0-1+ubuntu26.04_amd64.deb

**Debian 13** (x86_64): it has a package of its own

    sudo apt install ./gyrex_0.5.0-1+deb13_amd64.deb

**Fedora 45** (x86_64): the first command enables the *free* repository of RPM Fusion, needed for the video formats of these cameras; skip it if you already have it

    sudo dnf install https://mirrors.rpmfusion.org/free/fedora/rpmfusion-free-release-$(rpm -E %fedora).noarch.rpm
    sudo dnf install ./gyrex-0.5.0-1.fc45.x86_64.rpm

**Other recent distributions** (x86_64, glibc 2.39 or newer): download the AppImage and run

    chmod +x gyrex-0.5.0-x86_64.AppImage
    ./gyrex-0.5.0-x86_64.AppImage

Works on X11 and Wayland; KDE Plasma on Wayland has not been tried yet. This is an early version: please report problems in Issues.

The AppImage includes FFmpeg, x264, x265 and other libraries, taken unmodified from the Ubuntu 24.04 packages. Their licenses are inside it, in `usr/share/doc`; their source code is available from Ubuntu, for example https://packages.ubuntu.com/source/noble/ffmpeg, https://packages.ubuntu.com/source/noble/x264 and https://packages.ubuntu.com/source/noble/x265.
