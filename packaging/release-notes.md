**New in 0.1.10**

- **Help menu**: **About Gyrex…** shows which version you are using, with links to the site, the manual, the source code and the page to report a problem.

**New in 0.1.9**, published on the same day

- **The video list is now yours to arrange**: opening or dragging videos and folders adds them to the list, instead of replacing it. Sort it by name, recording date, length or size, or drag the rows into the order you want. Finished videos can go to an **archive** at the bottom. Removing a video from the list never touches the file. The list no longer follows a folder by itself: open the folder again to add new videos.
- **Find the file…**: if you moved or renamed a video, right-click its gray row and point to it: its keyframes and colors come back.
- **Graphics cards are checked, not assumed**: the first frame of each kind of video is compared with the one decoded by the processor. If a card gets it wrong, Gyrex uses the other card, or the processor, and tells you on the video. When copying the frames takes too long, the player shows a smaller picture, only as small as needed; exports keep the full size. On the computer tried, with the NVIDIA card chosen, the 10K videos of the X6 now play at their full 30 frames a second.
- **Follow subject** searches faster, so the video stops to wait less often, and says so when it does.
- **Add keyframe** is now also a button, next to **Follow subject**. The timeline is at the bottom of the window, with the time and the buttons above it.
- **A new theme, Slate**, used from the first start on new installations. Clearer lines between the panels, and a light keyframe lane in the Light theme.
- If the graphics card stops answering during a **Fast** export, the export now stops with a message after 5 seconds, instead of waiting forever.
- In a small window, the information on the video no longer runs over the name of the camera.

**Ubuntu 24.04, Linux Mint 22** (x86_64): download `gyrex_0.1.10-1_amd64.deb` and, from the folder where you saved it, run

    sudo apt install ./gyrex_0.1.10-1_amd64.deb

**Debian 13** (x86_64): it has a package of its own

    sudo apt install ./gyrex_0.1.10-1+deb13_amd64.deb

**Other recent distributions** (x86_64, glibc 2.39 or newer): download the AppImage and run

    chmod +x gyrex-0.1.10-x86_64.AppImage
    ./gyrex-0.1.10-x86_64.AppImage

Works on X11 and Wayland; KDE Plasma on Wayland has not been tried yet. This is an early version: please report problems in Issues.

The AppImage includes FFmpeg, x264, x265 and other libraries, taken unmodified from the Ubuntu 24.04 packages. Their licenses are inside it, in `usr/share/doc`; their source code is available from Ubuntu, for example https://packages.ubuntu.com/source/noble/ffmpeg, https://packages.ubuntu.com/source/noble/x264 and https://packages.ubuntu.com/source/noble/x265.
