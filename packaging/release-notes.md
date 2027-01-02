**New in 0.7.0**

- **Speed changes**: make parts of a video faster, up to 16×, or slower, down to 0.25×. Mark them with Shift+I and Shift+O, or with a right click on the timeline, then click the block to choose the speed. You see them while playing and in the exported video, in 360° or flat; the sound is silent there. Slow motion needs a video at 50 frames per second or more, because Gyrex uses only the frames that were recorded.
- **Gradual start and end**: the speed goes up and down little by little instead of jumping. You can turn it off for each change.
- **Video info**: frames per second, encoding, audio, size, camera and more. Click the ⓘ on a video of the list, or right-click it. The frames per second are also in the strip under the picture.
- **Export asks before replacing a file** that is already there. The suggested name now always follows the format, also after choosing another folder, and the result of the last export goes away when you change a setting.
- **Open the folder** is now there after every export, useful to open a 360° video with another player.
- **Light theme**: light gray instead of black around the video and in the empty timeline. Small touches to the colors of the Amber theme.

**Ubuntu 24.04, Linux Mint 22** (x86_64): download `gyrex_0.7.0-1+ubuntu24.04_amd64.deb` and, from the folder where you saved it, run

    sudo apt install ./gyrex_0.7.0-1+ubuntu24.04_amd64.deb

**Ubuntu 26.04** (x86_64): it has a package of its own

    sudo apt install ./gyrex_0.7.0-1+ubuntu26.04_amd64.deb

**Debian 13** (x86_64): it has a package of its own

    sudo apt install ./gyrex_0.7.0-1+deb13_amd64.deb

**Fedora 45** (x86_64): the first command enables the *free* repository of RPM Fusion, needed for the video formats of these cameras; skip it if you already have it

    sudo dnf install https://mirrors.rpmfusion.org/free/fedora/rpmfusion-free-release-$(rpm -E %fedora).noarch.rpm
    sudo dnf install ./gyrex-0.7.0-1.fc45.x86_64.rpm

**Other recent distributions** (x86_64, glibc 2.39 or newer): download the AppImage and run

    chmod +x gyrex-0.7.0-x86_64.AppImage
    ./gyrex-0.7.0-x86_64.AppImage

Works on X11 and Wayland; KDE Plasma on Wayland has not been tried yet. This is an early version: please report problems in Issues.

The AppImage includes FFmpeg, x264, x265 and other libraries, taken unmodified from the Ubuntu 24.04 packages. Their licenses are inside it, in `usr/share/doc`; their source code is available from Ubuntu, for example https://packages.ubuntu.com/source/noble/ffmpeg, https://packages.ubuntu.com/source/noble/x264 and https://packages.ubuntu.com/source/noble/x265.
