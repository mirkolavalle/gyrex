# Keyframes

[Manual](README.md) · previous: [Watching](watching.md) · next: [Following a subject](following.md)

- [What they are](#what-they-are)
- [Your first movement](#your-first-movement)
- [Changing the framing of a keyframe](#changing-the-framing-of-a-keyframe)
- [Moving and removing keyframes](#moving-and-removing-keyframes)
- [Copying keyframes](#copying-keyframes)
- [Ready-made camera moves](#ready-made-camera-moves)
- [Curves: how the view moves](#curves-how-the-view-moves)
- [Useful tricks](#useful-tricks)
- [Where they are saved](#where-they-are-saved)

## What they are

A 360° video contains every direction. To make a normal, flat video from it you choose what to frame, and with
keyframes the framing can change over time: start by looking ahead, turn towards the landscape, end with a
little planet.

A **keyframe** says "at this moment, look here". It stores four things: left or right (yaw), up or down (pitch),
tilt (roll) and zoom. Between two keyframes Gyrex moves the view by itself.

Keyframes are used when you play the video and when you export a **flat** video. A 360° export ignores them,
because there the viewer chooses where to look.

To keep a moving subject in the middle you do not have to add them one by one: Gyrex can
[follow it](following.md) and add them for you.

## Your first movement

1. Choose the [stabilization](watching.md#stabilization) and the
   [shape of the view](watching.md#the-shape-of-the-view) first: both change what a framing shows.
2. Pause where the movement should start, frame the picture and press <kbd>F</kbd>, or click **Add keyframe**
   above the timeline. A mint green diamond appears under the timeline, where the white bar is.
3. Go to where the movement should end, frame the picture again and press <kbd>F</kbd>.
4. Go back and press <kbd>Space</kbd>: the view moves from the first framing to the second.

While you choose or [follow](following.md) a subject **Add keyframe** is gray: Gyrex adds the keyframes by itself.

Before the first keyframe the view stays on the first framing, and after the last it stays on the last. With a
single keyframe the framing is therefore the same for the whole video.

**When you move the view away from a keyframe**, as in step 3, the strip says "free view": the view stays where
you put it until you decide.

- <kbd>F</kbd>, or **Add keyframe**, saves it as a new keyframe.
- <kbd>Space</kbd>, or a jump to another point, drops it and goes back to the keyframes.

If you move the view while the video is playing, it stays where you put it until the next keyframe, which takes over
again.

## Changing the framing of a keyframe

1. Go to the keyframe: click its diamond, or use <kbd>,</kbd> and <kbd>.</kbd> for the previous and the next.
   The diamond turns white (black in the Light theme) when you are exactly on it.
2. With the video paused, move the view. The keyframe is updated as you move: there is nothing to confirm.

## Moving and removing keyframes

| To | Do this |
|---|---|
| Change the time of a keyframe | drag its diamond; it cannot go past the ones next to it |
| Add one at the white bar, with the framing you see now | <kbd>F</kbd>, or **Add keyframe** above the timeline |
| Remove one | stop on it and press <kbd>Del</kbd>; or right-click its diamond, **Remove keyframe** |
| Remove all | **Framing → Remove all keyframes…**, which asks for confirmation |
| Add one at another time, with the framing you see now | right-click the timeline there, **Add keyframe here** |

If the diamonds are too close together to be picked, zoom into the timeline: <kbd>Ctrl</kbd> + wheel over it.

## Copying keyframes

A copy carries the framing, the zoom and the curve. You can paste it as many times as you like, also in another
video, until you close Gyrex.

| To | Do this |
|---|---|
| Copy one | stop on it and press <kbd>Ctrl</kbd>+<kbd>C</kbd>; or right-click its diamond, **Copy keyframe** |
| Copy all | **Framing → Copy all keyframes** |
| Paste at the white bar | <kbd>Ctrl</kbd>+<kbd>V</kbd> |
| Paste at another time | right-click the timeline there, **Paste the keyframe here** |

- One keyframe pasted onto another updates it, as <kbd>F</kbd> does.
- When you paste several, the first goes where you paste and the others keep their distances from it. If there are
  already keyframes in that part of the video, Gyrex asks before replacing them.
- Those that would be after the end of the video are left out, and Gyrex says how many.
- The keyframes made by [following a subject](following.md) are pasted as normal ones.

## Ready-made camera moves

Some movements take many keyframes and a lot of patience. Gyrex adds them for you:

1. Pause where the move should start, with the framing you want on the road (or on whatever you are filming).
2. Choose **Framing → Camera moves**, or right-click the timeline at another time, and pick one.
3. Press <kbd>Space</kbd> to see it.

![The menu of the timeline, open on the list of camera moves; under the timeline, the thick line of a move already added](site/images/moves.jpg)

| Move | What you see | Lasts |
|---|---|---|
| **Spiral dive** | from the little planet down to your framing, with one turn and a half | 5 s |
| **Dive with a bounce** | from the little planet to your framing: a little past it, then back | 2.5 s |
| **From the tube to the road** | from the sky in the middle of the screen to your framing, with half a turn | 4 s |
| **Turning take-off** | from your framing up to the little planet, turning | 4 s |
| **Rolling take-off** | from your framing up to the little planet, with a barrel roll | 3.5 s |
| **Turning planet** | a slow turn of the little planet | 8 s |
| **From the planet to the tube** | the world turns inside out, with the sky in the middle | 4 s |
| **Leap** | up to the little planet, one turn, and back down to your framing | 6 s |
| **Full turn** | one turn around you: half way it rises and slows down | 7 s |
| **Barrel roll** | the view rolls all the way round | 1.2 s |

- **Slower or faster:** drag the last diamond of the move. The others follow, so the movement keeps its shape.
- **One after the other:** a dive after a take-off starts from the planet you are on and lands on the framing you
  left.
- **Before the move** nothing changes. A move that starts from the planet or from the tube cuts to it.
- **After a take-off** the view stays on the planet, until the next keyframe or the next move.
- A move is made of normal keyframes, joined by a thick line: you can change them one by one. To take it away,
  right-click the line or one of its diamonds, **Remove the move**: the keyframes that were there before come back.
- If there are already keyframes during the move, Gyrex asks before replacing them.

## Curves: how the view moves

Each keyframe has a curve, which decides how the view travels **from it to the next one**. To change it, right-click
the diamond where the movement starts, then **Curve to the next keyframe**.

![The menu of a keyframe on the timeline, open on the list of curves](site/images/curve-menu.jpg)

Beside each name there is a drawing of the movement, and the curve in use is highlighted. To see which one a keyframe
has without opening the menu, rest the pointer on its diamond: a small panel shows the curve, how it moves and how
long it takes to reach the next keyframe.

![How far the view has moved between two keyframes, over time, for eight of the curves](site/images/curves.svg)

*From left to right, time; from bottom to top, how far the view has gone towards the next keyframe.*

| Curve | How it moves | Good for |
|---|---|---|
| **Smooth** | starts and stops gently; the one you get at first | most movements |
| **Linear** | always at the same speed, with a sudden start and stop | slow, steady turns |
| **Ease in** | starts slowly, arrives fast | leaving a subject |
| **Ease out** | starts fast, arrives gently | arriving on a subject |
| **Quick** | like Smooth, but faster in the middle | decisive changes of direction |
| **Hard cut** | stays still, then jumps to the next framing | a change of shot |
| **Overshoot** | goes a little past the target, then comes back | a lively touch |
| **Elastic** | swings a few times before settling, like a spring | a playful effect |
| **Continuous** | passes through the keyframes without slowing down at each | long movements with several keyframes |
| **Continuous elastic** | like Continuous, but it may go a little past a keyframe | softer, wider movements |

**Continuous needs at least three keyframes**: set it on every keyframe of the movement except the last. With
Smooth the view stops for an instant at each keyframe; with Continuous it only stops at the two ends.

The line between two diamonds shows the kind of curve: thin for most of them, dashed for Hard cut, thicker for the
two Continuous. A very thick green line is a [ready-made move](#ready-made-camera-moves). Green, orange and red lines are the paths of a [followed subject](following.md#the-colors).

## Useful tricks

- **Hold a framing.** To stay still for a while and then move, use two keyframes with the same framing: the
  first where you arrive, the second where you leave. To make the second, go to its time and press <kbd>F</kbd>
  without touching the view. Do it before adding the keyframe that comes after.
- **A full turn by hand.** The view always takes the shorter way round, so two keyframes cannot make a whole turn. Add
  some in between, less than half a turn apart, for example every 120°, and set them to Continuous.
- **Follow the road.** With the stabilization on Horizon the view turns with the camera, so a single framing
  straight ahead keeps following the road. With Locked it keeps the same direction, and you need keyframes to
  follow a bend.
- **Zoom from a little planet.** Put a keyframe on **View → Little planet** and a normal framing a few seconds
  later.
- **Fewer is better.** A few keyframes far apart look smoother than many close together.

## Where they are saved

Keyframes are saved by themselves, separately from the video, which is not modified. They come back when you open
the video again, even from another folder.

Gyrex recognizes a video by its **name and size**: if you rename the file, its keyframes no longer appear. To find
them again, right-click its gray row in the list → [**Find the file…**](watching.md#the-video-list), or give the file
back its old name.
