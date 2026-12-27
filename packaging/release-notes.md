**New in 0.2.0**

- **Faster exports**, with every camera tried: at the **Fast** speed the frames now stay on the graphics card, instead of being copied to the computer's memory and back. On the computer tried (Intel graphics, 360° video, short ranges) the frames per second went from 60 to 70 with the ONE X2 in 4K, from 25 to 45 with the X5, and from 22 to 51 with the X6 in 8K.
- **If the graphics card cannot cope**, the export goes on in a slower way instead of stopping: through the computer's memory, with the other card if there is one, or with the processor. The Export window tells you when it may take longer, and why. If there is really not enough memory, a message says what to do.
- **The player leaves the graphics card to the export**, and then goes on from the same frame. During an export the timeline does not move the video.
- **The same video is not listed twice**: if you add a copy from another folder, the list keeps the row that is already there and tells you.

**Ubuntu 24.04, Linux Mint 22** (x86_64): download `gyrex_0.2.0-1_amd64.deb` and, from the folder where you saved it, run

    sudo apt install ./gyrex_0.2.0-1_amd64.deb

**Ubuntu 26.04** (x86_64): it has a package of its own

    sudo apt install ./gyrex_0.2.0-1+ubuntu26.04_amd64.deb

**Debian 13** (x86_64): it has a package of its own

    sudo apt install ./gyrex_0.2.0-1+deb13_amd64.deb

**Fedora 45** (x86_64): the first command enables the *free* repository of RPM Fusion, needed for the video formats of these cameras; skip it if you already have it

    sudo dnf install https://mirrors.rpmfusion.org/free/fedora/rpmfusion-free-release-$(rpm -E %fedora).noarch.rpm
    sudo dnf install ./gyrex-0.2.0-1.fc45.x86_64.rpm

**Other recent distributions** (x86_64, glibc 2.39 or newer): download the AppImage and run

    chmod +x gyrex-0.2.0-x86_64.AppImage
    ./gyrex-0.2.0-x86_64.AppImage

Works on X11 and Wayland; KDE Plasma on Wayland has not been tried yet. This is an early version: please report problems in Issues.

The AppImage includes FFmpeg, x264, x265 and other libraries, taken unmodified from the Ubuntu 24.04 packages. Their licenses are inside it, in `usr/share/doc`; their source code is available from Ubuntu, for example https://packages.ubuntu.com/source/noble/ffmpeg, https://packages.ubuntu.com/source/noble/x264 and https://packages.ubuntu.com/source/noble/x265.
