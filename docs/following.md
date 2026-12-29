# Following a subject

[Manual](README.md) · previous: [Keyframes](keyframes.md) · next: [Exporting](exporting.md)

- [What it does](#what-it-does)
- [Choosing the subject](#choosing-the-subject)
- [Where it ends](#where-it-ends)
- [The colors](#the-colors)
- [If it loses the subject](#if-it-loses-the-subject)
- [Correcting or removing the path](#correcting-or-removing-the-path)
- [What works best](#what-works-best)

## What it does

You draw a box around any subject, and the view keeps it in the middle by itself. Gyrex looks for the subject
frame by frame and turns what it finds into [keyframes](keyframes.md), which you can correct like any other.
Like all keyframes, they are used when you play the video and when you export a **flat** video.

It all happens on your computer, and the original video is not modified.

## Choosing the subject

1. Choose the [stabilization](watching.md#stabilization) and the
   [shape of the view](watching.md#the-shape-of-the-view) first. If you change the stabilization later, the view no
   longer points at the subject.
2. Go to where you want to start, with the subject in view, and press <kbd>T</kbd> or **Follow subject** above the
   timeline. The video stops and darkens.
3. **Draw a box around the subject**: press the left button on one corner, drag to the opposite one and release.
   <kbd>Esc</kbd> cancels.

   ![Drawing the box: the video is darkened except inside a blue box around a motorbike seen from behind, with the instructions below](site/images/follow-box.jpg)

4. After a moment the video starts and the view follows the subject. Meanwhile a line with its diamonds grows under
   the timeline.

   ![Following: a dashed green box around the same motorbike further on, and a green line with diamonds growing under the timeline](site/images/follow.jpg)

5. Press <kbd>T</kbd> again where you want to stop.

**To turn the view before drawing**, drag with the right button, or hold <kbd>Ctrl</kbd> and drag with the left one.
The wheel zooms, and the keys that move the view work too.

**Take care with the box.** It should fit the subject closely and be centred on it: with too much road or background
inside, Gyrex may end up following that instead, for example a post at the side of the road. It shows in the hardest
moments, when the subject is far away or changes quickly.

**The zoom** is the one you have when you draw the box. If you change it with the wheel while Gyrex is following,
it changes for the whole path, from its start.

**The video may stop by itself** with "Please wait… looking for the subject" and a turning wheel. Gyrex searches ahead
of what you see, and when the video catches up it waits, then goes on. A few seconds at the start are normal; 8K videos
at 50 or 60 frames per second may wait again later.

You can also right-click the timeline and choose **Follow subject from here…**, or use
**Framing → Follow subject…**.

## Where it ends

| To stop | Do this |
|---|---|
| at the frame you are watching | <kbd>T</kbd>, <kbd>Esc</kbd> or **Stop following** above the timeline |
| at an earlier point | right-click the timeline there, **Stop following here** |

Otherwise it goes on to the end of the video, even beyond the [ranges](exporting.md#choosing-the-part-to-export) to
export, if you marked any. Gyrex never decides by itself that the subject is lost: that is up to you.

## The colors

The box around the subject, the line under the timeline and its diamonds show how much the subject still looks like
it did a moment before.

| Color | Meaning |
|---|---|
| Green | it looks the same |
| Orange | it has changed, or something partly covers it: have a look |
| Red | very different: it may be lost |

They tell you where to look first, not whether the view is right. A motorbike far away in a bend can turn red and
still be followed well. On the other hand the box can stay green on the wrong subject, if something similar passed in
front. Watch the result once before exporting it.

Keyframes you add yourself stay mint green.

## If it loses the subject

When something hides the subject for a few seconds, Gyrex keeps looking for it around the last place where it was. If
it finds it again, the view goes back there, sometimes with a jump, and the frames in between are left out of the path.
It does not always succeed. If the box stays on something else:

1. Go back to a few seconds before the point where it goes wrong, where the subject is clear.
2. Press <kbd>T</kbd> and choose the subject again, with a box that fits it closely.

What comes before that point stays. The rest of the old path is removed, even beyond the point where you stop this
time.

If the subject is covered for a long time, stop there and start again where it comes back. In between, the view moves
smoothly from one path to the other.

## Correcting or removing the path

- **A small correction.** Click a diamond of the path and, with the video paused, move the view: the keyframe is
  updated. Everything in [Keyframes](keyframes.md) works here too.
- **Removing it all.** Right-click the line, **Remove the followed path**. You can also stop on it and use the same
  item in the **Framing** menu. The keyframes that were there before come back, even if you have closed the video in
  the meantime.

## What works best

- **Start when the subject is clear**: not covered, not cut by another object, not too small.
- **Things that pass very fast and very close**, such as an oncoming car or a road sign, are lost almost at once.
- **In a crowd** the box may move to someone similar who passes in front. Check those points.
- **A subject that comes much closer** grows faster than its box, which may end up on one part of it, such as a wheel.
  If the view is no longer centred, go there and draw the box again.
- **Leave some space around the subject.** With a very tight zoom every small movement shows.
