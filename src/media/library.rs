//! A list of videos, with durations and thumbnails read in the background: those of a camera
//! folder (Import window), or those the user is working on, from any folder (main window).
//! Of a folder it takes every `.insv`; the `LRV_*` small copies are never listed (`listed_file`).
//! In 5.7K some cameras (ONE X, ONE X2, X3) write one file per lens,
//! `VID_…_00_….insv` and `VID_…_10_….insv`: the pair is one entry of the list.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;

use eframe::egui;
use ffmpeg_next as ffmpeg;

use crate::media::copies::{self, Outcome};
use crate::media::list_order::{SortBy, Sorting};
use crate::media::thumbnail;
use crate::tr;

/// A camera video: `VID_*.insv` as the camera calls it, or any other name given to it later.
/// The `LRV_*` proxies, that some cameras also call `.insv`, are left out.
pub fn is_video_name(name: &str) -> bool {
    let name = name.to_lowercase();
    name.ends_with(".insv") && !name.starts_with("lrv_")
}

/// Which file of a 5.7K pair the name is: `Some((0, name))` for `VID_…_00_….insv`,
/// `Some((1, name))` for `VID_…_10_….insv`, where `name` is always the `_00_` name;
/// `None` for any other name.
fn pair_part(name: &str) -> Option<(usize, String)> {
    let mut parts: Vec<&str> = name.split('_').collect();
    if parts.len() != 5 || !parts[0].eq_ignore_ascii_case("vid") {
        return None;
    }
    let part = match parts[3] {
        "00" => 0,
        "10" => 1,
        _ => return None,
    };
    parts[3] = "00";
    Some((part, parts.join("_")))
}

/// The other file of a 5.7K pair (`_00_` ↔ `_10_`), if it exists next to `path`.
pub fn partner(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let (part, main) = pair_part(&name)?;
    let other = if part == 0 { main.replacen("_00_", "_10_", 1) } else { main };
    let other = path.with_file_name(other);
    other.is_file().then_some(other)
}

/// The file that stands for the video: for the `_10_` file of a pair, the `_00_` one
/// (if it exists); otherwise `path` itself.
pub fn main_file(path: &Path) -> PathBuf {
    let is_second = path.file_name().and_then(|n| pair_part(&n.to_string_lossy())).is_some_and(|(p, _)| p == 1);
    match partner(path) {
        Some(main) if is_second => main,
        _ => path.to_path_buf(),
    }
}

/// The small copy that the camera records beside a video, if it is next to `path`:
/// `VID_…_00_….insv` → `LRV_…_01_….insv` (ONE X2), `LRV_…_01_….lrv` (X4) or `LRV_…_11_….lrv`
/// (X3, for a pair). Only by name: `video::proxy` checks what it holds.
pub fn proxy_path(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let (0, main) = pair_part(&name)? else { return None };
    let (stem, extension) = main.rsplit_once('.')?;
    let mut parts: Vec<&str> = stem.split('_').collect();
    parts[0] = "LRV";
    ["01", "11"].into_iter().find_map(|part| {
        parts[3] = part;
        let stem = parts.join("_");
        [extension, "lrv"].into_iter().map(|e| path.with_file_name(format!("{stem}.{e}"))).find(|p| p.is_file())
    })
}

/// The video a small copy was recorded with: `LRV_…_01_….insv` or `LRV_…_11_….lrv` →
/// `VID_…_00_….insv`, whether the file exists or not. `None` if the names are not those of the camera.
fn original_of_small(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let mut parts: Vec<&str> = name.rsplit_once('.')?.0.split('_').collect();
    if parts.len() != 5 || !matches!(parts[3], "01" | "11") {
        return None;
    }
    (parts[0], parts[3]) = ("VID", "00");
    Some(path.with_file_name(format!("{}.insv", parts.join("_"))))
}

/// The file to list when the user chooses `path`: the `_00_` one for a pair, the video for its
/// small copy. A small copy alone is not a video to work on: that is an error.
pub fn listed_file(path: &Path) -> Result<PathBuf, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let lower = name.to_lowercase();
    if !(lower.ends_with(".lrv") || lower.starts_with("lrv_") && lower.ends_with(".insv")) {
        return Ok(main_file(path));
    }
    match original_of_small(path) {
        // both gone: a disk not connected now
        Some(video) if video.is_file() || !path.exists() => Ok(video),
        _ => Err(tr!("error-small-copy-alone", name = name)),
    }
}

pub struct Entry {
    /// The file that stands for the video (the `_00_` one for a pair).
    pub path: PathBuf,
    /// All the files of the video with their sizes: one, or two for a 5.7K pair
    /// (the `_10_` file first, then the `_00_` one).
    pub files: Vec<(PathBuf, u64)>,
    /// The small copy recorded beside the video, with its size (`proxy_path`).
    pub small: Option<(PathBuf, u64)>,
    /// Date and time read from the file name, if recognizable.
    pub date: Option<FileDate>,
    /// When it was recorded, only to sort: seconds since 1970, from the file name or, later, from
    /// inside the file. On the clock of the camera or in UTC, depending on the camera.
    pub recorded: Option<i64>,
    /// Total size of the files.
    pub bytes: u64,
    /// Duration in seconds; arrives later, from the thread that reads the files.
    pub duration: Option<f64>,
    /// Small flat view looking forward; arrives later, after all the durations.
    pub thumbnail: Option<egui::TextureHandle>,
    /// The file is no longer where it was: moved, renamed, deleted, or its card was removed.
    pub missing: bool,
    /// Put aside by the user, in the second part of the list.
    pub archived: bool,
}

/// Date and time of a recording, as the digits of the file name. Written out only when
/// shown, so it follows a change of language.
#[derive(Debug)]
pub struct FileDate {
    year: String,
    month: String,
    day: String,
    /// "16:04".
    time: String,
    /// Of the minute.
    second: String,
}

impl FileDate {
    /// In the current language (e.g. "04/03/2025 16:04").
    pub fn text(&self) -> String {
        tr!(
            "library-date",
            day = self.day.as_str(),
            month = self.month.as_str(),
            year = self.year.as_str(),
            time = self.time.as_str()
        )
    }

    /// Seconds since 1970, on the clock of the camera.
    fn seconds(&self) -> Option<i64> {
        let number = |s: &str| s.parse::<i64>().ok();
        let (hour, minute) = self.time.split_once(':')?;
        let (year, month, day) = (number(&self.year)?, number(&self.month)?, number(&self.day)?);
        // the year starts in March, so that the leap day is its last
        let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
        let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + day - 719_469;
        Some(((days * 24 + number(hour)?) * 60 + number(minute)?) * 60 + number(&self.second)?)
    }
}

/// What the background thread finds out about a video.
enum Found {
    Header(PathBuf, Header),
    Thumbnail(PathBuf, egui::ColorImage),
}

/// What is read at the beginning of a video.
#[derive(Debug, Default, PartialEq)]
struct Header {
    /// In seconds.
    duration: Option<f64>,
    /// Seconds since 1970.
    recorded: Option<i64>,
}

/// Paths and sizes of the video files of a folder.
type Files = Vec<(PathBuf, u64)>;

/// Extensions of the files that can be added one by one: a folder gives only its `.insv` videos.
const VIDEOS: [&str; 3] = ["insv", "mp4", "lrv"];

impl Entry {
    pub fn name(&self) -> String {
        self.path.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    /// The files to import, in the order of the copy: the small copy first, if wanted, so that
    /// when the video is in the destination everything is.
    pub fn to_import(&self, with_small: bool) -> Vec<(PathBuf, u64)> {
        self.small.iter().filter(|_| with_small).chain(&self.files).cloned().collect()
    }
}

/// From which end the window shows the list: its thumbnails are made in the same order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Order {
    OldestFirst,
    NewestFirst,
}

pub struct Library {
    order: Order,
    sorting: Sorting,
    /// In the order of `sorting`: by file name, that is by date for the names given by the
    /// cameras, unless another one is chosen.
    pub entries: Vec<Entry>,
    /// Durations and thumbnails computed in the background.
    found: Receiver<Found>,
    /// Thumbnails that came from the player: the thread does not make them again.
    given: Arc<Mutex<HashSet<PathBuf>>>,
    wake: Arc<dyn Fn() + Send + Sync>,
    /// Which files are still there, while a thread is looking (`check`).
    present: Option<Receiver<Vec<(bool, PathBuf)>>>,
    /// Entry to bring into sight, when the list is drawn.
    pub reveal: Option<PathBuf>,
    /// Videos with the name and size of a listed one: they go in only if they are not its copies.
    waiting: Vec<Entry>,
    compared: (Sender<Compared>, Receiver<Compared>),
    /// What the comparison found, until it is taken.
    copies: Copies,
}

/// A video, the listed one it was compared with, and what came out.
type Compared = (PathBuf, PathBuf, Outcome);

/// What changed in the list because of videos that are copies of others.
#[derive(Debug, Default, PartialEq)]
pub struct Copies {
    /// How many copies were left out.
    pub left_out: usize,
    /// The file that stood for a video, and the one that does now.
    pub replaced: Vec<(PathBuf, PathBuf)>,
}

impl Library {
    /// An empty list. `wake` is called for every duration or thumbnail that arrives.
    pub fn new(order: Order, wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            order,
            sorting: Sorting::default(),
            entries: Vec::new(),
            found: mpsc::channel().1,
            given: Arc::default(),
            wake: Arc::new(wake),
            present: None,
            reveal: None,
            waiting: Vec::new(),
            compared: mpsc::channel(),
            copies: Copies::default(),
        }
    }

    /// The videos of a folder. Durations and thumbnails are read in the background (first all the
    /// durations, which are quick, then the thumbnails), from the videos at the top of the list
    /// as it is shown.
    pub fn read(folder: &Path, order: Order, wake: impl Fn() + Send + Sync + 'static) -> Result<Self, String> {
        let mut list = Self::new(order, wake);
        list.add(&[folder.to_path_buf()])?;
        Ok(list)
    }

    /// Adds files, and the videos of folders. Those already listed are not added twice, but what
    /// has changed in them is read again; an archived video stays in the archive. Neither are the
    /// copies of listed videos (`Copies`). A file that does not exist is listed as missing.
    /// Returns how many videos there were, new or not. An unreadable folder, or a small copy without
    /// its video, does not stop the others.
    pub fn add(&mut self, paths: &[PathBuf]) -> Result<usize, String> {
        let (mut videos, mut changed, mut first_error) = (0, false, None);
        let mut to_compare = Vec::new();
        for path in paths {
            let path = std::path::absolute(path).unwrap_or_else(|_| path.clone());
            let files = if path.is_dir() {
                video_files(&path).unwrap_or_else(|e| {
                    let error = tr!("error-read-folder", path = path.display().to_string(), error = e.to_string());
                    first_error.get_or_insert(error);
                    Files::new()
                })
            } else {
                one_video(&path).unwrap_or_else(|e| {
                    first_error.get_or_insert(e);
                    Files::new()
                })
            };
            for entry in make_entries(files) {
                videos += 1;
                if self.waiting.iter().any(|w| w.path == entry.path) {
                    continue;
                }
                let listed = self.index_of(&entry.path).map(|i| &self.entries[i]);
                // one that was missing may be back when a copy has already been added
                if listed.is_none_or(|e| e.missing)
                    && let Some(twin) = self.twin(&entry)
                {
                    to_compare.push((entry.files.clone(), entry.path.clone(), twin.files.clone(), twin.path.clone()));
                    if listed.is_none() {
                        self.waiting.push(entry);
                        continue;
                    }
                }
                changed |= self.insert(entry);
            }
        }
        if changed {
            self.entries_changed()?;
        }
        if !to_compare.is_empty() {
            let (sender, wake) = (self.compared.0.clone(), Arc::clone(&self.wake));
            thread::Builder::new()
                .name("library-copies".into())
                .spawn(move || {
                    for (files, path, twin_files, twin) in to_compare {
                        if sender.send((path, twin, copies::compare(&files, &twin_files))).is_err() {
                            return; // library closed
                        }
                        wake();
                    }
                })
                .map_err(|e| tr!("error-durations-thread", error = e.to_string()))?;
        }
        first_error.map_or(Ok(videos), Err)
    }

    /// Puts the entries in order and reads what is not known of them.
    fn entries_changed(&mut self) -> Result<(), String> {
        self.sorting.sort(&mut self.entries);
        // the previous thread stops at its next result: this one goes on with what is missing
        self.found = read_in_background(&self.entries, self.order, &self.given, &self.wake)?;
        Ok(())
    }

    /// The first listed video with the same name and size as another, in a different folder.
    fn twin(&self, entry: &Entry) -> Option<&Entry> {
        let sizes = |e: &Entry| e.files.iter().map(|(_, bytes)| *bytes).collect::<Vec<_>>();
        let same = |e: &&Entry| e.path != entry.path && e.path.file_name() == entry.path.file_name() && sizes(e) == sizes(entry);
        // without a size nothing is known of it
        self.entries.iter().filter(|_| entry.bytes > 0).find(same)
    }

    /// Leaves out the videos that are copies of listed ones, and adds the others.
    fn take_compared(&mut self) {
        let mut changed = false;
        while let Ok((path, twin, outcome)) = self.compared.1.try_recv() {
            let waiting = self.waiting.iter().position(|w| w.path == path).map(|i| self.waiting.remove(i));
            let listed = self.index_of(&twin);
            match (waiting, outcome, listed) {
                (Some(_), Outcome::Copy, Some(_)) => {
                    self.copies.left_out += 1;
                    self.copies.replaced.push((path, twin));
                }
                // back after its copy was added
                (None, Outcome::Copy, Some(_)) if self.index_of(&path).is_some() => {
                    self.remove(&path);
                    self.copies.left_out += 1;
                    self.copies.replaced.push((path, twin));
                }
                // the place, the archive and what is known stay
                (Some(new), Outcome::OtherGone, Some(i)) => {
                    let old = &mut self.entries[i];
                    (old.path, old.files, old.small, old.missing) = (new.path, new.files, new.small, false);
                    self.given.lock().unwrap().remove(&path);
                    self.copies.replaced.push((twin, path));
                    changed = true;
                }
                (Some(new), ..) => changed |= self.insert(new),
                (None, ..) => {}
            }
        }
        if changed && let Err(e) = self.entries_changed() {
            eprintln!("{e}");
        }
    }

    /// What the last comparisons changed.
    pub fn take_copies(&mut self) -> Copies {
        std::mem::take(&mut self.copies)
    }

    pub fn sorting(&self) -> Sorting {
        self.sorting
    }

    pub fn sort(&mut self, sorting: Sorting) {
        self.sorting = sorting;
        sorting.sort(&mut self.entries);
    }

    /// Moves a video before the one that has place `to` in its part of the list, or after the last
    /// one. From now on the list is arranged by hand.
    pub fn move_to(&mut self, path: &Path, to: usize) {
        let Some(from) = self.index_of(path) else { return };
        let before = self.part(self.entries[from].archived).nth(to).map(|e| e.path.clone());
        if before.as_deref() == Some(path) {
            return;
        }
        let entry = self.entries.remove(from);
        let at = before.and_then(|p| self.index_of(&p)).unwrap_or(self.entries.len());
        self.entries.insert(at, entry);
        self.sorting.by = SortBy::Hand;
    }

    /// Adds an entry, or updates the one with the same path: `true` if there is something to read.
    fn insert(&mut self, entry: Entry) -> bool {
        let Some(old) = self.entries.iter_mut().find(|e| e.path == entry.path) else {
            self.given.lock().unwrap().remove(&entry.path);
            self.reveal.get_or_insert_with(|| entry.path.clone());
            self.entries.push(entry);
            return true;
        };
        let was_missing = std::mem::replace(&mut old.missing, entry.missing);
        if entry.missing || old.files == entry.files {
            return was_missing && !entry.missing;
        }
        self.given.lock().unwrap().remove(&entry.path);
        *old = Entry { archived: old.archived, ..entry };
        true
    }

    /// Takes a video off the list. Its files are not touched.
    pub fn remove(&mut self, path: &Path) {
        self.entries.retain(|e| e.path != path);
        self.waiting.retain(|e| e.path != path);
    }

    /// Takes off all the videos but the archived ones.
    pub fn empty(&mut self) {
        self.entries.retain(|e| e.archived);
        self.waiting.retain(|e| e.archived);
    }

    /// Puts a video aside, or brings it back among those being worked on.
    pub fn set_archived(&mut self, path: &Path, archived: bool) {
        if let Some(entry) = self.entries.iter_mut().chain(&mut self.waiting).find(|e| e.path == path) {
            entry.archived = archived;
        }
    }

    /// The files to remember of the archive, or of the list: also those still being compared.
    pub fn paths(&self, archived: bool) -> Vec<PathBuf> {
        self.entries.iter().chain(&self.waiting).filter(|e| e.archived == archived).map(|e| e.path.clone()).collect()
    }

    /// The archived videos, or the others.
    pub fn part(&self, archived: bool) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(move |e| e.archived == archived)
    }

    /// The video before (-1) or after (+1) one, in the same part of the list.
    pub fn adjacent(&self, path: &Path, step: isize) -> Option<&Entry> {
        let part: Vec<&Entry> = self.part(self.entries[self.index_of(path)?].archived).collect();
        let i = part.iter().position(|e| e.path == path)?;
        i.checked_add_signed(step).and_then(|j| part.get(j).copied())
    }

    /// The file could not be found.
    pub fn set_missing(&mut self, path: &Path) {
        if let Some(i) = self.index_of(path) {
            self.entries[i].missing = true;
        }
    }

    /// The missing video `old` is now the file `new`. The other videos gone from its folder are
    /// looked for beside `new`: often the whole folder was moved. Returns the old and new paths.
    pub fn relocate(&mut self, old: &Path, new: &Path) -> Result<Vec<(PathBuf, PathBuf)>, String> {
        let mut moved = vec![(old.to_path_buf(), listed_file(new)?)];
        if let (Some(from), Some(to)) = (old.parent(), new.parent()) {
            let beside = |e: &Entry| (e.path.clone(), to.join(e.path.file_name().unwrap_or_default()));
            let others = self.entries.iter().filter(|e| e.path != old && e.path.parent() == Some(from) && !e.path.is_file());
            moved.extend(others.map(beside).filter(|(_, new)| new.is_file()));
        }
        for (old, new) in &moved {
            let Some(i) = self.index_of(old) else { continue };
            let archived = self.entries.remove(i).archived;
            let listed = self.index_of(new).is_some();
            self.add(std::slice::from_ref(new))?;
            if !listed {
                self.set_archived(new, archived);
                if self.sorting.by == SortBy::Hand
                    && let Some(at) = self.index_of(new)
                {
                    // the place it had
                    self.entries[i..=at].rotate_right(1);
                }
            }
        }
        Ok(moved)
    }

    /// Looks whether the files are still there. In a thread, so a disk that does not answer (a
    /// camera being unplugged) blocks nothing.
    pub fn check(&mut self) {
        if self.present.is_some() || self.entries.is_empty() {
            return;
        }
        let paths: Vec<PathBuf> = self.entries.iter().map(|e| e.path.clone()).collect();
        let (sender, present) = mpsc::channel();
        let wake = Arc::clone(&self.wake);
        let spawned = thread::Builder::new().name("library-check".into()).spawn(move || {
            let _ = sender.send(paths.into_iter().map(|p| (p.is_file(), p)).collect());
            wake();
        });
        match spawned {
            Ok(_) => self.present = Some(present),
            Err(e) => eprintln!("the files of the list are not checked: {e}"),
        }
    }

    /// Marks the files that are gone; those that are back are read again.
    fn take_present(&mut self) {
        let Some(present) = &self.present else { return };
        let files = match present.try_recv() {
            Ok(files) => files,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Vec::new(),
        };
        self.present = None;
        let mut back = Vec::new();
        for (there, path) in files {
            match self.index_of(&path) {
                Some(i) if there && self.entries[i].missing => back.push(path),
                Some(i) if !there => self.entries[i].missing = true,
                _ => {}
            }
        }
        if !back.is_empty()
            && let Err(e) = self.add(&back)
        {
            eprintln!("{e}");
        }
    }

    /// Collects the durations and thumbnails that arrived in the meantime, and which files are gone.
    pub fn update(&mut self, ctx: &egui::Context) {
        self.take_present();
        self.take_compared();
        let mut headers = false;
        while let Ok(found) = self.found.try_recv() {
            match found {
                Found::Header(path, header) => {
                    if let Some(i) = self.index_of(&path) {
                        let entry = &mut self.entries[i];
                        entry.duration = header.duration.or(entry.duration);
                        entry.recorded = entry.recorded.or(header.recorded);
                        headers = true;
                    }
                }
                Found::Thumbnail(path, image) => {
                    if let Some(i) = self.index_of(&path) {
                        self.set_thumbnail(i, image, ctx);
                    }
                }
            }
        }
        if headers && matches!(self.sorting.by, SortBy::Date | SortBy::Duration) {
            self.sorting.sort(&mut self.entries);
        }
    }

    fn set_thumbnail(&mut self, i: usize, image: egui::ColorImage, ctx: &egui::Context) {
        if let Some(v) = self.entries.get_mut(i) {
            let name = format!("thumbnail {}", v.name());
            v.thumbnail = Some(ctx.load_texture(name, image, egui::TextureOptions::LINEAR));
        }
    }

    /// A thumbnail made by the player, which has the video open: it arrives before its turn here.
    pub fn give_thumbnail(&mut self, path: &Path, image: egui::ColorImage, ctx: &egui::Context) {
        if let Some(i) = self.index_of(path).filter(|i| self.entries[*i].thumbnail.is_none()) {
            self.given.lock().unwrap().insert(path.to_path_buf());
            self.set_thumbnail(i, image, ctx);
        }
    }

    pub fn index_of(&self, path: &Path) -> Option<usize> {
        self.entries.iter().position(|v| v.path == path)
    }
}

/// The video files of a folder, by name.
fn video_files(folder: &Path) -> std::io::Result<Files> {
    let mut files: Files = std::fs::read_dir(folder)?
        .filter_map(Result::ok)
        .filter(|v| v.file_type().is_ok_and(|t| t.is_file()))
        .filter(|v| is_video_name(&v.file_name().to_string_lossy()))
        .map(|v| (v.path(), v.metadata().map(|m| m.len()).unwrap_or(0)))
        .collect();
    files.sort();
    Ok(files)
}

/// The files of the video that `path` stands for (`listed_file`): two for a pair. Nothing if it
/// is not a video.
fn one_video(path: &Path) -> Result<Files, String> {
    if !path.extension().is_some_and(|e| VIDEOS.iter().any(|v| e.eq_ignore_ascii_case(v))) {
        return Ok(Files::new());
    }
    let main = listed_file(path)?;
    let size = |p: &Path| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    Ok(partner(&main).into_iter().chain([main]).map(|p| (p.clone(), size(&p))).collect())
}

/// The entries of the list, sorted by name.
fn make_entries(files: Files) -> Vec<Entry> {
    let mut entries = group(files);
    for e in &mut entries {
        e.small = proxy_path(&e.path).and_then(|p| std::fs::metadata(&p).ok().map(|m| (p, m.len())));
        // an empty size is also what a file that cannot be read has
        e.missing = e.bytes == 0 && !e.path.is_file();
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    entries
}

/// Duration and date of a video. Without a date inside, that of the file.
fn header(path: &Path) -> Header {
    let mut header = movie_header(path).unwrap_or_default();
    header.duration = header.duration.or_else(|| {
        let input = ffmpeg::format::input(path).ok()?;
        (input.duration() > 0).then(|| input.duration() as f64 / f64::from(ffmpeg::ffi::AV_TIME_BASE))
    });
    header.recorded = header.recorded.or_else(|| {
        let changed = std::fs::metadata(path).and_then(|m| m.modified()).ok()?;
        Some(changed.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64)
    });
    header
}

/// Duration and date written in the header of an MP4 file (box `moov`/`mvhd`), read with a few small
/// readings: opening the video with ffmpeg takes up to half a second when it is on a camera.
fn movie_header(path: &Path) -> Option<Header> {
    /// The dates count from 1904.
    const FROM_1904_TO_1970: i64 = 2_082_844_800;
    let file = File::open(path).ok()?;
    let (mut from, mut to) = (0, file.metadata().ok()?.len());
    for name in [b"moov", b"mvhd"] {
        (from, to) = find_box(&file, from, to, name)?;
    }
    // version and flags, two dates, units per second, duration: version 1 has 64-bit dates and duration
    let mut header = [0u8; 32];
    let n = header.len().min((to - from) as usize);
    file.read_exact_at(&mut header[..n], from).ok()?;
    let u32_at = |i: usize| u64::from(u32::from_be_bytes(header[i..i + 4].try_into().unwrap()));
    let u64_at = |i: usize| (u32_at(i) << 32) | u32_at(i + 4);
    let (created, scale, units) = match header[0] {
        0 => (u32_at(4), u32_at(12), u32_at(16)),
        1 => (u64_at(4), u32_at(20), u64_at(24)),
        _ => return None,
    };
    Some(Header {
        duration: (scale > 0 && units > 0).then(|| units as f64 / scale as f64),
        // zero, or a time counted from 1970 by mistake, is not a date
        recorded: i64::try_from(created).ok().map(|c| c - FROM_1904_TO_1970).filter(|c| *c > 0),
    })
}

/// Content of the first box `name` between `from` and `to`: where it starts and ends.
fn find_box(file: &File, mut from: u64, to: u64, name: &[u8; 4]) -> Option<(u64, u64)> {
    while from + 8 <= to {
        let mut head = [0u8; 16];
        let n = 16.min((to - from) as usize);
        file.read_exact_at(&mut head[..n], from).ok()?;
        let (start, size) = match u32::from_be_bytes(head[..4].try_into().unwrap()) {
            0 => (8, to - from),
            1 => (16, u64::from_be_bytes(head[8..].try_into().unwrap())),
            size => (8, u64::from(size)),
        };
        if size < start || size > to - from {
            return None;
        }
        if &head[4..8] == name {
            return Some((from + start, from + size));
        }
        from += size;
    }
    None
}

/// Starts the thread that reads the missing durations, then makes the missing thumbnails.
fn read_in_background(
    entries: &[Entry],
    order: Order,
    given: &Arc<Mutex<HashSet<PathBuf>>>,
    wake: &Arc<dyn Fn() + Send + Sync>,
) -> Result<Receiver<Found>, String> {
    let (sender, found) = mpsc::channel();
    let (given, wake) = (Arc::clone(given), Arc::clone(wake));
    let without = |lacks: fn(&Entry) -> bool| -> Vec<PathBuf> {
        let mut paths: Vec<PathBuf> = entries.iter().filter(|e| !e.missing && lacks(e)).map(|e| e.path.clone()).collect();
        if order == Order::NewestFirst {
            paths.reverse();
        }
        paths
    };
    let durations = without(|e| e.duration.is_none());
    let thumbnails = without(|e| e.thumbnail.is_none());
    thread::Builder::new()
        .name("library".into())
        .spawn(move || {
            for p in durations {
                let header = header(&p);
                if sender.send(Found::Header(p, header)).is_err() {
                    return; // library closed
                }
                wake();
            }
            let mut turn = None;
            for p in thumbnails {
                if given.lock().unwrap().contains(&p) {
                    continue;
                }
                match thumbnail::make(&p, &mut turn) {
                    Ok(image) => {
                        if sender.send(Found::Thumbnail(p, image)).is_err() {
                            return;
                        }
                        wake();
                    }
                    Err(e) => eprintln!("thumbnail of {}: {e}", p.display()),
                }
            }
        })
        .map_err(|e| tr!("error-durations-thread", error = e.to_string()))?;
    Ok(found)
}

/// Makes the entries from the video files of a folder: the two files of a 5.7K pair
/// become one entry; a file whose partner is missing stays an entry of its own.
fn group(files: Vec<(PathBuf, u64)>) -> Vec<Entry> {
    let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let names: HashSet<String> = files.iter().map(|(p, _)| name(p)).collect();
    let mut second: HashMap<String, (PathBuf, u64)> = HashMap::new();
    let mut entries = Vec::new();
    for (path, bytes) in files {
        let n = name(&path);
        match pair_part(&n) {
            Some((1, main)) if names.contains(&main) => {
                second.insert(main, (path, bytes));
            }
            _ => {
                let date = date_from_name(&n);
                entries.push(Entry {
                recorded: date.as_ref().and_then(FileDate::seconds),
                date,
                files: vec![(path.clone(), bytes)],
                small: None,
                path,
                bytes,
                duration: None,
                thumbnail: None,
                missing: false,
                archived: false,
                });
            }
        }
    }
    for e in &mut entries {
        if let Some((path, bytes)) = second.remove(&e.name()) {
            e.bytes += bytes;
            e.files.insert(0, (path, bytes));
        }
    }
    entries
}

/// "VID_20250304_160430_00_012.insv" → 4 March 2025, 16:04.
fn date_from_name(name: &str) -> Option<FileDate> {
    let mut parts = name.split('_').skip(1);
    let (d, t) = (parts.next()?, parts.next()?);
    let numeric = |s: &str, n| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    if !numeric(d, 8) || !numeric(t, 6) {
        return None;
    }
    Some(FileDate {
        year: d[0..4].into(),
        month: d[4..6].into(),
        day: d[6..8].into(),
        time: format!("{}:{}", &t[0..2], &t[2..4]),
        second: t[4..6].into(),
    })
}

/// Human-readable size: "937 MB", "1,2 GB" (decimal separator of the language).
pub fn format_size(bytes: u64) -> String {
    let mb = bytes as f64 / 1e6;
    if mb >= 1000.0 {
        format!("{} GB", crate::i18n::decimal(mb / 1000.0, 1))
    } else {
        format!("{mb:.0} MB")
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn date_from_file_name() {
        crate::i18n::select_italian_for_tests();
        let date = date_from_name("VID_20250304_160430_00_012.insv").map(|d| d.text());
        assert_eq!(date.as_deref(), Some("04/03/2025 16:04"));
        assert!(date_from_name("VID_altro.insv").is_none());
        let seconds = |name| date_from_name(name).and_then(|d| d.seconds());
        assert_eq!(seconds("VID_20250304_160430_00_012.insv"), Some(1_741_104_270));
        assert_eq!(seconds("VID_20240229_000001_00_012.insv"), Some(1_709_164_801));
    }

    /// The duration in the header, in both its versions, after a box with a 64-bit size.
    #[test]
    fn duration_from_the_header() {
        let path = std::env::temp_dir().join(format!("gyrex_mvhd_{}", std::process::id()));
        let mp4_box = |name: &[u8], data: &[u8]| [&(data.len() as u32 + 8).to_be_bytes()[..], name, data].concat();
        let write = |mvhd: &[u8]| {
            let mut f = mp4_box(b"ftyp", b"isom");
            f.extend([&1u32.to_be_bytes()[..], b"mdat", &21u64.to_be_bytes(), b"video"].concat());
            f.extend(mp4_box(b"moov", &[mp4_box(b"free", b""), mp4_box(b"mvhd", mvhd)].concat()));
            f.extend(b"other data at the end");
            std::fs::write(&path, f).unwrap();
        };
        let words = |w: &[u32]| w.iter().flat_map(|x| x.to_be_bytes()).collect::<Vec<u8>>();
        let found = |duration, recorded| Some(Header { duration, recorded });
        write(&words(&[0, 2_082_844_807, 7, 1000, 12_500, 0, 0]));
        assert_eq!(movie_header(&path), found(Some(12.5), Some(7)));
        write(&words(&[1 << 24, 0, 7, 0, 7, 1000, 1, 0, 0]));
        assert_eq!(movie_header(&path), found(Some((1u64 << 32) as f64 / 1000.0), None));
        write(&words(&[0, 7, 7, 0, 12_500, 0, 0]));
        assert_eq!(movie_header(&path), found(None, None));
        std::fs::write(&path, b"not a video at all, just some text").unwrap();
        assert_eq!(movie_header(&path), None);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn pair_names() {
        assert_eq!(pair_part("VID_20231218_150323_00_022.insv"), Some((0, "VID_20231218_150323_00_022.insv".into())));
        assert_eq!(pair_part("VID_20231218_150323_10_022.insv"), Some((1, "VID_20231218_150323_00_022.insv".into())));
        assert_eq!(pair_part("VID_altro.insv"), None);
        assert_eq!(pair_part("LRV_20231218_150323_01_022.lrv"), None);
    }

    /// The two files of a pair make one entry, the `_10_` first; a half alone stays.
    #[test]
    fn pairs_grouped() {
        let root = std::env::temp_dir().join(format!("gyrex_pairs_{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let p = |n: &str| root.join(n);
        let files = vec![
            (p("VID_20231218_150323_00_022.insv"), 100),
            (p("VID_20231218_150323_10_022.insv"), 90),
            (p("VID_20250304_160430_00_012.insv"), 50),
            (p("VID_20250304_170000_10_013.insv"), 40),
        ];
        let mut entries = group(files);
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].name(), "VID_20231218_150323_00_022.insv");
        assert_eq!(entries[0].bytes, 190);
        assert_eq!(entries[0].files, vec![(p("VID_20231218_150323_10_022.insv"), 90), (p("VID_20231218_150323_00_022.insv"), 100)]);
        assert_eq!(entries[1].files.len(), 1);
        assert_eq!(entries[2].name(), "VID_20250304_170000_10_013.insv");

        // on disk: the `_10_` file stands for the `_00_` one, when it exists
        std::fs::write(p("VID_20231218_150323_00_022.insv"), b"a").unwrap();
        std::fs::write(p("VID_20231218_150323_10_022.insv"), b"b").unwrap();
        std::fs::write(p("VID_20250304_170000_10_013.insv"), b"c").unwrap();
        assert_eq!(main_file(&p("VID_20231218_150323_10_022.insv")), p("VID_20231218_150323_00_022.insv"));
        assert_eq!(partner(&p("VID_20231218_150323_00_022.insv")), Some(p("VID_20231218_150323_10_022.insv")));
        assert_eq!(main_file(&p("VID_20250304_170000_10_013.insv")), p("VID_20250304_170000_10_013.insv"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn readable_size() {
        crate::i18n::select_italian_for_tests();
        assert_eq!(format_size(937_000_000), "937 MB");
        assert_eq!(format_size(1_234_000_000), "1,2 GB");
    }
}

#[cfg(test)]
mod test_folder {
    use super::*;

    /// An empty folder of its own for a test.
    fn test_folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("gyrex-{name}-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn names(l: &Library) -> Vec<String> {
        l.entries.iter().map(Entry::name).collect()
    }

    /// Videos of different folders in one list, by date; files and folders, nothing twice.
    #[test]
    fn a_list_from_many_folders() {
        let root = test_folder("list");
        let (a, b) = (root.join("a"), root.join("b"));
        for f in [&a, &b] {
            std::fs::create_dir_all(f).unwrap();
        }
        let write = |p: PathBuf| {
            std::fs::write(&p, b"video").unwrap();
            p
        };
        let march = write(a.join("VID_20250304_153759_00_011.insv"));
        write(a.join("LRV_20250304_153759_01_011.insv"));
        let february = write(b.join("VID_20250201_100000_00_001.insv"));
        // a pair, whose first file has the same name as one of the other folder
        write(b.join("VID_20250304_153759_00_011.insv"));
        let front = write(b.join("VID_20250304_153759_10_011.insv"));
        let mp4 = write(b.join("flat.mp4"));
        let text = write(b.join("notes.txt"));

        let mut l = Library::new(Order::OldestFirst, || {});
        assert_eq!(l.add(std::slice::from_ref(&march)), Ok(1));
        assert_eq!(l.add(&[text]), Ok(0));
        assert_eq!(l.entries.len(), 1);
        // the other folder, then again by its files
        assert_eq!(l.add(std::slice::from_ref(&b)), Ok(2));
        assert_eq!(l.add(&[front, february.clone(), mp4]), Ok(3));
        assert_eq!(
            names(&l),
            ["VID_20250201_100000_00_001.insv", "VID_20250304_153759_00_011.insv", "VID_20250304_153759_00_011.insv", "flat.mp4"]
        );
        assert_eq!((l.entries[1].files.len(), l.entries[2].files.len()), (1, 2));
        assert_eq!(l.entries[1].path, march);

        // off the list, not off the disk
        l.remove(&february);
        assert_eq!(l.entries.len(), 3);
        assert!(february.is_file());
        assert_eq!(l.add(std::slice::from_ref(&february)), Ok(1));
        assert_eq!(l.entries.len(), 4);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// A small copy chosen by itself gives its video, once; without the video it does not go in.
    #[test]
    fn small_copies_are_never_listed() {
        let root = test_folder("small");
        let write = |name: &str| {
            let p = root.join(name);
            std::fs::write(&p, name).unwrap();
            p
        };
        let x2 = (write("LRV_20250304_153759_01_011.insv"), write("VID_20250304_153759_00_011.insv"));
        let x3 = (write("LRV_20250304_162000_11_015.lrv"), write("VID_20250304_162000_00_015.insv"));
        write("VID_20250304_162000_10_015.insv");
        let alone = [write("LRV_20250304_170000_01_016.insv"), write("LRV_other.lrv")];

        let mut l = Library::new(Order::OldestFirst, || {});
        assert_eq!(l.add(&[x2.0.clone(), x3.0.clone()]), Ok(2));
        assert_eq!(l.entries.iter().map(|e| e.path.clone()).collect::<Vec<_>>(), [x2.1.clone(), x3.1.clone()]);
        assert_eq!(l.entries[1].files.len(), 2);
        // archived, then the whole folder and the small copy again: still one row, in its place
        l.set_archived(&x2.1, true);
        assert_eq!(l.add(std::slice::from_ref(&root)), Ok(2));
        assert_eq!(l.add(std::slice::from_ref(&x2.0)), Ok(1));
        assert_eq!((l.entries.len(), l.part(true).count()), (2, 1));
        // alone: left out, but the others go in
        l.empty();
        assert!(l.add(&[alone[0].clone(), alone[1].clone(), x3.0.clone()]).is_err());
        assert_eq!(l.entries.len(), 2);
        // a video that was moved is not found in a small copy
        assert!(l.relocate(&x3.1, &alone[0]).is_err());
        assert_eq!(l.entries.len(), 2);
        std::fs::remove_dir_all(&root).unwrap();
        // the disk is away: the row waits for the video
        assert_eq!(l.add(std::slice::from_ref(&x2.0)), Ok(1));
        assert_eq!((l.entries.len(), l.entries[l.index_of(&x2.1).unwrap()].missing), (2, true));
    }

    /// The archive: apart from the others, kept when the list is emptied or a folder added again.
    #[test]
    fn archived_videos_stay_apart() {
        let folder = test_folder("archive");
        let path = |n: usize| folder.join(format!("VID_{n}.insv"));
        for n in 1..=4 {
            std::fs::write(path(n), b"video").unwrap();
        }
        let mut l = Library::new(Order::OldestFirst, || {});
        l.add(std::slice::from_ref(&folder)).unwrap();
        l.set_archived(&path(2), true);
        l.set_archived(&path(4), true);
        // even if the file has changed
        std::fs::write(path(2), b"longer video").unwrap();
        assert_eq!(l.add(std::slice::from_ref(&folder)), Ok(4));
        let part = |l: &Library, archived| l.part(archived).map(Entry::name).collect::<Vec<_>>();
        assert_eq!(part(&l, false), ["VID_1.insv", "VID_3.insv"]);
        assert_eq!(part(&l, true), ["VID_2.insv", "VID_4.insv"]);
        // next and previous stay in their part
        let next = |l: &Library, n, step| l.adjacent(&path(n), step).map(Entry::name);
        assert_eq!(next(&l, 1, 1).as_deref(), Some("VID_3.insv"));
        assert_eq!(next(&l, 3, 1), None);
        assert_eq!(next(&l, 4, -1).as_deref(), Some("VID_2.insv"));
        l.set_archived(&path(2), false);
        l.empty();
        assert_eq!(names(&l), ["VID_4.insv"]);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// Sorted by each property, both ways; what is not known goes last. Then by hand.
    #[test]
    fn sorted_and_by_hand() {
        let folder = test_folder("sorted");
        for (name, bytes) in [("VID_20250102_100000_00_002.insv", 30), ("VID_20250101_100000_00_003.insv", 10), ("trip.insv", 20)] {
            std::fs::write(folder.join(name), vec![0u8; bytes]).unwrap();
        }
        let mut l = Library::new(Order::OldestFirst, || {});
        l.add(std::slice::from_ref(&folder)).unwrap();
        // "3", "2" or "t"
        let shown = |l: &Library| names(l).iter().map(|n| n.trim_end_matches(".insv").replace("trip", "t").pop().unwrap()).collect::<String>();
        for (name, duration) in [("VID_20250102_100000_00_002.insv", 5.0), ("VID_20250101_100000_00_003.insv", 9.0)] {
            let i = l.index_of(&folder.join(name)).unwrap();
            l.entries[i].duration = Some(duration);
        }
        for (by, up, down) in [
            (SortBy::Name, "32t", "t23"),
            (SortBy::Date, "32t", "23t"),
            (SortBy::Duration, "23t", "32t"),
            (SortBy::Size, "3t2", "2t3"),
        ] {
            for (descending, expected) in [(false, up), (true, down)] {
                l.sort(Sorting { by, descending });
                assert_eq!(shown(&l), expected, "{by:?} {descending}");
            }
        }
        l.sort(Sorting::default());
        l.move_to(&folder.join("trip.insv"), 0);
        assert_eq!((shown(&l).as_str(), l.sorting().by), ("t32", SortBy::Hand));
        l.move_to(&folder.join("trip.insv"), 2);
        assert_eq!(shown(&l), "3t2");
        l.move_to(&folder.join("VID_20250101_100000_00_003.insv"), 3);
        assert_eq!(shown(&l), "t23");
        // a new video goes at the end, one found elsewhere keeps its place
        std::fs::write(folder.join("VID_1.insv"), b"video").unwrap();
        l.add(std::slice::from_ref(&folder)).unwrap();
        assert_eq!(shown(&l), "t231");
        std::fs::rename(folder.join("VID_20250102_100000_00_002.insv"), folder.join("b7.insv")).unwrap();
        l.relocate(&folder.join("VID_20250102_100000_00_002.insv"), &folder.join("b7.insv")).unwrap();
        assert_eq!(shown(&l), "t731");
        // places count within the archive or the list
        l.set_archived(&folder.join("b7.insv"), true);
        l.move_to(&folder.join("VID_1.insv"), 1);
        assert_eq!(l.part(false).map(Entry::name).collect::<Vec<_>>(), ["trip.insv", "VID_1.insv", "VID_20250101_100000_00_003.insv"]);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// A folder that was moved: finding one of its videos finds the others.
    #[test]
    fn a_moved_folder_is_found_again() {
        let root = test_folder("moved");
        let (from, to, elsewhere) = (root.join("from"), root.join("to"), root.join("elsewhere"));
        for f in [&from, &elsewhere] {
            std::fs::create_dir_all(f).unwrap();
        }
        for p in [from.join("VID_1.insv"), from.join("VID_2.insv"), from.join("VID_3.insv"), elsewhere.join("VID_4.insv")] {
            std::fs::write(p, b"video").unwrap();
        }
        let mut l = Library::new(Order::OldestFirst, || {});
        l.add(&[from.clone(), elsewhere.clone()]).unwrap();
        l.set_archived(&from.join("VID_2.insv"), true);
        std::fs::rename(&from, &to).unwrap();
        // one also has a new name, one is gone
        std::fs::rename(to.join("VID_1.insv"), to.join("trip.insv")).unwrap();
        std::fs::remove_file(to.join("VID_3.insv")).unwrap();
        // the others are not known to be missing yet
        l.set_missing(&from.join("VID_1.insv"));
        let moved = l.relocate(&from.join("VID_1.insv"), &to.join("trip.insv")).unwrap();
        assert_eq!(moved.len(), 2);
        let list: Vec<_> = l.entries.iter().map(|e| (e.path.clone(), e.missing, e.archived)).collect();
        assert_eq!(
            list,
            [
                (to.join("VID_2.insv"), false, true),
                (from.join("VID_3.insv"), false, false),
                (elsewhere.join("VID_4.insv"), false, false),
                (to.join("trip.insv"), false, false),
            ]
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// What is known of a video stays when others are added; a file that goes is marked, and
    /// read again when it is back.
    #[test]
    fn files_that_go_and_come_back() {
        let folder = test_folder("missing");
        let (a, b) = (folder.join("VID_a.insv"), folder.join("VID_b.insv"));
        std::fs::write(&a, b"a").unwrap();
        let (send, woken) = mpsc::channel();
        let ctx = egui::Context::default();
        let mut l = Library::new(Order::OldestFirst, move || {
            let _ = send.send(());
        });
        // as at startup: a file of the last session is no longer there
        assert_eq!(l.add(&[a.clone(), b.clone()]), Ok(2));
        assert_eq!(l.entries.iter().map(|e| e.missing).collect::<Vec<_>>(), [false, true]);
        l.entries[0].duration = Some(7.0);
        let check = |l: &mut Library| {
            l.check();
            // the headers of the files wake it too
            while l.present.is_some() {
                woken.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
                l.update(&ctx);
            }
            l.entries.iter().map(|e| e.missing).collect::<Vec<_>>()
        };
        std::fs::write(&b, b"back").unwrap();
        assert_eq!(check(&mut l), [false, false]);
        assert_eq!((l.entries[0].duration, l.entries[1].bytes), (Some(7.0), 4));
        std::fs::remove_file(&a).unwrap();
        assert_eq!(check(&mut l), [true, false]);
        // the same file again: nothing is lost
        std::fs::write(&a, b"a").unwrap();
        assert_eq!(check(&mut l), [false, false]);
        assert_eq!(l.entries[0].duration, Some(7.0));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// Copies in other folders are left out; other videos with the same name and size are not.
    #[test]
    fn copies_are_left_out() {
        let root = test_folder("same");
        let path = |folder: &str, name: &str| root.join(folder).join(name);
        let write = |folder: &str, name: &str, content: &str| {
            std::fs::create_dir_all(root.join(folder)).unwrap();
            std::fs::write(path(folder, name), content).unwrap();
        };
        for folder in ["a", "b"] {
            write(folder, "VID_1.insv", "first");
            write(folder, "VID_2.insv", "second");
            write(folder, "flat.mp4", folder);
            write(folder, "VID_20250304_153759_00_011.insv", "back");
            // only the second file of the pair differs
            write(folder, "VID_20250304_153759_10_011.insv", folder);
        }
        write("b", "VID_1 again.insv", "first");
        let (send, woken) = mpsc::channel();
        let ctx = egui::Context::default();
        let mut l = Library::new(Order::OldestFirst, move || {
            let _ = send.send(());
        });
        let settle = |l: &mut Library| {
            while !l.waiting.is_empty() {
                woken.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
                l.update(&ctx);
            }
            l.take_copies()
        };
        l.add(&[root.join("a"), path("a", "flat.mp4")]).unwrap();
        l.set_archived(&path("a", "VID_2.insv"), true);
        assert!(l.waiting.is_empty());
        assert_eq!(l.add(&[root.join("b"), path("b", "flat.mp4"), path("b", "VID_1.insv")]), Ok(6));
        assert_eq!(l.entries.len(), 5);
        // remembered, if the app is closed now
        assert_eq!(l.paths(false).len() + l.paths(true).len(), 9);
        let copies = settle(&mut l);
        assert_eq!(copies.left_out, 2);
        assert_eq!(copies.replaced, ["VID_1.insv", "VID_2.insv"].map(|n| (path("b", n), path("a", n))));
        let of = |l: &Library, folder: &str| l.entries.iter().filter(|e| e.path.starts_with(root.join(folder))).count();
        assert_eq!((of(&l, "a"), of(&l, "b")), (4, 3));
        assert_eq!(l.take_copies(), Copies::default());

        // the listed file is gone: its copy takes its place, in the archive
        std::fs::remove_file(path("a", "VID_2.insv")).unwrap();
        l.add(&[path("b", "VID_2.insv")]).unwrap();
        let copies = settle(&mut l);
        assert_eq!(copies, Copies { left_out: 0, replaced: vec![(path("a", "VID_2.insv"), path("b", "VID_2.insv"))] });
        let archived: Vec<_> = l.part(true).map(|e| (e.path.clone(), e.missing)).collect();
        assert_eq!(archived, [(path("b", "VID_2.insv"), false)]);

        // missing since the start, so of unknown size; back after its copy was added
        std::fs::remove_file(path("a", "VID_1.insv")).unwrap();
        l.empty();
        l.add(&[path("a", "VID_1.insv"), path("b", "VID_1.insv")]).unwrap();
        assert_eq!((l.part(false).count(), l.waiting.len()), (2, 0));
        write("a", "VID_1.insv", "first");
        l.check();
        while l.part(false).count() > 1 {
            woken.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
            l.update(&ctx);
        }
        assert_eq!(l.paths(false), [path("b", "VID_1.insv")]);
        assert_eq!(l.take_copies().left_out, 1);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn small_copy_by_name() {
        let folder = std::env::temp_dir().join(format!("gyrex-proxy-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let p = |name: &str| folder.join(name);
        std::fs::write(p("LRV_20250304_160430_01_012.insv"), b"a").unwrap();
        assert_eq!(proxy_path(&p("VID_20250304_160430_00_012.insv")), Some(p("LRV_20250304_160430_01_012.insv")));
        // as the X4 and the X3 write it
        std::fs::write(p("LRV_20250304_161500_01_014.lrv"), b"a").unwrap();
        std::fs::write(p("LRV_20250304_162000_11_015.lrv"), b"a").unwrap();
        assert_eq!(proxy_path(&p("VID_20250304_161500_00_014.insv")), Some(p("LRV_20250304_161500_01_014.lrv")));
        assert_eq!(proxy_path(&p("VID_20250304_162000_00_015.insv")), Some(p("LRV_20250304_162000_11_015.lrv")));
        // a pair is imported with its small copy, which goes first
        std::fs::write(p("VID_20250304_162000_00_015.insv"), b"back").unwrap();
        std::fs::write(p("VID_20250304_162000_10_015.insv"), b"front").unwrap();
        let entries = make_entries(video_files(&folder).unwrap());
        assert_eq!(entries.len(), 1);
        let names = ["LRV_20250304_162000_11_015.lrv", "VID_20250304_162000_10_015.insv", "VID_20250304_162000_00_015.insv"];
        assert_eq!(entries[0].to_import(true).into_iter().map(|(f, _)| f).collect::<Vec<_>>(), names.map(p));
        // the second file of a pair, another recording, a renamed video
        assert_eq!(proxy_path(&p("VID_20250304_160430_10_012.insv")), None);
        assert_eq!(proxy_path(&p("VID_20250304_160737_00_013.insv")), None);
        assert_eq!(proxy_path(&p("VID_example.insv")), None);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// `GYREX_FOLDER=... cargo test library_folder -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn library_folder() {
        ffmpeg::init().unwrap();
        let folder = std::env::var("GYREX_FOLDER").expect("missing GYREX_FOLDER");
        let start = std::time::Instant::now();
        let mut lib = Library::read(Path::new(&folder), Order::NewestFirst, || {}).unwrap();
        let mut first = None;
        let mut durations = None;
        while lib.entries.iter().any(|v| v.thumbnail.is_none()) && start.elapsed().as_secs() < 60 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            lib.update(&egui::Context::default());
            if durations.is_none() && lib.entries.iter().all(|v| v.duration.is_some()) {
                durations = Some(start.elapsed());
            }
            if first.is_none() && lib.entries.iter().rev().take(5).all(|v| v.thumbnail.is_some()) {
                first = Some(start.elapsed());
            }
        }
        println!("{} videos: durations {durations:?}, newest five thumbnails {first:?}, all {:?}", lib.entries.len(), start.elapsed());
        for v in lib.entries.iter().step_by(4) {
            let input = ffmpeg::format::input(&v.path).unwrap();
            let slow = input.duration() as f64 / f64::from(ffmpeg::ffi::AV_TIME_BASE);
            assert!((v.duration.unwrap() - slow).abs() < 0.1, "{}: {:?}, ffmpeg {slow}", v.name(), v.duration);
        }
    }
}
