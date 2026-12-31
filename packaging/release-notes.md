**New in 0.5.1**

Only fixes. Thanks again to @pbringuier, who found and fixed the first two!

- **Quitting during an export or a copy** now asks first, instead of stopping the work at once (#9).
- **Opening a video when the graphics card has no memory left** could close Gyrex. Now a message tells you, and Gyrex stays open (#8).
- When another graphics card, or the processor, has to decode a video, Gyrex now tells you whether the card is short of memory or does not decode that video correctly.
- **Camera unplugged during a copy**: the Import window now says that the copy stopped, and why.
- The error shown when a disk goes away now disappears once the video plays again.
- **When the system tells Gyrex to quit**, as when it shuts down, it now saves your last changes and removes the files it was still writing.

**Ubuntu 24.04, Linux Mint 22** (x86_64): download `gyrex_0.5.1-1+ubuntu24.04_amd64.deb` and, from the folder where you saved it, run

    sudo apt install ./gyrex_0.5.1-1+ubuntu24.04_amd64.deb

**Ubuntu 26.04** (x86_64): it has a package of its own

    sudo apt install ./gyrex_0.5.1-1+ubuntu26.04_amd64.deb

**Debian 13** (x86_64): it has a package of its own

    sudo apt install ./gyrex_0.5.1-1+deb13_amd64.deb

**Fedora 45** (x86_64): the first command enables the *free* repository of RPM Fusion, needed for the video formats of these cameras; skip it if you already have it

    sudo dnf install https://mirrors.rpmfusion.org/free/fedora/rpmfusion-free-release-$(rpm -E %fedora).noarch.rpm
    sudo dnf install ./gyrex-0.5.1-1.fc45.x86_64.rpm

**Other recent distributions** (x86_64, glibc 2.39 or newer): download the AppImage and run

    chmod +x gyrex-0.5.1-x86_64.AppImage
    ./gyrex-0.5.1-x86_64.AppImage

Works on X11 and Wayland; KDE Plasma on Wayland has not been tried yet. This is an early version: please report problems in Issues.

The AppImage includes FFmpeg, x264, x265 and other libraries, taken unmodified from the Ubuntu 24.04 packages. Their licenses are inside it, in `usr/share/doc`; their source code is available from Ubuntu, for example https://packages.ubuntu.com/source/noble/ffmpeg, https://packages.ubuntu.com/source/noble/x264 and https://packages.ubuntu.com/source/noble/x265.
