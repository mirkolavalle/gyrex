# Settings

[Manual](README.md) · previous: [Keyboard shortcuts](shortcuts.md) · next: [Common problems](troubleshooting.md)

Open them with **File → Settings…** (<kbd>Ctrl</kbd>+<kbd>,</kbd>). Changes are applied and saved at once: there is
nothing to confirm.

![The Settings window](site/images/settings.png)

- [Language](#language)
- [Theme](#theme)
- [Graphics card](#graphics-card)
- [On startup](#on-startup)
- [Import](#import)
- [Restore defaults](#restore-defaults)
- [Where Gyrex keeps its files](#where-gyrex-keeps-its-files)

## Language

English and Italian. **Same as the system** follows the language of your desktop, and uses English if Gyrex does
not have it. The interface changes immediately.

## Theme

The colors of the interface. The change is immediate.

| Theme | Look |
|---|---|
| **Slate** | dark gray with a touch of blue; the one you get at first |
| **Graphite** | softer, lighter gray |
| **Midnight** | dark blue |
| **Classic** | neutral dark gray, the look of Gyrex up to version 0.1.5 |
| **Amber** | almost black, with yellow; the ranges on the timeline are blue |
| **Black** | as little light as possible around the video |
| **Dusk** | warm brown and orange |
| **Light** | dark text on a light background |

The thumbnails of the timeline keep a dark frame, and the information strip and the zoom slider stay dark in every
theme, to be readable on any picture. The theme does not change the colors of your videos: for those see
[Colors](watching.md#colors).

## Graphics card

Shown only if the computer has more than one card that Gyrex can use, with the free memory of each.

**Automatic** is right in most cases: Gyrex takes the card the screen is connected to and, if that one does not work,
the next. Choose one yourself if you want the more powerful card of a laptop to do the work. The choice covers
playing, drawing and the **Fast** export, and is used **from the next start**. The line below tells which card is in
use now.

The other card can still help: it searches for the subject you [follow](following.md) while the chosen one plays, and
decodes what the chosen one cannot: a notice over the video tells you.

If the chosen card is no longer there, or does not work, Gyrex goes back to the automatic choice.

## On startup

- **Reopen the list and the last video.** The video starts paused, from its beginning. If you turn it off, the list
  starts empty; the [archive](watching.md#the-video-list) is always there.
- **Remember viewing preferences.** Stabilization, rolling shutter correction, dynamic seam, shape of the view,
  volume, settings panel and export speed start as you left them. If you turn it off, they always start from the default
  values.

## Import

**Destination folder** is where the videos from the camera are copied. It is the same one you see in the
[Import window](importing.md).

## Restore defaults

Puts back the viewing preferences, the export speed and the startup options, after asking for confirmation. Language, theme, graphics
card and destination folder are kept, and so are your keyframes, color adjustments, ranges and speed changes.

## Where Gyrex keeps its files

| Folder | What it holds |
|---|---|
| `~/.config/gyrex/` | the settings, in `settings.json` |
| `~/.local/share/gyrex/reframe/` | the keyframes, one small file per video |
| `~/.local/share/gyrex/color/` | the color adjustments, one small file per video |
| `~/.local/share/gyrex/range/` | the ranges to export, one small file per video |
| `~/.local/share/gyrex/speed/` | the speed changes, one small file per video |

These folders are in your home, and `.config` and `.local` are hidden: in most file managers
<kbd>Ctrl</kbd>+<kbd>H</kbd> shows them.

- **To move to another computer**, or to make a backup, copy `~/.local/share/gyrex/`: together with the videos, it
  is all you need to find your work again.
- **To start from scratch**, close Gyrex and delete `~/.config/gyrex/`. Your keyframes are not touched.
- **Removing Gyrex** leaves both folders in place. Delete them too if you want no trace of it.

Gyrex recognizes a video by its name and size: keyframes, color adjustments, ranges and speed changes follow it to another
folder. If you rename it, they follow it only if you point to it with [Find the file…](watching.md#the-video-list).
