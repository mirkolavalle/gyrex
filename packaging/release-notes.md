**New in 0.4.0**

Thanks to @pbringuier, who proposed the export of all the videos and wrote it!

- **Export all the videos of the list in 360°**, one after the other, with **Export → Export all the videos in 360…**: tick the ones you want, choose the options once, and leave it working. Videos already done are skipped, and if one fails the export goes on with the next (#3, #4).
- **360° videos as large as the original**: 5760×2880 from a 5.7K recording, 7680×3840 from an 8K one. 4K is still there, for smaller files. Videos below 4K are no longer enlarged.
- **Follow subject** holds on to the subject much better in the bends when the stabilization is **Locked**. Its box is now dashed, and stays in view while something hides the subject.

**Ubuntu 24.04, Linux Mint 22** (x86_64): download `gyrex_0.4.0-1_amd64.deb` and, from the folder where you saved it, run

    sudo apt install ./gyrex_0.4.0-1_amd64.deb

**Ubuntu 26.04** (x86_64): it has a package of its own

    sudo apt install ./gyrex_0.4.0-1+ubuntu26.04_amd64.deb

**Debian 13** (x86_64): it has a package of its own

    sudo apt install ./gyrex_0.4.0-1+deb13_amd64.deb

**Fedora 45** (x86_64): the first command enables the *free* repository of RPM Fusion, needed for the video formats of these cameras; skip it if you already have it

    sudo dnf install https://mirrors.rpmfusion.org/free/fedora/rpmfusion-free-release-$(rpm -E %fedora).noarch.rpm
    sudo dnf install ./gyrex-0.4.0-1.fc45.x86_64.rpm

**Other recent distributions** (x86_64, glibc 2.39 or newer): download the AppImage and run

    chmod +x gyrex-0.4.0-x86_64.AppImage
    ./gyrex-0.4.0-x86_64.AppImage

Works on X11 and Wayland; KDE Plasma on Wayland has not been tried yet. This is an early version: please report problems in Issues.

The AppImage includes FFmpeg, x264, x265 and other libraries, taken unmodified from the Ubuntu 24.04 packages. Their licenses are inside it, in `usr/share/doc`; their source code is available from Ubuntu, for example https://packages.ubuntu.com/source/noble/ffmpeg, https://packages.ubuntu.com/source/noble/x264 and https://packages.ubuntu.com/source/noble/x265.
