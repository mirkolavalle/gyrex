**New in 0.3.0**

- **Several ranges for each video**: mark as many parts as you want with I and O. Inside a range the two keys move its start or its end, outside they mark a new one; the others never change, and ranges never overlap.
- **Export only the parts you want**: the Export window lists the ranges, each with a tick. You get a file for each, to arrange in a video editor, or all of them **joined into one file**, in order of time, in 360° too.
- **The ranges are remembered** for each video, like the keyframes. Before, they were lost when you opened another video or closed Gyrex.
- **Follow subject goes on to the end of the video**, or until you stop it, even beyond a marked range.
- **If the graphics card stops answering while it draws an export**, Gyrex stops the export after 5 seconds with a message, instead of waiting forever.

**Ubuntu 24.04, Linux Mint 22** (x86_64): download `gyrex_0.3.0-1_amd64.deb` and, from the folder where you saved it, run

    sudo apt install ./gyrex_0.3.0-1_amd64.deb

**Ubuntu 26.04** (x86_64): it has a package of its own

    sudo apt install ./gyrex_0.3.0-1+ubuntu26.04_amd64.deb

**Debian 13** (x86_64): it has a package of its own

    sudo apt install ./gyrex_0.3.0-1+deb13_amd64.deb

**Fedora 45** (x86_64): the first command enables the *free* repository of RPM Fusion, needed for the video formats of these cameras; skip it if you already have it

    sudo dnf install https://mirrors.rpmfusion.org/free/fedora/rpmfusion-free-release-$(rpm -E %fedora).noarch.rpm
    sudo dnf install ./gyrex-0.3.0-1.fc45.x86_64.rpm

**Other recent distributions** (x86_64, glibc 2.39 or newer): download the AppImage and run

    chmod +x gyrex-0.3.0-x86_64.AppImage
    ./gyrex-0.3.0-x86_64.AppImage

Works on X11 and Wayland; KDE Plasma on Wayland has not been tried yet. This is an early version: please report problems in Issues.

The AppImage includes FFmpeg, x264, x265 and other libraries, taken unmodified from the Ubuntu 24.04 packages. Their licenses are inside it, in `usr/share/doc`; their source code is available from Ubuntu, for example https://packages.ubuntu.com/source/noble/ffmpeg, https://packages.ubuntu.com/source/noble/x264 and https://packages.ubuntu.com/source/noble/x265.
