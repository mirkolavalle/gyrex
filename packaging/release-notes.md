**New in 0.6.0**

- **Ready-made camera moves**: dive in a spiral from the little planet to the road, take off again, leap, turn all the way round, roll… Ten moves in **Framing → Camera moves**, or with a right click on the timeline. They become normal keyframes: drag the last one to make the move slower or faster, change them one by one, or remove the whole move.
- **Copy and paste keyframes**: one with Ctrl+C and Ctrl+V, or all of them from the Framing menu, also into another video. Delete removes the keyframe you are on.
- **Choose where a 360 video looks when it opens**: drag the preview in the Export window.
- **One entry to export a video**: Export → Export video… (Ctrl+E) takes the ranges you marked or, without any, the whole video; you can still change it in the window.
- **See the curves**: the menu of the curves shows a drawing of each movement, and resting the pointer on a keyframe shows its curve and how long it takes to reach the next one.
- **A progress bar under the video**, with Play and two buttons to go back or forward 5 seconds, and **a ruler with the times** on the timeline.
- **A new look**: clearer buttons, menus, drop-down menus and check boxes, a lighter Light theme, a new yellow and black one (Amber), and the keyboard shortcuts written in every menu.

**Ubuntu 24.04, Linux Mint 22** (x86_64): download `gyrex_0.6.0-1+ubuntu24.04_amd64.deb` and, from the folder where you saved it, run

    sudo apt install ./gyrex_0.6.0-1+ubuntu24.04_amd64.deb

**Ubuntu 26.04** (x86_64): it has a package of its own

    sudo apt install ./gyrex_0.6.0-1+ubuntu26.04_amd64.deb

**Debian 13** (x86_64): it has a package of its own

    sudo apt install ./gyrex_0.6.0-1+deb13_amd64.deb

**Fedora 45** (x86_64): the first command enables the *free* repository of RPM Fusion, needed for the video formats of these cameras; skip it if you already have it

    sudo dnf install https://mirrors.rpmfusion.org/free/fedora/rpmfusion-free-release-$(rpm -E %fedora).noarch.rpm
    sudo dnf install ./gyrex-0.6.0-1.fc45.x86_64.rpm

**Other recent distributions** (x86_64, glibc 2.39 or newer): download the AppImage and run

    chmod +x gyrex-0.6.0-x86_64.AppImage
    ./gyrex-0.6.0-x86_64.AppImage

Works on X11 and Wayland; KDE Plasma on Wayland has not been tried yet. This is an early version: please report problems in Issues.

The AppImage includes FFmpeg, x264, x265 and other libraries, taken unmodified from the Ubuntu 24.04 packages. Their licenses are inside it, in `usr/share/doc`; their source code is available from Ubuntu, for example https://packages.ubuntu.com/source/noble/ffmpeg, https://packages.ubuntu.com/source/noble/x264 and https://packages.ubuntu.com/source/noble/x265.
