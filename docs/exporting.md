# Exporting

[Manual](README.md) · previous: [Following a subject](following.md) · next: [Keyboard shortcuts](shortcuts.md)

- [360° or flat?](#360-or-flat)
- [Choosing the part to export](#choosing-the-part-to-export)
- [Exporting, step by step](#exporting-step-by-step)
- [The options](#the-options)
- [The framing of a flat video](#the-framing-of-a-flat-video)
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
| **Size** | 3840×1920 | Full HD or 4K, in four shapes |

If you want to edit the video in another program, choose flat: most editors treat a 360° video as a strange,
stretched picture.

## Choosing the part to export

You can export the whole video or a **range** of it. To mark a range:

1. Go to where it should start and press <kbd>I</kbd>.
2. Go to where it should end and press <kbd>O</kbd>.

![The timeline with a range in amber between two brackets, and its times written above](site/images/range.jpg)

The range appears in amber on the timeline, and everything outside it is darker. To adjust it, drag the two
brackets `[` `]`, or right-click the timeline and use **Set start here** and **Set end here**. The time and length
are written above the timeline; the × beside them removes the range.

If you mark only the start, the range goes to the end of the video; if you mark only the end, it starts from the
beginning. The range is not saved: it is gone when you open another video or close Gyrex.

Each export makes one file with one range. For several pieces, export several times.

## Exporting, step by step

1. Open the window from the **Export** menu: **Export range…** (<kbd>Ctrl</kbd>+<kbd>E</kbd>) or **Export whole
   video…** (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>E</kbd>).
2. Choose **360** or **Flat**. The box below says exactly what will come out.
3. Check the options. They start from what you see in the player: stabilization, seam, framing and, if you chose
   one, the shape.
4. Check the **file**: Gyrex suggests a name next to the original, such as `NAME_360.mp4` or
   `NAME_flat_9x16_reframe.mp4`. **Choose…** changes name and folder. If a file with that name is already there,
   a warning says so, and exporting replaces it.
5. Press **Export**.

When it ends, **Open in the system player** shows the result.

![The Export window, set for a vertical video that follows the keyframes: the options on the left, the preview on the right](site/images/export.jpg)

*In this picture **Fast** is gray because that computer has no graphics card that can encode video.*

The preview on the right has the real shape of the video and shows the frame where the player is. To check another
moment, move along the timeline: the window can stay open, and you can drag it out of the way. Widening it enlarges
the preview.

## The options

**Shape** (flat only)

| | Full HD | 4K | Typical use |
|---|---|---|---|
| **16:9** | 1920×1080 | 3840×2160 | YouTube, television, editing |
| **9:16** | 1080×1920 | 2160×3840 | Reels, Stories, Shorts, TikTok |
| **4:5** | 1080×1350 | 2160×2700 | Instagram feed |
| **1:1** | 1080×1080 | 2160×2160 | square posts |

The narrower shapes show a little less at the sides and more above and below.

**Resolution** (flat only). A flat video uses only a part of the sphere, so it cannot have more detail than that
part. From a 4K or 5.7K recording, Full HD is usually enough; 4K makes more sense with 8K recordings, or with a
wide view.

**Codec**

- **H.264** plays practically everywhere.
- **H.265** makes smaller files at the same quality, but some older devices and programs cannot play it.

**Quality**

- **High** keeps more detail, with larger files.
- **Medium** makes smaller files, fine for sharing.

**Speed**

- **Slow, smaller files** uses the processor.
- **Fast, on the graphics card** takes less time, with somewhat larger files at the same quality. It is not
  available if the card cannot encode video: see [Graphics drivers](installation.md#graphics-drivers).

**Stabilization**, **Rolling shutter correction** and **Dynamic seam** work as in the player:
see [Watching](watching.md#stabilization). What you change here applies only to the export.

The [color adjustments](watching.md#colors) of the video are always applied. The sound is copied as it is, and the
number of frames per second stays that of the original.

## The framing of a flat video

- **With keyframes**, the export follows them, with their curves. The window says how many there are. If you want a
  still framing instead, remove them in the player.
- **Without keyframes**, the framing is the same from beginning to end: the one you see in the player when you open
  the window. You can change it by dragging the preview and turning the wheel over it, or by typing the numbers.
  **Take from player** goes back to the framing of the player.

To see the exact framing while you prepare it, choose the same shape in the player too: what you see there is what
you get.

## During the export

The bar shows the frames done, the speed and the time left. The player stops, to leave the graphics card to the
export, and the preview shows the last frames written. Until the end the timeline does not move the video; then the
player is ready again on the same frame.

- **Cancel** stops the export and leaves no file.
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
  camera, if it is still there, and import it again. Meanwhile you can export the parts before and after it.
- **The 360° video appears flat and stretched.** The player does not support 360° video. VLC does; on YouTube, wait
  for the processing to finish.
- **The export is slow.** Choose the **Fast** speed. If it cannot be selected, see
  [Checking that they work](installation.md#checking-that-they-work). If a line under the bar says that it may take
  longer, see [During the export](#during-the-export).
