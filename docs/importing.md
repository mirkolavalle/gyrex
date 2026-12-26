# Importing from the camera

[Manual](README.md) · previous: [Installation](installation.md) · next: [Watching](watching.md)

- [Connecting the camera](#connecting-the-camera)
- [Importing](#importing)
- [Choosing the videos](#choosing-the-videos)
- [The two options](#the-two-options)
- [During the copy](#during-the-copy)
- [Which files are copied](#which-files-are-copied)
- [If something goes wrong](#if-something-goes-wrong)

Importing copies the videos from the camera or its card to a folder on your computer. Nothing on the
card is changed or deleted. It is optional: if your `.insv` files are already on the computer, open them
with **File → Open video…** or **File → Open folder…**.

## Connecting the camera

There are two ways:

- **USB cable.** Connect the camera and turn it on. A ONE X2 shows up as a disk by itself, with nothing to
  choose on the camera; it can take about ten seconds.
- **microSD card in a reader.** Usually much faster: over USB a ONE X2 gives around 20 MB/s, so 10 GB take
  more than eight minutes, while a USB 3 reader is limited mostly by the card.

The card must be *mounted*, that is, visible in the file manager. Most desktops do it by themselves; if
yours does not, click the card in the file manager.

Gyrex does not import over Wi-Fi. Importing over USB has only been tried with a ONE X2.

## Importing

![The Import window: source and destination at the top, the list of videos on the left, the preview of one of them on the right](site/images/import.jpg)

1. Open **File → Import…** (<kbd>Ctrl</kbd>+<kbd>I</kbd>).
2. **Source**: Gyrex finds the camera or the card by itself, even if you connect it while the window is
   open. With more than one, choose from the menu. If it finds nothing, press **Choose…** and select the
   card: Gyrex goes to the folder with the videos, `DCIM/Camera01`.
3. **Destination**: the first time, press **Choose…** and select the folder for your videos. Gyrex
   remembers it. All videos go into this one folder.
4. Check which videos are selected: at first, all those you do not have yet.
5. Press **Import**.

When it finishes, **Show in the list** adds the videos of this import to the [list](watching.md#the-video-list) of
the main window.

## Choosing the videos

The list shows the newest videos first, with thumbnail, date, duration and size.

- **The checkbox** selects a video for importing.
- **A click on the row** opens it in the preview on the right, without copying it. There you can play it,
  drag to look around, use the wheel to zoom, and move along the bar. The preview is simpler than the
  player: small differences along the seam are normal.
- **All**, **New** and **None** change the whole selection. **New** means the videos that are not yet in
  the destination.

A video is marked **already imported** when the destination has a file with the same name and the same
size. If you renamed or moved it, Gyrex cannot recognize it and offers it again.

A recording split into two files (`_00_` and `_10_`) is a single row, and both files are copied.

## The two options

Both are on every time you open the window.

**Include the small files too (LRV).** The camera records a low-resolution copy beside each video. When
it is next to the original, Gyrex uses it to make the timeline and the preview while dragging faster.
Playback and export always use the original. These copies take more space: about 40% with the ONE X2, 5% with
the X3 and X4. Without them everything still works, only a little slower.

**Check the copied files.** Gyrex reads every file from the camera a second time and compares it with
the copy. If a piece differs, it reads it again and corrects the copy; if the readings never agree, it
stops with an error. The import takes about twice as long.

Keep it on over USB: a camera can deliver wrong data without reporting any error, and a check of the size
alone does not notice. It has happened while developing Gyrex.

## During the copy

The bar shows which video is being copied or checked, the speed and the time left. The preview is closed
and the choices are locked until it ends.

- **Cancel** stops it. The videos already copied stay; the one in progress is removed.
- **Closing the window** asks first whether to stop the copy.
- A file being copied has a name that ends in `.part`, and gets its real name only when it is complete. A
  `.insv` file in the destination is therefore never half a copy. If a `.part` is left behind, for example
  after a power cut, you can delete it.
- The copies keep the date of the originals.
- If you start again after an interruption, the videos already copied are skipped.

Before starting, Gyrex makes sure that there is enough free space.

## Which files are copied

| File on the card | What it is | Copied |
|---|---|---|
| `VID_….insv` | the videos | yes, if selected |
| `LRV_….insv`, `LRV_….lrv` | low-resolution copies of the selected videos | yes, with **Include the small files too** |
| photos, thumbnails and the rest | | no |

If you plan to erase the card and want to keep everything that is on it, copy the other files with the
file manager.

## If something goes wrong

- **"No camera or microSD found".** See whether the card appears in the file manager. Gyrex looks for it
  in `/media/<user>` and `/run/media/<user>`, where desktops mount external disks: if yours is somewhere
  else, use **Choose…**.
- **The camera does not appear at all.** Try another cable: some only charge. Also try another USB port,
  without a hub.
- **"the copy differs from the original and repeated readings do not agree".** The connection or the card
  is not reliable. Try another cable, or put the card in a reader.
- **"not enough space in the destination".** Free some space, select fewer videos or leave out the small
  files.
- **You see fewer videos than there are on the card.** The list of files on the card may be damaged; the
  videos themselves are often intact. **Do not format the card and do not write to it.** Check whether
  the camera or the phone app still show them all, and copy what you can before trying any repair. This has
  been seen on a ONE X2 used over USB.

Two habits help to avoid trouble: delete videos from the camera or its app instead of from the computer,
and eject the card in the file manager before unplugging it.
