# Watching

[Manual](README.md) · previous: [Importing from the camera](importing.md) · next: [Keyframes](keyframes.md)

- [Opening videos](#opening-videos)
- [The window](#the-window)
- [Playing](#playing)
- [Looking around](#looking-around)
- [Little planet and tunnel](#little-planet-and-tunnel)
- [The shape of the view](#the-shape-of-the-view)
- [Stabilization](#stabilization)
- [Rolling shutter correction](#rolling-shutter-correction)
- [The seam](#the-seam)
- [Colors](#colors)
- [Camera info](#camera-info)

Everything on this page changes only how the video is shown. The original file is never modified.

## Opening videos

- **File → Open video…** (<kbd>Ctrl</kbd>+<kbd>O</kbd>) opens an `.insv` file.
- **File → Open folder…** (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>O</kbd>) lists all the videos of a folder.
- You can also drag a file or a folder onto the window (on X11 desktops; not on Wayland).

A video split into two files (`_00_` and `_10_`) opens as one, from either file, as long as both are in the
same folder.

A video that has just been opened waits up to three seconds, with the notice "Preparing the video…", while
its first images are read. Press <kbd>Space</kbd> to start it at once.

## The window

![The Gyrex window: the video list on the left, the view with the color and settings panels, and the timeline below](site/images/gyrex.jpg)

- **On the left**, the videos of the folder, with date, duration and size. Click one to open it, or use
  <kbd>N</kbd> and <kbd>P</kbd> for the next and the previous. The list follows the folder: files that you
  add, rename or remove are updated after a few seconds.
- **In the middle**, the view. The strip at its bottom shows the file, its resolution, where you are
  looking and the camera.
- **At the top right of the view**, a small [settings panel](#the-settings-panel). The × closes it; **View →
  Settings panel** brings it back.
- **At the bottom**, Play, the timeline and the volume.

### The settings panel

![The settings panel: stabilization, rolling shutter correction, aspect ratio, dynamic seam](site/images/panel.png)

It holds the choices you change most often while watching. The letter in brackets is the key that does the same.
Each one is explained below: [stabilization](#stabilization),
[rolling shutter correction](#rolling-shutter-correction), [aspect ratio](#the-shape-of-the-view) and
[dynamic seam](#the-seam).

## Playing

| To | Do this |
|---|---|
| Play or pause | <kbd>Space</kbd>, or the button |
| Go to a point | click the timeline |
| Search for a point | drag along the timeline: the images change as you move |
| Go back or forward 5 seconds | <kbd>←</kbd> <kbd>→</kbd> (30 seconds with <kbd>Shift</kbd>) |
| Mute | <kbd>M</kbd> |

While you drag, the picture may be less sharp than usual; it becomes sharp again when you let go.

**To see a part of the timeline in detail**, hold <kbd>Ctrl</kbd> and turn the wheel over it, or use the
magnifying glasses below. Then the wheel alone moves along the video. The thin bar above the timeline shows
which part you are seeing: click or drag it to move, double-click it to go back to the whole video.

If the strip says "dropped" followed by a number, the computer could not keep up and skipped that many
frames. This only affects what you see: an export always contains every frame. See
[Graphics drivers](installation.md#graphics-drivers).

## Looking around

| To | Mouse | Keyboard |
|---|---|---|
| Turn and look up or down | drag | <kbd>A</kbd> <kbd>D</kbd> and <kbd>W</kbd> <kbd>S</kbd>, 5° at a time (15° with <kbd>Shift</kbd>) |
| Zoom | wheel, or the slider on the right edge | <kbd>+</kbd> <kbd>-</kbd> |
| Zoom finely | the same, holding <kbd>Shift</kbd>; or the + and − at the ends of the slider, 1° each | |
| Tilt the picture (roll) | <kbd>Shift</kbd> + drag left or right | <kbd>Q</kbd> <kbd>E</kbd>, 1° at a time (5° with <kbd>Shift</kbd>) |
| Go back to the start | **View → Reset view** | <kbd>0</kbd> |

The strip shows the result as four angles:

- **yaw**: left or right; 0° is straight ahead of the front lens;
- **pitch**: up (positive) or down (negative);
- **roll**: how much the picture is tilted;
- **fov**: how wide the view is; a small number is a close zoom.

If the video has [keyframes](keyframes.md), they move the view while it plays. You can still look around:
the strip then says "free view", and Play goes back to the keyframes.

## Little planet and tunnel

Up to 110° the view is a normal one, with straight lines. Zooming out further, the picture bends more and
more, until the whole scene fits in it:

- **looking down**, the ground becomes a small planet with the sky all around: **View → Little planet**;
- **looking up**, the scene becomes a tunnel around the sky: **View → Tunnel**.

![The same moment as a little planet, on the left, and as a tunnel, on the right](site/images/planet-tunnel.jpg)

The two menu entries go straight there; from then on drag and zoom as usual. <kbd>0</kbd> goes back to the
normal view.

## The shape of the view

**Aspect ratio**, in the settings panel or the View menu, shows the video in the shape you want to export:

| Shape | Typical use |
|---|---|
| Free | fills the window |
| 16:9 | YouTube, television |
| 9:16 | Reels, Stories, Shorts, TikTok |
| 4:5 | Instagram feed |
| 1:1 | square |

With a shape other than Free, what you see inside it is exactly what a flat export contains. The Export
window then opens with the same shape.

## Stabilization

A 360° camera records everything as it moves, tilts and shakes. Gyrex uses the movements measured by the
camera's gyroscope to keep the picture steady. Choose how in the settings panel, or press <kbd>G</kbd> to go
from one to the next:

| Mode | What it does | Good for |
|---|---|---|
| **Off** | the video as it was recorded | comparing |
| **Horizon** | keeps the horizon level and smooths the shaking; the view turns when the camera turns | most videos: motorcycle, bicycle, walking |
| **Locked** | keeps the horizon level and the view fixed in one direction, even when the camera turns | watching one place while you move or turn |

The panel says "no gyroscope data" when a file has none that can be used; then only the original view is
available.

## Rolling shutter correction

The camera does not take the whole image at one instant: the sensor reads it row by row, which takes from
about 15 to 30 milliseconds depending on the model. If the camera shakes meanwhile, the picture bends, and
the bend changes at every frame: a wobble that stabilization alone does not remove.

With this correction each row is straightened with the movement measured while it was being read. It is on by
default and needs stabilization to be on. <kbd>R</kbd> turns it on and off: the difference is easiest to see
zooming in on a stretch with strong vibrations. On quiet videos you may not notice any.

## The seam

The picture comes from two lenses, each covering a little more than half of the scene. Where they meet there
is a seam. Gyrex uses the calibration that the factory stored in the file for each lens, so distant objects
match by themselves.

**Close objects** are harder: the two lenses are a few centimeters apart and see them from different
positions. The **dynamic seam** measures the difference at every frame and adjusts the two images to meet.
It is on by default; <kbd>K</kbd> turns it on and off.

A small ripple can remain on objects that are very close, such as the rider or the handlebar. It cannot be
removed completely. When recording, it helps to mount the camera so that close objects are in front of one
lens instead of on the side, between the two.

<kbd>J</kbd> colors the area of the seam, to see where it is.

## Colors

**View → Color adjustments…** changes saturation, contrast and shadows, each from −100 to 100. Hold
**Original** to compare with the colors of the file; **Reset** goes back to zero.

The values belong to that video only. Gyrex remembers them and uses them in its exports too. The thumbnails
of the list and of the timeline keep the original colors.

## Camera info

**View → Camera info…**, or a click on the camera's name in the strip, shows the model, the serial number and
the firmware written in the file. It also says where the shape of the lenses comes from: **factory
calibration** is the normal case, while **default calibration** means that the file has none Gyrex can read,
and the seam may be less precise.
