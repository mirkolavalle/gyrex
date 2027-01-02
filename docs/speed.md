# Speed changes

[Manual](README.md) · previous: [Following a subject](following.md) · next: [Exporting](exporting.md)

- [What they are](#what-they-are)
- [Your first speed change](#your-first-speed-change)
- [Adjusting it](#adjusting-it)
- [How slow a video can go](#how-slow-a-video-can-go)
- [Gradual start and end](#gradual-start-and-end)
- [What happens to the rest](#what-happens-to-the-rest)
- [In the exported video](#in-the-exported-video)
- [Where they are saved](#where-they-are-saved)

## What they are

A **speed change** is a part of the video that goes faster or slower than it was recorded: a long straight road at 8×,
a jump at 0.25×. A video can have as many as you like, each with its own speed. They never overlap, and outside them the
video goes at normal speed.

You see them when you play the video and, if you want, in the exported one. The original file is not modified.

## Your first speed change

1. Go to where it should start and press <kbd>Shift</kbd>+<kbd>I</kbd>.
2. Go to where it should end and press <kbd>Shift</kbd>+<kbd>O</kbd>. A blue block appears in the lane at the bottom of
   the timeline, with its speed written on it: a new one is at 2×.
3. Click the block and choose the speed: 0.25×, 0.5×, 2×, 4×, 8× or 16×.
4. Go back a little and press <kbd>Space</kbd>. While the video is inside the change, its speed is shown at the top of the
   view.

![The timeline with two speed changes, blue blocks with their speed written on them, and the menu of one of them: the speeds, the gradual start and end, and removing it](site/images/speed.jpg)

The same commands are in the **Framing** menu, and in the menu that opens when you right-click the timeline: there they
work at the point you clicked.

## Adjusting it

| To | Do this |
|---|---|
| Change the speed | click the block and choose another one |
| Move the start or the end | drag its bracket `[` or `]`; or stop inside the change and press <kbd>Shift</kbd>+<kbd>I</kbd> or <kbd>Shift</kbd>+<kbd>O</kbd> |
| Move all of it | drag it by the middle: its length stays the same, and it stops where the next change begins |
| Know how long it will last | rest the pointer on the block: for example, "10.0 s become 3.0 s" |
| Remove it | click the block, **Remove speed change** |
| Remove all | **Framing → Remove all speed changes** |

If the blocks are too short to be picked, zoom into the timeline: <kbd>Ctrl</kbd> + wheel over it.

## How slow a video can go

Every video can go faster. To go slower it needs enough frames: Gyrex shows only those that the camera recorded and does
not make up new ones, so it allows a speed only if at least 25 of them are left every second. The others are gray in the
menu.

| Recorded at | Slowest speed |
|---|---|
| 24, 25 or 30 frames per second | normal speed |
| 50 or 60 | 0.5× |
| 100 or 120 | 0.25× |

The frames per second are written in the strip at the bottom of the view. If you already know that you will want slow
motion, choose 50 or more on the camera, and film in good light: in the dark each frame is blurred by the movement, and
slowing it down shows it more.

## Gradual start and end

A new change does not jump to its speed: it gets there over half a second, and goes back to normal speed in the last half
second. In a short change, where there is no room for both, they take less.

To make the speed change all at once, click the block and turn off **Gradual start and end**. The change then lasts a
little less if it is faster, and a little more if it is slower.

Two changes that touch still go through normal speed between one and the other.

## What happens to the rest

- **The sound** is silent during a speed change, and comes back after it, in time with the picture.
- **[Keyframes](keyframes.md), camera moves and [Follow subject](following.md)** stay tied to the same moments of the
  recording, so the framing is always where you put it. The movement of the view goes faster or slower with the video: in
  a part at 8×, a turn that takes 8 seconds lasts one.
- **The times** of the timeline are always those of the recording.
- **The [ranges to export](exporting.md#choosing-the-part-to-export)** are independent: they can contain a speed change,
  or begin and end inside one.

## In the exported video

When there is a speed change in what you export, the Export window has the box **Apply the speed changes**, already ticked,
with the length before and after beside it. It works for 360° and flat videos. Untick it to export everything at normal
speed.

- **Frames per second** stay those of the recording: where the video goes faster some frames are left out, where it goes
  slower they are repeated.
- **A range that begins or ends inside a speed change** takes only the part of it that it contains.
- **The sound** is compressed again, at a higher quality than that of the camera, only in the files with a speed change.
  In the others it is copied as it is.
- **Export all the videos in 360** ignores the speed changes, as it does with ranges and keyframes.

At 8× or 16× the export still has to read all the frames of the recording, so it takes longer than the length of the
result suggests.

## Where they are saved

Speed changes are saved by themselves, separately from the video, and come back when you open it again, as
[keyframes](keyframes.md#where-they-are-saved) do.
