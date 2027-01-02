# Watching

[Manual](README.md) · previous: [Importing from the camera](importing.md) · next: [Keyframes](keyframes.md)

- [Opening videos](#opening-videos)
- [The window](#the-window)
- [The video list](#the-video-list)
- [Playing](#playing)
- [Looking around](#looking-around)
- [Little planet and tunnel](#little-planet-and-tunnel)
- [The shape of the view](#the-shape-of-the-view)
- [Stabilization](#stabilization)
- [Rolling shutter correction](#rolling-shutter-correction)
- [The seam](#the-seam)
- [Colors](#colors)
- [Video info](#video-info)
- [Camera info](#camera-info)

Everything on this page changes only how the video is shown. The original file is never modified.

## Opening videos

- **File → Open video…** (<kbd>Ctrl</kbd>+<kbd>O</kbd>) adds one or more `.insv` files to the
  [list](#the-video-list) and opens the first.
- **File → Open folder…** (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>O</kbd>) adds all the videos of a folder. The one you
  are watching goes on.
- You can also drag files and folders onto the window (on X11 desktops; not on Wayland). They are added to the list; a
  single file is also opened, if no video is open.

A video split into two files (`_00_` and `_10_`) opens as one, from either file, as long as both are in the
same folder. In the same way, if you choose one of the camera's small copies (`LRV_…`), Gyrex opens the video it was
recorded with; without that video beside it, a small copy is not added.

A video that has just been opened waits up to three seconds, with the notice "Preparing the video…", while
its first images are read. Press <kbd>Space</kbd> to start it at once.

## The window

![The Gyrex window: the video list on the left, the view with the color and settings panels, and the timeline below](site/images/gyrex.jpg)

- **On the left**, the [list of the videos](#the-video-list) you are working on.
- **In the middle**, the view. The strip at its bottom shows the file, its resolution, where you are
  looking and the camera. In a small window it is cut: hold the mouse over it to read it all.
- **At the top right of the view**, a small [settings panel](#the-settings-panel). The × closes it; **View →
  Settings panel** brings it back.
- **Under the view**, a bar with the whole video, the time, and the buttons to play and to go back or forward.
- **Above the timeline**, a row with the buttons to [follow a subject](following.md) and to add a
  [keyframe](keyframes.md), the [ranges to export](exporting.md#choosing-the-part-to-export) if you marked any, the
  zoom of the timeline and the volume.
- **At the bottom**, the timeline, with the times on its ruler. The white bar is the frame you are watching; the lane
  under the thumbnails holds the keyframes.

You can drag the line between the list and the view to change the width of the list.

### The settings panel

![The settings panel: stabilization, rolling shutter correction, aspect ratio, dynamic seam](site/images/panel.png)

It holds the choices you change most often while watching. The letter in brackets is the key that does the same.
Each one is explained below: [stabilization](#stabilization),
[rolling shutter correction](#rolling-shutter-correction), [aspect ratio](#the-shape-of-the-view) and
[dynamic seam](#the-seam).

## The video list

It holds the videos you are working on, from any folder. Each row shows date, duration and size. Click one to open it,
or use <kbd>N</kbd> and <kbd>P</kbd> for the next and the previous.

![The video list with the menu of the order open, and the same list with the archive open at the bottom](site/images/list.jpg)

*On the left, the menu of the order; on the right, the archive.*

The list only points to the files: **taking a video off the list never deletes it from the disk**, and its keyframes
and color adjustments are kept too.

| To | Do this |
|---|---|
| Add videos | open or drag them, as explained [above](#opening-videos); those already there are not added twice, even from [another folder](#copies) |
| Sort them | press the first button at the top and choose by what, and if ascending or descending |
| Arrange them by hand | drag a row to its new place |
| Take one off the list | select it and press the trash can at the top, or right click → **Remove from the list** |
| Clear the list | press the broom at the top, and confirm; to start again, use the **File** menu or drag videos onto the window |
| Put one aside when you are done | select it and press the box at the top, or right click → **Archive** |

A folder is read only when you add it. If new videos arrive there later, add it again: only the missing ones go in.

<a id="copies"></a>
**Copies of the same video** in different folders take one row, the one already there, and a notice says so. Gyrex
looks for videos with the same name and size, then compares pieces of the two files: different videos both stay in the
list. A copy with another name also has its own row, for example to try another framing. If the file of the row is gone,
the copy takes its place.

**The order** is by file name until you choose another one: for the names given by the camera, that is the order of
recording. The recording date is read from the name or, if you renamed the file, from inside it. When you drag a row,
the order becomes **By hand**: the videos stay as you arrange them, and new ones go at the end. Choosing another order
sorts them again, and the arrangement made by hand is lost. The order also applies to the archive, to <kbd>N</kbd> and
<kbd>P</kbd>, and is kept for the next time.

**The archive** is a second list at the bottom of the panel, which appears with the first video you put in it. Click
its title to open or close it. The videos in it can be watched like the others, and clearing the list does not touch
them. **Bring back to the list**, with the same button or the right click, does what it says.

**A row in gray, "file not found"**, is a video that was moved, renamed or deleted, or that is on a disk or card not
connected now. If you connect the disk or put the file back, the row returns to normal when you go back to the
window. If the file is somewhere else, right click → **Find the file…** and choose it: its keyframes and color
adjustments follow it, even if it has a new name. The other videos missing from the same old folder are looked for in
the new one, so after moving a whole folder it is enough to find one.

## Playing

| To | Do this |
|---|---|
| Play or pause | <kbd>Space</kbd>, or the button under the view |
| Go to a point | click the bar under the view, or the timeline |
| Search for a point | drag along the bar or the timeline: the images change as you move |
| Go back or forward 5 seconds | <kbd>←</kbd> <kbd>→</kbd> (30 seconds with <kbd>Shift</kbd>), or the buttons beside Play |
| Mute | <kbd>M</kbd> |

While you drag, the picture may be less sharp than usual; it becomes sharp again when you let go.

**To see a part of the timeline in detail**, hold <kbd>Ctrl</kbd> and turn the wheel over it, or use the
magnifying glasses above it, on the right. Then the wheel alone moves along the video. A thin bar appears above the timeline and shows
which part you are seeing: click or drag it to move, double-click it to go back to the whole video. The bar under the
view always covers the whole video.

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

## Video info

Rest the pointer on a video of the list and click the **ⓘ**, or right-click it and choose **Video info**. It
shows when the video was recorded, its length, frames per second, encoding, audio, size and camera, without
opening it.

## Camera info

**View → Camera info…**, or a click on the camera's name in the strip, shows the model, the serial number and
the firmware written in the file. It also says where the shape of the lenses comes from: **factory
calibration** is the normal case, while **default calibration** means that the file has none Gyrex can read,
and the seam may be less precise.
