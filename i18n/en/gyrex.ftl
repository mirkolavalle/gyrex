# Gyrex, English (reference language: a missing message in the others falls back to this one)

## Common

# Separator between the integer and the decimal part of numbers
decimal-separator = .
# Buttons that open a dialog to pick a file or folder
common-choose = Choose…
# Stops a copy or an export in progress
common-cancel = Cancel
common-close = Close
common-no = No
common-yes-stop = Yes, stop
# Part of a progress line, after " · "
common-time-left = { $time } left
common-view-drag-hint = drag to look around, mouse wheel to zoom
# The Delete key, as written on the keyboard
key-delete = Del

## File menu

menu-file = File
menu-file-open-video = Open video…
menu-file-open-folder = Open folder…
menu-file-import = Import…
menu-file-settings = Settings…
menu-file-quit = Quit

## View menu

menu-view = View
menu-view-stabilization = Stabilization
# Also in the settings panel over the video
menu-view-rolling-shutter = Rolling shutter correction
menu-view-dynamic-seam = Dynamic seam
menu-view-show-seam = Show the seam
menu-view-format = Aspect ratio
menu-view-panel = Settings panel
menu-view-color = Color adjustments…
menu-view-camera-info = Camera info…
menu-view-planet = Little planet
menu-view-tunnel = Tunnel
menu-view-reset = Reset view

## Framing menu

menu-framing = Framing
menu-framing-add = Add/update keyframe
menu-framing-remove-here = Remove the keyframe here
menu-framing-previous = Previous keyframe
menu-framing-next = Next keyframe
menu-framing-follow = Follow subject…
menu-framing-follow-end = Stop following
menu-framing-clear = Remove all keyframes…

## Export menu

menu-export = Export
# "Range" is the part of the video marked for export
menu-export-mark-in = Set range start
menu-export-mark-out = Set range end
# Also in the context menu of the timeline
range-remove = Remove range
range-remove-all = Remove all ranges
menu-export-video = Export video…
menu-export-batch = Export all the videos in 360…

## Help menu and About window

menu-help = Help
menu-help-manual = Manual
menu-help-report = Report a problem…
menu-help-about = About Gyrex…

about-title = About Gyrex
about-version = Version { $version }
about-description = 360 video player and exporter for Insta360 cameras.
about-site = Website
about-manual = Manual
about-code = Source code
about-report = Report a problem
about-license = GPL-3.0-or-later license
about-no-warranty = Free software, without any warranty.
about-independent = Independent project, not affiliated with Insta360.

## Main window

# Title of the file dialog
app-open-video-title = Open 360 video
# Name of a file type filter
app-video-filter = Insta360 videos
# Title of the folder dialog
app-open-folder-title = Video folder
app-library-title = Videos ({ $count })
app-exporting = Export in progress: the player resumes when it is done
app-clear-keyframes-title = Remove all keyframes
app-clear-keyframes-question =
    { $count ->
        [one] Remove the only keyframe of this video?
       *[other] Remove all { $count } keyframes of this video?
    }
app-clear-keyframes-yes = Yes, remove them

## Start screen

welcome-intro =
    Drag a video or a folder here, or choose one from disk.
    Original .insv files from Insta360 cameras and .mp4 files will do.
# Keyboard shortcut, with the key names of the language
welcome-open-file-shortcut = Ctrl+O
welcome-open-folder-shortcut = Ctrl+Shift+O
welcome-pick-video = Choose a video from the list on the left
welcome-no-video = No video selected

## Player

player-back = Back 5 seconds (left arrow)
player-forward = Forward 5 seconds (right arrow)
player-pause = Pause (space)
player-play = Play (space)
player-preparing = Preparing the video…
# The range to export: start, end and length
player-range = range { $start } { $arrow } { $end }  ({ $length })
# The one at the position shown, when there are more
player-range-of = range { $number } of { $count }: { $start } { $arrow } { $end }  ({ $length })
# Always more than one; the length is the sum
player-ranges = { $count } ranges  ({ $length } in all)
player-range-hint = to export: I = start, O = end. Outside a range they mark a new one
player-range-remove-hint = remove range
player-mute = Mute (M)
player-no-audio = no audio
player-zoom-all = whole video
player-zoom-in = zoom into the timeline (Ctrl + mouse wheel)
player-zoom-out = zoom out of the timeline
player-view-closer = zoom in by 1° (Shift + wheel or slider: fine zoom)
player-view-wider = zoom out by 1° (Shift + wheel or slider: fine zoom)
# In the information strip over the video
player-keyframes = keyframes: { $count }
player-free-view = free view: F saves it as a keyframe, Play goes back to the keyframes
follow-choose-hint = Draw a box as close as possible around the subject: drag from one corner to the other
follow-choose-keys = To turn the view: drag with the right button, or with Ctrl · wheel: zoom · Esc: cancel
follow-hint = Following the subject · T to stop
follow-waiting = Please wait… looking for the subject
follow-remove = Remove the followed path
follow-button = Follow subject
follow-button-cancel = Cancel
follow-button-hint = the view follows by itself whoever you choose (T)
keyframe-button = Add keyframe
keyframe-button-hint = saves the framing you see at the white bar (F); if there is already a keyframe there, updates it
follow-colors = Followed path: green = sure, orange = check it, red = maybe lost
# Frames not shown because the computer was late
player-dropped = dropped { $count }
player-decoded-by-other = { $card } does not decode this video well: { $other } does it.
player-decoded-by-cpu = { $card } does not decode this video well: the processor does it, and playback may not be smooth.
player-low-memory-other = { $card } has little free memory: { $other } decodes this video. Close the other programs that use it.
player-low-memory-cpu = { $card } has little free memory: the processor decodes this video, and playback may not be smooth. Close the other programs that use it.
player-reduced = The image is reduced in the player, to keep playback smooth: exports keep the full resolution.
player-reduced-try = To see it in full, try the { $other } card (File, Settings).
player-notice-close = close
player-panel-title = Settings
player-panel-close = close (reopen it from the View menu)
player-stabilize = Stabilize (G)
player-no-gyro = no gyroscope data: stabilization not available
player-format = Aspect ratio
player-rolling-shutter-hint = removes the wobble of vibrations: the sensor reads the image row by row while the camera moves
player-rolling-shutter-unavailable = needs the stabilization on, and a video that tells how long the sensor takes to read the image
player-dynamic-seam-hint = aligns the two lenses on the seam frame by frame
# Notice over the video
player-seam-on = Dynamic seam ON
player-seam-off = Dynamic seam OFF

## Aspect ratios and stabilization

# The view takes the whole window
aspect-free = Free
aspect-portrait-menu = 9:16 (Reels, Stories)
aspect-feed-menu = 4:5 (Instagram feed)
aspect-landscape-hint = horizontal: YouTube, TV, editing
aspect-portrait-hint = vertical: Reels, Stories, TikTok, Shorts
aspect-feed-hint = vertical: Instagram feed posts
aspect-square-hint = square: square posts
# Stabilization mode
stabilization-off = Off
stabilization-horizon = Horizon
stabilization-locked = Locked

## Timeline

# Names of the transition curves between keyframes
timeline-curve-smooth = Smooth
timeline-curve-linear = Linear
timeline-curve-ease-in = Ease in
timeline-curve-ease-out = Ease out
timeline-curve-quick = Quick
timeline-curve-cut = Hard cut
timeline-curve-continuous = Continuous
# Overshoots and comes back
timeline-curve-back = Overshoot
timeline-curve-elastic = Elastic
timeline-curve-continuous-elastic = Continuous elastic
# How the view moves with each curve (popup of a keyframe)
timeline-curve-smooth-hint = starts gently, speeds up, and slows down before it arrives
timeline-curve-linear-hint = always at the same speed, with a sudden start and stop
timeline-curve-ease-in-hint = starts slowly and arrives fast
timeline-curve-ease-out-hint = starts fast and arrives gently
timeline-curve-quick-hint = like Smooth, but faster in the middle
timeline-curve-cut-hint = stays still, then jumps to the next framing
timeline-curve-continuous-hint = passes through the keyframes without stopping
timeline-curve-back-hint = goes a little past the target, then comes back
timeline-curve-elastic-hint = swings like a spring before it settles
timeline-curve-continuous-elastic-hint = like Continuous, but it may go a little past a keyframe
timeline-keyframe-last = last keyframe: from here the view stays still
# From one keyframe to the next, and how long it takes
timeline-keyframe-stretch = { $from } { $arrow } { $to } · { $seconds } s
# Header of the context menu: the clicked time
timeline-menu-at-time = at { $time }
timeline-mark-in-here = Set start here
timeline-mark-out-here = Set end here
timeline-add-keyframe-here = Add keyframe here
timeline-follow-from-here = Follow subject from here…
timeline-follow-end-here = Stop following here
timeline-export-range = Export this range…
timeline-overview-hint = visible part: click or drag to move it, double-click for the whole video
timeline-keyframe-at = keyframe at { $time }
timeline-keyframe-go = Go to keyframe
timeline-keyframe-remove = Remove keyframe
timeline-keyframe-curve = Curve to the next keyframe
timeline-zoom-hint = Ctrl + mouse wheel to zoom in

## Copy and paste of the keyframes

keyframes-copy = Copy keyframe
keyframes-copy-all = Copy all keyframes
# Nothing was copied yet: 0, and the entry is disabled
keyframes-paste =
    { $count ->
        [0] Paste keyframe
        [one] Paste the keyframe
       *[other] Paste the { $count } keyframes
    }
# The first at the clicked time, the others after it
keyframes-paste-here =
    { $count ->
        [0] Paste keyframe here
        [one] Paste the keyframe here
       *[other] Paste the { $count } keyframes from here
    }
# Notices over the video
keyframes-copied =
    { $count ->
        [one] Keyframe copied
       *[other] { $count } keyframes copied
    }
keyframes-none-here = To copy a keyframe, stop on its diamond.
keyframes-left-out =
    { $count ->
        [one] One keyframe was not pasted: it would be after the end of the video.
       *[other] { $count } keyframes were not pasted: they would be after the end of the video.
    }
app-paste-keyframes-title = Paste keyframes
app-paste-keyframes-question =
    { $count ->
        [one] There is already a keyframe where you are pasting. Replace it?
       *[other] There are already { $count } keyframes where you are pasting. Replace them?
    }
app-paste-keyframes-yes = Yes, replace

## Ready-made camera moves

menu-framing-moves = Camera moves
move-seconds = { $seconds } s
move-spiral = Spiral dive
move-spiral-hint = from the little planet down to the road, with one turn and a half
move-bounce = Dive with a bounce
move-bounce-hint = from the little planet down to the road: a little past it, then back
move-from-tube = From the tube to the road
move-from-tube-hint = from the sky in the middle of the screen to the road, with half a turn
move-take-off = Turning take-off
move-take-off-hint = from the road up to the little planet, turning as it goes up
move-rolling-take-off = Rolling take-off
move-rolling-take-off-hint = from the road up to the little planet, with a barrel roll
move-planet-turn = Turning planet
move-planet-turn-hint = a slow turn of the little planet
move-planet-to-tube = From the planet to the tube
move-planet-to-tube-hint = the world turns inside out, with the sky in the middle
move-leap = Leap
move-leap-hint = up to the little planet, one turn, and back down to the road
move-full-turn = Full turn
move-full-turn-hint = one turn around you: half way it rises and slows down
move-roll = Barrel roll
move-roll-hint = the view rolls all the way round
move-added = Move added: press Play to see it. Drag its last diamond to make it slower or faster.
move-no-room = The video ends too soon: this move needs at least { $seconds } seconds.
move-remove = Remove the move
move-line-hint = ready-made move: drag its last diamond to make it slower or faster, right-click to remove it
app-move-title = Add move
app-move-question =
    { $count ->
        [one] There is already a keyframe during the move. Replace it?
       *[other] There are already { $count } keyframes during the move. Replace them?
    }

## Information on a video of the list

video-info = Video info
video-info-recorded = Recorded
video-info-duration = Duration
# After the duration, in brackets
video-info-frames = { $count } frames
# Size in pixels and frames per second
video-info-image = Picture
video-info-encoding = Encoding
video-info-bits = { $bits } bit
video-info-audio = Audio
video-info-channels =
    { $count ->
        [one] { $count } channel
       *[other] { $count } channels
    }
# No audio, no small copy
video-info-none = no
video-info-size = Size
video-info-two-files = { $size }, in two files
# The small copy that the camera records beside the video
video-info-small = Small copy (LRV)
video-info-camera = Camera
video-info-stabilization = Stabilization
video-info-gyroscope = gyroscope data present
video-info-no-gyroscope = no gyroscope data

## Camera

# Credit of the photo: author, licence, source
camera-credit-image = Image: { $credit }
camera-credit-photo = Photo: { $credit }
camera-lenses-factory = factory calibration
camera-lenses-default = default calibration
camera-badge-hint = Camera info
# Title of the window
camera-title = Camera info
camera-no-video = No video open.
# The file does not say the model, serial number or firmware
camera-unknown = not given
camera-model = Model
camera-serial = Serial number
camera-lenses = Lenses
camera-lenses-from-file = factory calibration (from the file)
camera-lenses-measured = default values (measured on a ONE X2)
camera-no-calibration =
    The file has no readable calibration:
    the seam between the lenses may be less accurate.

## Video list

# Date and time of a recording; day and month have two digits
library-date = { $year }-{ $month }-{ $day } { $time }
library-remove = Remove from the list
library-remove-hint = remove the selected video from the list (the file stays on the disk)
library-empty = clear the list
library-empty-note = The files stay on the disk.
library-empty-yes = Yes, clear the list
library-archive = Archive
library-archive-hint = archive the selected video (the file stays where it is)
library-bring-back = Bring back to the list
library-bring-back-hint = bring the selected video back to the list
library-archived = Archived ({ $count })
library-missing = file not found
library-find = Find the file…
library-find-title = Where is { $name } now?
library-drop = Drop to add
library-copies = { $count ->
    [one] One video was already in the list, from another folder: only one row stays.
   *[other] { $count } videos were already in the list, from another folder: only one row stays for each.
}
library-nothing = Open a video or a folder from the File menu, or drag them here.
sort-hint = sort the list
sort-name = Name
sort-date = Recording date
sort-duration = Duration
sort-size = Size
sort-ascending = Ascending
sort-descending = Descending
sort-hand = By hand
sort-hand-note = Drag the rows of the list.

## Export window

# Title of the window
export-title = Export
export-button = Export
export-video = Video:
export-what = Export:
# Also the title of their list
export-what-ranges = Ranges
export-what-ranges-disabled = no range marked: use I and O, or right-click the timeline
# Buttons that tick all the ranges, or none
export-ranges-all = All
export-ranges-none = None
# How many of the $count ranges are ticked; the length is the sum
export-ranges-chosen =
    { $count ->
        [one] { $chosen } of { $count } range  ({ $length } in all)
       *[other] { $chosen } of { $count } ranges  ({ $length } in all)
    }
export-what-all = Whole video
export-span = { $start } { $arrow } { $end }  (length { $length })
# Only with at least two ranges ticked
export-join = Join into one file
export-join-hint = the ranges one after the other, in order of time; otherwise a file for each
# Only if there are speed changes in what is exported
export-speeds = Apply the speed changes
export-speeds-hint = as in the player: parts that go faster or slower have no sound. Otherwise everything is exported at the speed of the recording
# Lengths, before and after
export-speeds-length = { $recorded } become { $shown }
export-format = Format:
export-format-flat = Flat
export-note-spherical = Navigable 360 video: watch it by turning the view on YouTube, with a headset or in VLC (spherical metadata included). It contains everything around you; it is not suited to editing.
export-note-keyframes = Normal video with a framing that MOVES, following the keyframes of the timeline and their curves. Vertical and square shapes show a little less at the sides than 16:9, and more above and below.
export-note-fixed = Normal video with a FIXED framing for the whole range, the one chosen below. For a framing that moves, add keyframes in the player (F): if there are any, they are followed.
export-shape = Shape:
export-shape-cropped = a little less at the sides than 16:9, and more above and below
export-resolution = Resolution:
# Followed by the size: Original (5760×2880)
export-original = Original
# Where the 360 video looks when it opens.
export-center = Opens facing:
export-center-hint = where the video looks when it opens: 0° = ahead
export-center-take-hint = it opens on the side the player is looking at now
export-center-drag = or drag the preview left or right
export-framing = Framing:
export-framing-follows =
    { $count ->
        [one] follows { $count } keyframe
       *[other] follows { $count } keyframes
    }
export-framing-follows-hint = for a fixed framing, remove the keyframes in the player
export-framing-take = Take from player
export-framing-take-hint = copies the framing now shown in the player
export-framing-take-same = same as the player
export-codec-h264-hint = plays everywhere (phones, TVs, YouTube)
export-codec-h265-hint = files about half the size, less compatible
export-codec-only-h265 = beyond 4096 pixels in width the graphics card can only make H.265
export-quality = Quality:
export-quality-high = High
export-quality-high-hint = more detail, larger file
export-quality-medium = Medium
export-quality-medium-hint = smaller file
export-speed = Speed:
export-speed-cpu = Slow, smaller files
export-speed-cpu-hint = x264/x265 on the processor: the best compression
export-speed-gpu = Fast, on the graphics card
export-speed-gpu-hint = faster (up to about twice), somewhat larger files at the same quality
export-speed-gpu-unavailable = encoding on the graphics card is not available on this computer
export-stabilization = Stabilization:
export-stabilization-unavailable = this video has no gyroscope data
export-seam = Seam:
export-rolling-shutter = Rolling shutter correction
export-dynamic-seam = Dynamic seam
export-file = File:
export-folder = Folder:
# Title of the file dialog
export-save-title = Save the exported video
export-folder-title = Folder for the exported videos
# Name of a file type filter
export-mp4-filter = MP4 videos
export-file-exists = the file already exists: it will be overwritten
export-files-exist =
    { $count ->
        [one] { $count } file already exists: it will be overwritten
       *[other] { $count } files already exist: they will be overwritten
    }
export-in-progress = export in progress
export-choose-range = tick at least one range
export-starting = Preparing…
export-finishing = Closing the file…
export-frame = Frame { $done } of { $total }
# Before the progress, when there are several
export-range-of = Range { $number } of { $count }
export-slower-memory = It may take longer: the graphics card cannot keep the frames.
export-slower-other = It may take longer. The graphics card cannot decode: { $other } does it.
export-slower-cpu = It may take much longer. The graphics card cannot decode: the processor does it.
export-stop-question = Stop the export?
export-overwrite-question =
    { $count ->
        [one] The file already exists: overwrite it?
       *[other] { $count } files already exist: overwrite them?
    }
export-overwrite = Yes, overwrite
export-done = Exported: { $name } · { $size } · in { $time }
# Always more than one
export-done-files = Exported: { $count } files · { $size } · in { $time }
export-open = Open in the system player
export-open-folder = Open the folder
export-cancelled = Export canceled
export-failed = Export stopped: { $error }
# Of several files, those already made; $count is always more than one
export-finished-before =
    { $done ->
        [one] { $done } file of { $count } is ready
       *[other] { $done } files of { $count } are ready
    }
export-preview = Preview
export-preview-exported-to = exported up to { $time }
export-preview-no-video = no video
export-preview-keyframes-hint = framing from the keyframes
export-preview-follows = the framing follows the keyframes
export-preview-spherical = in the frame, what is seen when it opens
export-preview-frame = shows the frame of the player

## Export of all the videos

# Title of the window
batch-title = Export all the videos in 360
batch-note = Exports the videos ticked below, whole, as stabilized 360 videos, one after the other. Ranges, keyframes and speed changes are ignored; the colors of each video are applied.
# Choice of the folder: each file in the folder of its video
batch-beside = Next to each video
batch-original = Original (that of each video)
batch-original-hint = as large as each video: 5760×2880 from a 5.7K one, 7680×3840 from an 8K one
batch-smaller-hint = or the size of the video, if it is smaller
batch-light = Also a light copy (1920×960)
batch-light-hint = a small file beside the other, NAME_360_light.mp4, to look through the videos and choose the shots: H.264, medium quality. Both are made in one go.
batch-wide-h265 = Above 4096 pixels of width the graphics card needs H.265: those videos will use it.
batch-redo = Export again the videos already done
batch-redo-hint = otherwise a video is skipped if its file is there, made by Gyrex with the same stabilization, with the same length as the video and not smaller. Files not made by Gyrex are never replaced.
# How many of the $count videos are ticked; the length is the sum
batch-videos =
    { $count ->
        [one] { $chosen } of { $count } video · { $time }
       *[other] { $chosen } of { $count } videos · { $time }
    }
batch-videos-hint = the camera videos of the list, without the archived ones
batch-choose = choose at least one video
batch-empty = There are no camera videos in the list
batch-ready = { $ready } of { $count } ready
batch-failed = { $count } not exported
batch-already-there = already done
batch-not-stabilized = no gyroscope data: not stabilized
batch-not-ours = a file not made by Gyrex has this name
batch-disk-away = The disk does not answer: waiting for it to come back.
batch-time-left = { $time } left for all

## Import window

# Title of the window
import-title = Import
import-button = Import
import-same-folder = source and destination are the same folder
import-no-space = not enough space in the destination: { $needed } needed, { $free } free
import-preview-unavailable =
    preview not available:
    { $error }
import-preview-placeholder =
    Click a thumbnail
    to preview it
import-preview-close = close the preview
import-source = Source
# Title of the folder dialog
import-source-title = Camera or microSD folder
import-source-none = No camera or microSD found: connect it or choose the folder.
import-source-card = { $volume } (camera/microSD) — { $path }
import-destination = Destination
import-destination-change = Change…
# Title of the folder dialog, also in the settings
import-destination-title = Folder for the imported videos
# Also in the settings
import-destination-none = not chosen yet
import-no-videos = no .insv videos in this folder
import-select = Select:
import-select-all = All
import-select-new = New
import-select-new-hint = the ones not yet in the destination
import-select-none = None
import-count =
    { $total ->
        [one] { $total } video
       *[other] { $total } videos
    }
import-count-imported =
    { $total ->
        [one] { $total } video
       *[other] { $total } videos
    } · { $imported } already imported
import-note-imported = already imported
import-note-previewing = previewing
import-check-hint = import this video
import-row-hint = preview
import-copying = Copying { $index } of { $total } · { $name }
import-verifying = Checking { $index } of { $total } · { $name }
import-stop-question = Stop the copy?
import-selected = { $count } selected · { $size }
import-small = Include the small files too (LRV)
import-small-hint = Low-resolution copies made by the camera: they make the timeline and previews faster. They take more space: about 40% with the ONE X2, 5% with the X3 and X4.
import-verify = Check the copied files
import-verify-hint = Reads every file from the camera again and compares it with the copy: finds and fixes transfer errors. The import takes about twice as long.
import-disabled-destination = choose the destination folder first
import-disabled-selection = no video selected
import-done =
    { $copied ->
        [one] Imported { $copied } video
       *[other] Imported { $copied } videos
    } · { $size } · in { $time }
# Added after the outcome of the copy
import-done-skipped = ({ $skipped } already there, skipped)
import-done-repaired =
    { $files ->
        [one] { $files } file fixed by the check
       *[other] { $files } files fixed by the check
    }
import-cancelled =
    { $copied ->
        [one] Copy canceled: { $copied } video copied
       *[other] Copy canceled: { $copied } videos copied
    }
import-failed = Copy stopped: { $error }
import-show-folder = Show in the list

## Settings window

settings-title = Settings
# Name of this language, written in the language itself: it appears in the list of languages
language-name = English
settings-theme = Theme
theme-classic = Classic
theme-midnight = Midnight
theme-graphite = Graphite
theme-slate = Slate
theme-amber = Amber
theme-black = Black
theme-dusk = Dusk
theme-light = Light
settings-language = Language
settings-language-system = Same as the system
settings-card = Graphics card
settings-card-auto = Automatic
settings-card-hint = decodes and draws the videos
settings-card-own = { $name } · { $free } of { $total } GB free
settings-card-shared = { $name } · computer memory, { $free } of { $total } GB free
settings-card-in-use = in use now: { $name }
settings-card-restart = The new card is used from the next start
settings-startup = On startup
settings-reopen-last = Reopen the list and the last video
settings-reopen-last-hint = the video reopens from the beginning, paused
settings-remember-view = Remember viewing preferences
settings-remember-view-hint =
    stabilization, dynamic seam, volume and mute, settings panel:
    if unchecked, the defaults are used at startup
settings-import = Import
settings-destination = Destination folder:
settings-reset-question = Restore the default values?
settings-reset-yes = Yes, restore
settings-reset = Restore defaults
settings-reset-hint =
    viewing preferences and startup options;
    the destination folder is kept
settings-file = file: { $path }
settings-file-hint = settings are saved automatically

## Errors: files and video

error-open-file = could not open the file: { $error }
error-read = read error: { $error }
error-write = write error: { $error }
error-create-path = could not create { $path }: { $error }
error-write-path = could not write { $path }: { $error }
error-read-folder = could not read the folder { $path }: { $error }
error-no-videos-to-add = no videos to add: only the .insv files of a folder are taken
error-small-copy-alone = { $name } is the small copy that the camera records beside each video: the original (VID_…) is needed, and it is not in this folder
error-file-not-found = file not found: { $path }
error-durations-thread = could not start the thread for the durations: { $error }
error-no-video-stream = no video stream in the file
error-codec-parameters = invalid codec parameters: { $error }
error-video-decoder = video decoder not available: { $error }
error-video-seek = could not seek in the video: { $error }
error-decode = decoding error: { $error }
error-image-sizes = the two images have incompatible sizes
error-decode-thread = could not start the decoding thread: { $error }
error-frame-not-found = frame not found
error-no-frame-decoded = no frame decoded
error-playback-interrupted = the video could not be read any further: press Play to try again from here
error-color-unavailable = color conversion not available: { $error }
error-color = color conversion error: { $error }
error-hw-download = copy from the graphics card failed: { $error }
error-seam-thread = could not start the seam thread: { $error }

## Errors: audio

error-audio-open = audio: could not open the file: { $error }
error-audio-decoder = audio: decoder not available: { $error }
error-audio-seek = audio: could not seek: { $error }
error-audio-no-device = audio: no output device
error-audio-config = audio: configuration not available: { $error }
error-audio-output-open = audio: could not open the output: { $error }
error-audio-output-start = audio: could not start the output: { $error }
error-audio-thread = audio: could not start the thread: { $error }
error-audio-interrupted = the sound could not be read any further: jump to another point to try again

## Errors: camera data and measurements

# The trailer is the data block at the end of a camera file
error-trailer-invalid = invalid trailer (size { $size })
error-trailer-record =
    { $bytes ->
        [one] record { $id } too long ({ $bytes } byte)
       *[other] record { $id } too long ({ $bytes } bytes)
    }

## Errors: import

error-copy-thread = could not start the copy thread: { $error }
error-free-space = could not read the free space of { $path }: { $error }
error-file-name = invalid file name
error-cannot-read = could not read: { $error }
error-disk-sync = error writing to disk: { $error }
error-copy-incomplete =
    { $written ->
        [one] incomplete copy ({ $written } byte instead of { $size })
       *[other] incomplete copy ({ $written } bytes instead of { $size })
    }
error-copy-differs = the copy differs from the original and repeated readings do not agree: try another cable or a card reader
error-rename = could not rename { $path }: { $error }

## Errors: export

error-export-thread = could not start the export thread: { $error }
error-save-path = could not save { $path }: { $error }
error-gpu-encoding-unavailable = encoding on the graphics card not available
error-gpu-memory = not enough memory for the graphics card
error-gpu = graphics card: { $error }
error-gpu-drawing-stuck = the graphics card no longer answers, so the export was stopped. Close and reopen Gyrex, then try again; if it happens again, restart the computer
error-gpu-read = reading from the GPU: { $error }
error-export-audio-read = reading the audio: { $error }
error-export-audio-write = writing the audio: { $error }
error-export-audio-encode = encoding the audio: { $error }
error-export-audio-seek = could not seek in the audio: { $error }
error-export-encoder-missing = encoder { $name } not available
error-export-encoder = encoder: { $error }
error-export-encoder-open = could not open the encoder: { $error }
error-export-video-stream-create = could not create the video stream: { $error }
error-export-audio-stream-missing = audio stream not found
error-export-audio-stream-create = could not create the audio stream: { $error }
error-export-header = could not write the header: { $error }
error-export-video-stream-missing = video stream not found
error-export-encode = encoding: { $error }
error-export-read = the video cannot be read at { $time }: the file may be damaged
error-export-gpu-encode = the graphics card could not encode the video ({ $error }). Try again; if it happens again, choose the “Slow” speed, which uses the processor
error-export-gpu-size = the graphics card cannot encode a video of { $width }×{ $height } ({ $error }). Choose the 4K resolution, or the “Slow” speed, which uses the processor
error-export-gpu-stuck = the graphics card no longer answers, so the export was stopped. Choose the “Slow” speed, which uses the processor, or restart Gyrex and try again
error-export-gpu-memory = the graphics card does not have enough memory to export this video. Close the other programs that use it; if that is not enough, the video is too heavy for this computer: use a more powerful one, or record at a lower resolution
error-export-no-frames = no frames to export in this range
error-export-close = could not close the file: { $error }
error-export-video-write = writing the video: { $error }
error-360-metadata = 360 metadata: { $error }
error-mp4-structure = invalid MP4 structure
error-mp4-no-moov = moov box not found
error-mp4-box-too-large = box too large
error-mp4-no-video-track = video track not found
error-mp4-empty = empty file
error-mp4-moov-not-last = the moov box is not at the end of the file

color-title = Color adjustments
color-saturation = Saturation
color-contrast = Contrast
color-shadows = Shadows
color-compare = Original
color-compare-hint = hold down to see the colors of the file
color-reset = Reset
color-note = For this video only, exports included.

## Speed changes

speed-lane-hint = speed changes: Shift+I = start, Shift+O = end, or right-click
speed-hint = { $speed } from { $start } to { $end }: { $recorded } s become { $shown } s
speed-menu = speed from { $start } to { $end }
speed-start = Start speed change
speed-end = End speed change
speed-start-here = Start speed change here
speed-end-here = End speed change here
speed-gradual = Gradual start and end
speed-gradual-hint = the speed changes little by little, over half a second at the start and half at the end
speed-remove = Remove speed change
speed-remove-all = Remove all speed changes
speed-few-frames = the video is at { $fps }: slowed down this much it would be jerky
speed-unknown-frames = the file does not say how many frames per second it has
