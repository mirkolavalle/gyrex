# Common problems

[Manual](README.md) · previous: [Settings](settings.md)

- [Starting Gyrex](#starting-gyrex)
- [Finding and opening videos](#finding-and-opening-videos)
- [Playing](#playing)
- [The picture](#the-picture)
- [Keyframes and settings](#keyframes-and-settings)
- [Installing, importing, exporting](#installing-importing-exporting)
- [Reading the messages](#reading-the-messages)
- [Reporting a problem](#reporting-a-problem)

Gyrex never changes your original videos: whatever you see here, they are safe.

## Starting Gyrex

- **Nothing happens, or the window closes at once.** Start it [from a terminal](#reading-the-messages) and read the
  last lines. The most common cause is a missing [graphics driver](installation.md#graphics-drivers).
- **The window opens, but everything is very slow, even without a video.** The processor is probably drawing in place
  of the graphics card. See [Checking that they work](installation.md#checking-that-they-work).
- **It worked, and stopped after you chose another graphics card.** Gyrex should go back to the automatic choice by
  itself. If it does not, close it and delete `~/.config/gyrex/settings.json`: you lose the settings, not the
  keyframes.
- **You use Wayland.** Dragging a file or a folder onto the window does nothing there: use **File → Open video…** or
  **Open folder…**, or double-click the file. The rest works the same on the desktops tried so far, GNOME and labwc. If
  something is wrong on yours, try an X11 session if your desktop offers one, and please
  [report it](#reporting-a-problem).

## Finding and opening videos

- **A video is not in the list.** Adding a folder adds the `.insv` files in it, not those in its subfolders. Files
  that start with `LRV_` are the camera's small copies: they never have a row of their own, Gyrex only uses them to be
  quicker. Files that arrived in the folder
  later are not added by themselves: add it again. An archived video stays in the
  [archive](watching.md#the-video-list), at the bottom of the panel.
- **A video is gray, with "file not found".** It was moved, renamed or deleted, or its disk is not connected. See
  [The video list](watching.md#the-video-list).
- **There are two files for one recording, but a single row.** It is right: the X3, and the ONE X2 in 5.7K, write one
  file per lens, `_00_` and `_10_`. Keep them together, with their original names. If one is missing, or was renamed,
  the picture comes out wrong.
- **`.mp4` files do not appear.** Gyrex opens the originals of the camera. For a video that has already been exported
  use any player.
- **"could not open the file", or "no video stream in the file".** The file is incomplete or damaged, often because a
  copy was interrupted. Compare its size with the one on the camera and import it again.

## Playing

- **The video stays on "Preparing the video…".** For up to three seconds Gyrex prepares the first thumbnails, so that
  they do not disturb playback. Press Play to start at once.
- **It is not smooth.** The strip at the bottom of the view says "dropped" with a number when the computer cannot keep up.
  - Check that the graphics card [decodes the video](installation.md#checking-that-they-work). Without it, 5.7K and 8K
    are too much for most processors.
  - Copy the video to the computer's disk: a memory card or the camera's cable may be too slow.
  - Close other programs that use the graphics card, such as games or video editors.
  - With two graphics cards, try the other one in the [settings](settings.md#graphics-card).
  - 8K at 50 or 60 frames per second is heavy for a laptop's integrated graphics: some dropped frames are normal. The
    export is not affected.
- **A notice says that a card does not decode the video well.** Gyrex compares the first image with the one the
  processor gets, and leaves a card that damages it, or gives an error, for another one or for the processor. A newer
  driver may solve it.
- **A notice says that a card has little free memory.** The video plays, but another card or the processor decodes it.
  Close the other programs that use that card, then open the video again.
- **A notice says that the image is reduced.** The frames have to be copied through the computer's memory, and at full
  size they would not arrive in time. Only the player shows them smaller: exports keep the full resolution. If the
  notice names another card, choose it in the [settings](settings.md#graphics-card) to see the video in full.
- **It stops for a moment, then goes on.** The graphics driver interrupted the decoding and Gyrex started it again.
  It has been seen now and then with 8K videos on Intel graphics.
- **"the video could not be read any further".** Starting again did not help. Press Play to try from there; if it
  always stops at the same point, the file is probably damaged there.
- **"no audio".** Hold the mouse over the warning to read why. Usually no output device is available: check the sound
  settings of the desktop, then open the video again. If it says that the sound could not be read any further, jump to
  another point of the video to try again. If there is no warning, look at the volume and at mute (<kbd>M</kbd>).

## The picture

- **The horizon is tilted, or the view turns with the camera.** Check that
  [stabilization](watching.md#stabilization) is on **Horizon** or **Locked**. If it is, press <kbd>0</kbd>: the view
  itself may have been tilted with <kbd>Q</kbd>, <kbd>E</kbd> or <kbd>Shift</kbd> + drag.
- **"no gyroscope data".** That file does not contain the movements of the camera, or Gyrex cannot read them. It
  happens with files that were edited or converted by other programs: use the original.
- **The horizon is right at first and wrong later on.** On rare occasions the camera loses some seconds of gyroscope
  data or of video while recording. From there on the two may no longer match, and there is no remedy yet.
- **Close objects are broken or doubled on the seam.** Two lenses a few centimeters apart cannot agree on them. See
  [The seam](watching.md#the-seam).
- **Even distant objects do not match on the seam.** This should not happen. If the strip on the video says
  **default calibration** next to the camera's name, Gyrex could not read the shape of the lenses from the file. A
  lens guard changes what the lens sees and may have the same effect. Otherwise please
  [report it](#reporting-a-problem).
- **The colors look dull.** The camera may have recorded in a flat profile, made to be corrected later. Try
  **View → Color adjustments…**.
- **The colors are wrong in a video recorded in HDR or Dolby Vision.** Gyrex does not support these formats yet.

## Keyframes and settings

- **The keyframes are gone.** They belong to the name and size of the file: if you renamed it, right click its gray
  row in the list → **Find the file…**, or give it back its old name. On another computer, copy the
  [folder that holds them](settings.md#where-gyrex-keeps-its-files) too.
- **The view does not stay where you put it.** The video has keyframes, and they guide the view as soon as you press
  Play. Press <kbd>F</kbd> to save your framing as a keyframe, or remove the keyframes to move freely. See
  [Keyframes](keyframes.md#your-first-movement).
- **The view follows the wrong thing, or loses the subject.** Go back to just before that point, press <kbd>T</kbd> and
  choose the subject again: what comes before stays. See [If it loses the subject](following.md#if-it-loses-the-subject).
- **While following a subject the video stops by itself.** It waits for the search, which has to stay ahead, and then
  goes on. It happens more with 8K videos at 50 or 60 frames per second.
- **A followed subject is no longer in the middle.** The stabilization was probably changed afterwards: put it back as it
  was, or follow the subject again.
- **A key does nothing.** A field may be waiting for text: click an empty area of the window.

## Installing, importing, exporting

These pages have their own list:

- [the `.deb` packages](installation.md#if-something-goes-wrong),
  [the `.rpm` package](installation.md#fedora-the-rpm-package) and
  [the AppImage](installation.md#if-something-goes-wrong-1);
- [importing from the camera](importing.md#if-something-goes-wrong);
- [exporting](exporting.md#if-something-goes-wrong).

## Reading the messages

Gyrex writes more details to the terminal than it shows in the window. Close it, then start it from there:

```sh
gyrex
```

or, with the AppImage, from the folder where it is:

```sh
./gyrex-0.6.0-x86_64.AppImage
```

Some messages are harmless. These are the useful ones:

| Message | What it means |
|---|---|
| `hardware decoding not available` | the graphics card cannot decode this video, and the processor does it |
| `hardware decoding failed` | the card could not decode this video: the other card, if there is one, or the processor took over |
| `a graphics card damages the … images` | its images differ from the right ones, and it is not used for videos of this kind until Gyrex is closed |
| `frames through memory` | the card decodes, but its frames take a longer way to the screen: slower, not wrong |
| `little memory left for the graphics card` | thumbnails, previews and the search for a subject are left to the other card, if there is one, or to the processor, to keep playback safe |
| `the graphics card does not answer` | its driver is stuck: after 5 seconds the other card, or the processor, goes on in its place. An export at the “Fast” speed stops with a message instead: choose “Slow”, or restart Gyrex. If it happens often, restart the computer and update the driver |
| `decoding starts again at …` | the decoding was interrupted and started again |

## Reporting a problem

Look among the [Issues](https://github.com/mirkolavalle/gyrex/issues) to see whether it is already known; if not, open
a new one. It helps to write:

- the version of Gyrex: **Help → About Gyrex…** shows it;
- your distribution, whether the desktop uses X11 or Wayland (`echo $XDG_SESSION_TYPE`), and the graphics card;
- the camera, with the resolution and frame rate of the video;
- what you did, what you expected and what happened, with a picture if it can be seen;
- the messages in the terminal.

**Before you share a video or a picture**, remember that an `.insv` file contains the serial number of the camera, which
is also shown in **View → Camera info…**, and that a 360° video shows everything around you: faces, license plates,
places. A few seconds recorded on purpose are usually enough.
