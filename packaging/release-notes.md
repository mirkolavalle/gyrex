**New in 0.4.1**

- **New icon**, also on the start screen.
- **The camera's small copies (`LRV_…`) no longer end up in the list.** Choosing one by itself added it as if it were another video, so the same recording showed up twice, once in low resolution. Now Gyrex opens the original video beside it, and corrects the lists saved before.
- **Export**: no more "already exists" warning about the files that were just exported.

**Ubuntu 24.04, Linux Mint 22** (x86_64): download `gyrex_0.4.1-1_amd64.deb` and, from the folder where you saved it, run

    sudo apt install ./gyrex_0.4.1-1_amd64.deb

**Ubuntu 26.04** (x86_64): it has a package of its own

    sudo apt install ./gyrex_0.4.1-1+ubuntu26.04_amd64.deb

**Debian 13** (x86_64): it has a package of its own

    sudo apt install ./gyrex_0.4.1-1+deb13_amd64.deb

**Fedora 45** (x86_64): the first command enables the *free* repository of RPM Fusion, needed for the video formats of these cameras; skip it if you already have it

    sudo dnf install https://mirrors.rpmfusion.org/free/fedora/rpmfusion-free-release-$(rpm -E %fedora).noarch.rpm
    sudo dnf install ./gyrex-0.4.1-1.fc45.x86_64.rpm

**Other recent distributions** (x86_64, glibc 2.39 or newer): download the AppImage and run

    chmod +x gyrex-0.4.1-x86_64.AppImage
    ./gyrex-0.4.1-x86_64.AppImage

Works on X11 and Wayland; KDE Plasma on Wayland has not been tried yet. This is an early version: please report problems in Issues.

The AppImage includes FFmpeg, x264, x265 and other libraries, taken unmodified from the Ubuntu 24.04 packages. Their licenses are inside it, in `usr/share/doc`; their source code is available from Ubuntu, for example https://packages.ubuntu.com/source/noble/ffmpeg, https://packages.ubuntu.com/source/noble/x264 and https://packages.ubuntu.com/source/noble/x265.
