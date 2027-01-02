# Exporting

[Manual](README.md) · previous: [Speed changes](speed.md) · next: [Keyboard shortcuts](shortcuts.md)

- [360° or flat?](#360-or-flat)
- [Choosing the part to export](#choosing-the-part-to-export)
- [Exporting, step by step](#exporting-step-by-step)
- [Several ranges](#several-ranges)
- [All the videos at once](#all-the-videos-at-once)
- [The options](#the-options)
- [The framing of a flat video](#the-framing-of-a-flat-video)
- [Where a 360° video looks](#where-a-360-video-looks)
- [During the export](#during-the-export)
- [Which settings to use](#which-settings-to-use)
- [If something goes wrong](#if-something-goes-wrong)

An `.insv` file holds the raw images of the two lenses, which few programs can open. Exporting makes an `.mp4`
that plays everywhere, already stitched and stabilized. The original stays as it is.

## 360° or flat?

| | 360° | Flat |
|---|---|---|
| **What it is** | a video that contains every direction | a normal video, with the framing you chose |
| **Who looks around** | the person watching, by turning the view | nobody: you decided it while making it |
| **Where to use it** | YouTube, headsets, VLC | everywhere: phones, television, social networks, video editors |
| **[Keyframes](keyframes.md)** | ignored | followed |
| **Size** | 4K, or as large as the original | Full HD or 4K, in four shapes |

If you want to edit the video in another program, choose flat: most editors treat a 360° video as a strange,
stretched picture.

## Choosing the part to export

You can export the whole video, or only the parts you want: the **ranges**. To mark one:

1. Go to where it should start and press <kbd>I</kbd>.
2. Go to where it should end and press <kbd>O</kbd>.

Do the same further on to mark another: a video can have as many as you like.

![The timeline with three ranges in amber, each between two brackets, and the times of the second one written above](site/images/range.jpg)

The ranges appear in amber on the timeline, and everything outside them is darker. What <kbd>I</kbd> and <kbd>O</kbd>
do depends on where you are:

| Where you are | <kbd>I</kbd> | <kbd>O</kbd> |
|---|---|---|
| inside a range | moves its start here | moves its end here |
| outside | marks a new range, from here to the next one, or to the end of the video | marks a new range, from the previous one, or from the start of the video, to here |

So marking a new range never changes the others, and ranges never overlap.

- **To adjust a range**, drag its two brackets `[` `]`: they stop where another range begins. Or right-click the
  timeline and use **Set start here** and **Set end here**, which work like <kbd>I</kbd> and <kbd>O</kbd> at the point
  you clicked.
- **To remove one**, go inside it and press the × beside its times, above the timeline, or right-click it and choose
  **Remove range**. **Export → Remove all ranges** removes them all.

Above the timeline you read the times and the length of the range you are in or, outside them, how many there are and
how long they are in all. Gyrex remembers the ranges of each video, until you remove them.

## Exporting, step by step

1. Choose **Export → Export video…** (<kbd>Ctrl</kbd>+<kbd>E</kbd>). If you marked some ranges they are already
   selected; otherwise it is the whole video. You can change it in the first row of the window. For one range only,
   right-click it on the timeline and choose **Export this range…**.
2. Choose **360** or **Flat**. The box below says exactly what will come out.
3. Check the options. They start from what you see in the player: stabilization, seam, framing and, if you chose
   one, the shape.
4. Check the **file**: Gyrex suggests a name next to the original, such as `NAME_360.mp4` or
   `NAME_flat_9x16_reframe.mp4`; the name of a range also has its times. **Choose…** changes name and folder, for this
   time only; a name of your own stays as it is when you change the other settings. If a file with that name is
   already there, a warning says so, and Gyrex asks before replacing it.
5. Press **Export**.

When it ends, **Open in the system player** shows the result and **Open the folder** shows where it is: useful for a 360°
video, if the usual player shows it flat and you want to open it with another program. With several files there is only the
folder.

![The Export window, set for a vertical video that follows the keyframes: the options on the left, the list of the ranges and the preview on the right](site/images/export.jpg)

*In this picture **Fast** is gray because that computer has no graphics card that can encode video.*

The preview on the right has the real shape of the video and shows the frame where the player is. To check another
moment, move along the timeline: the window can stay open, and you can drag it out of the way. Widening it enlarges
the preview.

## Several ranges

With **Ranges** selected, the window lists them above the preview, each with its times and length. Tick the ones to
export; **All** and **None** tick or clear them together. If you change the ranges on the timeline while the window is
open, the list follows.

| | What you get | Good for |
|---|---|---|
| **Join into one file** off | a file for each range, with its times in the name, such as `NAME_flat_2m15s-3m40s.mp4` | choosing and arranging them in a video editor |
| **Join into one file** on | one file with the ranges one after the other, in order of time, such as `NAME_360_3_ranges.mp4` | a video ready to watch, above all in 360°, which few editors can handle |

**Join into one file** appears when at least two ranges are ticked, and is off each time you open the window. The
ranges follow one another with a plain cut, picture and sound, without transitions.

All the ranges are exported with the same options. For different ones, for example one vertical and one in 16:9,
export them separately. When there are several files, **Choose…** asks only for their folder.

## All the videos at once

**Export → Export all the videos in 360…** exports the camera videos of the list as stabilized 360° videos, one after
the other. The archived ones are left out, and you can untick those you do not want. You choose the options once, for
all; the ranges, the keyframes and the speed changes are ignored, and each video keeps its own [colors](watching.md#colors).

![The window that exports all the videos: the options at the top, the list of the videos with their ticks below](site/images/export-all.jpg)

- **Resolution**: **Original** is as large as each video, for example 5760×2880 from a 5.7K one; with **4K** the larger
  videos become 3840×1920. **Fast** always uses H.265 for the files wider than 4096 pixels, as
  [for a single video](#the-options).
- **Also a light copy (1920×960)**: beside each `NAME_360.mp4`, a small `NAME_360_light.mp4` to look through the
  videos and choose the shots, always in H.264 at medium quality. Each video is decoded and stitched only once for
  both files.
- **Already done**: a video is skipped if its `NAME_360.mp4` is already there, made by Gyrex with the same
  stabilization and the same length as the video, and not smaller than what you ask for; otherwise it is exported
  again. With the light copy both files must be there: if only that one is missing, only that one is made. So after
  stopping an export you can start it again: only the videos not finished are exported, from their start. After
  changing the colors or the other options, tick **Export again the videos already done**. Files not made by Gyrex
  are never replaced.
- **If a video fails**, the export goes on with the next one. At the end the failed ones are at the top of the list,
  each with the reason. If its disk goes away, Gyrex goes on with the videos on other disks, then waits
  for it to come back, however long it takes, and starts that video again; after three attempts it counts as failed.

## The options

**Shape** (flat only)

| | Full HD | 4K | Typical use |
|---|---|---|---|
| **16:9** | 1920×1080 | 3840×2160 | YouTube, television, editing |
| **9:16** | 1080×1920 | 2160×3840 | Reels, Stories, Shorts, TikTok |
| **4:5** | 1080×1350 | 2160×2700 | Instagram feed |
| **1:1** | 1080×1080 | 2160×2160 | square posts |

The narrower shapes show a little less at the sides and more above and below.

**Resolution**. The menu never offers a 360° video larger than the original.

- **360°**: **4K** (3840×1920) or, from a larger recording, also **Original**: 5760×2880 from 5.7K, 7680×3840 from 8K.
  The original size keeps all the detail, but the files are larger, the export takes longer, and not every phone,
  television or computer plays them smoothly. The window always opens on 4K. From a 4K recording there is nothing to
  choose.
- **Flat**: **Full HD** or, from a recording in 4K or more, also **4K**. A flat video uses only a part of the sphere, so
  it cannot have more detail than that part. From a 4K or 5.7K recording, Full HD is usually enough; 4K makes more
  sense with 8K recordings, or with a wide view.

**Codec**

- **H.264** plays practically everywhere.
- **H.265** makes smaller files at the same quality, but some older devices and programs cannot play it.

Above 4096 pixels of width the graphics cards can only make H.265: with **Original** and **Fast** Gyrex uses that, and
H.264 is grayed out. Some cards do not go beyond 8K at all: Gyrex says so, and you can choose 4K or **Slow**.

**Quality**

- **High** keeps more detail, with larger files.
- **Medium** makes smaller files, fine for sharing.

**Speed**

- **Slow, smaller files** uses the processor.
- **Fast, on the graphics card** takes less time, with somewhat larger files at the same quality. It is not
  available if the card cannot encode video: see [Graphics drivers](installation.md#graphics-drivers).

**Stabilization**, **Rolling shutter correction** and **Dynamic seam** work as in the player:
see [Watching](watching.md#stabilization). What you change here applies only to the export.

**Apply the speed changes** appears when there are some in what you export: see
[Speed changes](speed.md#in-the-exported-video).

The [color adjustments](watching.md#colors) of the video are always applied. The number of frames per second stays that of
the original, and the sound is copied as it is, unless a speed change is applied.

## The framing of a flat video

- **With keyframes**, the export follows them, with their curves. The window says how many there are. If you want a
  still framing instead, remove them in the player.
- **Without keyframes**, the framing is the same from beginning to end: the one you see in the player when you open
  the window. You can change it by dragging the preview and turning the wheel over it, or by typing the numbers.
  **Take from player** goes back to the framing of the player.

To see the exact framing while you prepare it, choose the same shape in the player too: what you see there is what
you get.

## Where a 360° video looks

Whoever opens a 360° video first sees the middle of it, which is normally what was in front of the camera. To make it
open on something else, choose **360** and drag the preview left or right: the frame in the middle shows about what
will be seen at the start. You can also write the angle in **Opens facing**, or press **Take from player** to use the
side the player is looking at. The people watching can still look wherever they want.

It is the same for the whole video, and goes back to 0°, straight ahead, each time you open the window.

## During the export

The bar shows the frames done, the speed and the time left, and with several ranges which one is being exported. The player stops, to leave the graphics card to the
export, and the preview shows the last frames written. Until the end the timeline does not move the video; then the
player is ready again on the same frame.

- **Cancel** stops the export and leaves no incomplete file. When there is a file for each range, those already
  finished stay, and the window says how many they are.
- **Closing the window** asks first whether to stop.
- The file has a name ending in `.part` until it is complete.

How long it takes depends on the length, the recording and the computer: 8K recordings take longer than 4K ones.
If the graphics card cannot do all the work, the export goes on in a slower way, and a line under the bar says why:

| The line says that | What happens |
|---|---|
| the graphics card cannot keep the frames | they pass through the computer's memory |
| the graphics card cannot decode, and another one does it | the video is too heavy for the chosen card, or its memory is full |
| the graphics card cannot decode, and the processor does it | no card can decode the video: this is the slowest way |

The exported video is complete all the same, and just as good. Closing other programs that use the graphics card
may help.

## Which settings to use

| For | Format | Shape and size | Codec | Quality |
|---|---|---|---|---|
| YouTube, to look around | 360 | | H.264 | High |
| YouTube or television, normal | Flat | 16:9, Full HD or 4K | H.264 | High |
| Instagram, TikTok, Shorts | Flat | 9:16, Full HD | H.264 | High |
| Another video editor | Flat | 16:9, 4K | H.264 | High |
| Sending to friends | Flat | 16:9, Full HD | H.264 | Medium |
| Keeping it in little space | Flat or 360 | | H.265 | Medium |

The 360° files carry the information that tells YouTube and the other players that the video is to be looked
around in: just upload them. YouTube may need some time before it offers the 360° view.

An export is not a replacement for the original: keep the `.insv` files if you may want another framing one
day.

## If something goes wrong

- **"the graphics card could not encode the video".** Try again; if it happens again, choose the **Slow** speed,
  which does not depend on the card.
- **"the graphics card does not have enough memory to export this video".** Close the other programs that use it. If
  that is not enough, the video is too heavy for this computer.
- **"the graphics card no longer answers".** Its driver is stuck, and after 5 seconds Gyrex stops the export without
  leaving a file. Choose the **Slow** speed, or restart Gyrex to use **Fast** again.
- **"the video cannot be read at…".** The original is probably damaged at that point. Compare it with the one on the
  camera, if it is still there, and import it again. Meanwhile you can mark the parts before and after
  it as two ranges, and export those.
- **An export of several files stops halfway.** The files already finished are good: tick only the other ranges and
  export again.
- **The 360° video appears flat and stretched.** The player does not support 360° video. VLC does; on YouTube, wait
  for the processing to finish.
- **A vertical or square video is black in VLC.** The file is good: it happens with some Intel drivers, when VLC decodes
  the video on the graphics card. In VLC choose **Tools → Preferences → Input / Codecs**, set **Hardware-accelerated
  decoding** to **Disable** and restart it; or export in H.265.
- **The export is slow.** Choose the **Fast** speed. If it cannot be selected, see
  [Checking that they work](installation.md#checking-that-they-work). If a line under the bar says that it may take
  longer, see [During the export](#during-the-export).
