//! Export of all the videos of the list in 360, one after the other. It has a thread of its own, which
//! starts an `Exporter` for each video: one that fails does not stop the others.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eframe::egui_wgpu::wgpu;
use ffmpeg_next as ffmpeg;

use super::job::{Exporter, Outcome, Progress};
use super::{Codec, Engine, Format, Framing, Job, Quality, light, needs_h265, spherical, spherical_size};
use crate::insta360::stabilization::{Mode, Stabilizer};
use crate::insta360::trailer::Trailer;
use crate::media::video;
use crate::tr;

/// How often the export in progress is looked at.
const LOOK_EVERY: Duration = Duration::from_millis(200);
/// How often a disk that went away is looked for.
const LOOK_FOR_DISK: Duration = Duration::from_secs(3);
/// How many times a video is tried in all, if its disk goes away each time.
const TRIES: u32 = 3;

/// The choices, the same for all the videos.
#[derive(Clone, Debug)]
pub struct Choices {
    /// `None` = each file next to its video.
    pub folder: Option<PathBuf>,
    /// As large as each video, otherwise 4K at most.
    pub original_size: bool,
    /// Also a light copy of each file.
    pub light: bool,
    pub codec: Codec,
    pub quality: Quality,
    pub engine: Engine,
    pub stabilization: Mode,
    /// Also the videos already exported.
    pub redo: bool,
    /// Videos of the list that are not wanted.
    pub left_out: HashSet<PathBuf>,
}

impl Choices {
    /// Codec of a file of this size.
    fn codec(&self, size: [u32; 2]) -> Codec {
        if needs_h265(self.engine, size) { Codec::H265 } else { self.codec }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Status {
    Waiting,
    Running,
    Done {
        bytes: u64,
        /// `false` if the video has no gyroscope data.
        stabilized: bool,
    },
    /// Exported before, in the same way.
    AlreadyThere,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct Item {
    pub video: PathBuf,
    output: PathBuf,
    /// Size of the file to make, and seconds of the video: known when its turn to be checked comes.
    size: [u32; 2],
    seconds: f64,
    /// The file is there already, and only its light copy is missing.
    light_only: bool,
    /// Exports that failed.
    tries: u32,
    pub status: Status,
}

/// How it is going, read by the window at every repaint.
#[derive(Clone, Debug)]
pub struct State {
    pub items: Vec<Item>,
    /// The export in progress.
    pub current: Option<Progress>,
    /// Waiting for a disk to come back.
    pub disk_away: bool,
    /// Seconds of video exported, and the time they took.
    exported: f64,
    took: Duration,
    pub over: bool,
}

impl State {
    pub fn count(&self, what: impl Fn(&Status) -> bool) -> usize {
        self.items.iter().filter(|i| what(&i.status)).count()
    }

    /// How much of the video in progress is exported, 0..1.
    pub fn fraction(&self) -> f64 {
        let Some(p) = self.current.as_ref().filter(|p| p.frames_total > 0) else { return 0.0 };
        (p.frames_done as f64 / p.frames_total as f64).min(1.0)
    }

    /// Estimated seconds left for all the videos (`None` while the speed is not known yet).
    pub fn seconds_left(&self) -> Option<f64> {
        let seconds = |status| self.items.iter().filter(|i| i.status == status).map(|i| i.seconds).sum::<f64>();
        let current = seconds(Status::Running);
        let done = self.exported + current * self.fraction();
        let left = seconds(Status::Waiting) + current * (1.0 - self.fraction());
        let elapsed = (self.took + self.current.as_ref().map_or(Duration::ZERO, |p| p.elapsed())).as_secs_f64();
        (done > 2.0 && elapsed > 5.0).then(|| left * elapsed / done)
    }
}

/// The export of all the videos, in progress or over. Dropping it stops it and waits for its thread.
pub struct Batch {
    state: Arc<Mutex<State>>,
    cancel: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Batch {
    /// Starts exporting `videos`, all those of the list: `choices` tells which ones to leave out. `wake` is called whenever something changes.
    pub fn start(
        videos: Vec<PathBuf>,
        choices: Choices,
        device: wgpu::Device,
        queue: wgpu::Queue,
        wake: impl Fn() + Clone + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let item = |(video, output)| Item { video, output, size: [0; 2], seconds: 0.0, light_only: false, tries: 0, status: Status::Waiting };
        let items = files(videos, &choices).into_iter().map(item).collect();
        let state = State { items, current: None, disk_away: false, exported: 0.0, took: Duration::ZERO, over: false };
        let (state, cancel) = (Arc::new(Mutex::new(state)), Arc::new(AtomicBool::new(false)));
        let worker = Worker { state: Arc::clone(&state), cancel: Arc::clone(&cancel), choices, device, queue, wake };
        let thread = thread::Builder::new()
            .name("batch".into())
            .spawn(move || {
                worker.run();
                worker.update(|s| s.over = true);
            })
            .map_err(|e| tr!("error-export-thread", error = e.to_string()))?;
        Ok(Self { state, cancel, thread: Some(thread) })
    }

    pub fn state(&self) -> State {
        self.state.lock().unwrap().clone()
    }

    pub fn is_over(&self) -> bool {
        self.state.lock().unwrap().over
    }

    /// Asks to stop; the videos already exported stay.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Drop for Batch {
    fn drop(&mut self) {
        self.cancel();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The videos to export, each with its file. The names do not depend on which videos are left out: two with
/// the same name, exported at different times, would otherwise get the same file.
fn files(videos: Vec<PathBuf>, choices: &Choices) -> Vec<(PathBuf, PathBuf)> {
    let outputs = outputs(&videos, choices.folder.as_deref());
    videos.into_iter().zip(outputs).filter(|(video, _)| !choices.left_out.contains(video)).collect()
}

/// The files to write, `NAME_360.mp4` as in the Export window. In one folder, videos with the same name
/// from different folders get different files.
fn outputs(videos: &[PathBuf], folder: Option<&Path>) -> Vec<PathBuf> {
    let mut taken = HashSet::new();
    let output = |video: &PathBuf| {
        let stem = video.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "video".into());
        let file = |name: String| folder.map_or_else(|| video.with_file_name(&name), |f| f.join(&name));
        let mut path = file(format!("{stem}_360.mp4"));
        let mut n = 2;
        while !taken.insert(path.clone()) {
            path = file(format!("{stem}_{n}_360.mp4"));
            n += 1;
        }
        path
    };
    videos.iter().map(output).collect()
}

/// What the thread works with.
struct Worker<W> {
    state: Arc<Mutex<State>>,
    cancel: Arc<AtomicBool>,
    choices: Choices,
    device: wgpu::Device,
    queue: wgpu::Queue,
    wake: W,
}

impl<W: Fn() + Clone + Send + Sync + 'static> Worker<W> {
    fn update(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.state.lock().unwrap());
        (self.wake)();
    }

    fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Checks all the videos first, so that the time left counts only those to export; then exports them.
    fn run(&self) {
        let mut items = self.state.lock().unwrap().items.clone();
        for (i, item) in items.iter_mut().enumerate() {
            if self.stopped() {
                return;
            }
            // one that cannot be read is tried again when its turn comes: its disk may be back
            item.status = self.check(item).unwrap_or(Status::Waiting);
            self.update(|s| s.items[i] = item.clone());
        }
        while let Some(i) = self.next(&items) {
            let item = &mut items[i];
            self.update(|s| s.items[i].status = Status::Running);
            item.status = self.export(item).unwrap_or_else(|e| self.failed(item, e));
            self.update(|s| {
                let took = s.current.take().map_or(Duration::ZERO, |p| p.elapsed());
                if matches!(item.status, Status::Done { .. }) {
                    s.exported += item.seconds;
                    s.took += took;
                }
                s.items[i] = item.clone();
            });
        }
    }

    /// The next video to export: the first whose disks answer. If there is none left but those whose disk
    /// went away, waits for it to come back. `None` when they are finished, or if stopped.
    fn next(&self, items: &[Item]) -> Option<usize> {
        while !self.stopped() && items.iter().any(|i| i.status == Status::Waiting) {
            let next = items.iter().position(|i| i.status == Status::Waiting && is_there(i));
            self.update(|s| s.disk_away = next.is_none());
            if next.is_some() {
                return next;
            }
            self.pause();
        }
        None
    }

    /// What becomes of a video that failed: if its disk went away it waits to be exported again.
    fn failed(&self, item: &mut Item, error: String) -> Status {
        self.update(|s| s.current = None);
        item.tries += 1;
        // the system can take a moment to see that a disk is gone
        let away = !is_there(item);
        let going_on = self.pause();
        if going_on && item.tries < TRIES && (away || !is_there(item)) { Status::Waiting } else { Status::Failed(error) }
    }

    /// A few seconds. `false` if stopped meanwhile.
    fn pause(&self) -> bool {
        let end = Instant::now() + LOOK_FOR_DISK;
        while Instant::now() < end && !self.stopped() {
            thread::sleep(LOOK_EVERY);
        }
        !self.stopped()
    }

    /// Reads size and length of a video, and whether it is to be exported (`Waiting`).
    fn check(&self, item: &mut Item) -> Result<Status, String> {
        let (size, seconds) = video::size_and_duration(&item.video)?;
        (item.size, item.seconds) = (spherical_size(self.choices.original_size, size), seconds);
        let full = self.check_file(&item.output, item.size, seconds)?;
        if !self.choices.light {
            return Ok(full);
        }
        let light = self.check_file(&light::path_for(&item.output), light::size_for(item.size), seconds)?;
        item.light_only = full == Status::AlreadyThere;
        Ok(match (full, light) {
            (Status::Failed(e), _) | (_, Status::Failed(e)) => Status::Failed(e),
            (Status::AlreadyThere, Status::AlreadyThere) => Status::AlreadyThere,
            _ => Status::Waiting,
        })
    }

    /// Whether `file`, to be of `size` and to last `seconds`, is to be made.
    fn check_file(&self, file: &Path, size: [u32; 2], seconds: f64) -> Result<Status, String> {
        Ok(if matches!(file.try_exists(), Ok(false)) {
            Status::Waiting
        } else if !spherical::made_by_gyrex(file).map_err(|e| tr!("error-open-file", error = e.to_string()))? {
            Status::Failed(tr!("batch-not-ours"))
        } else if !self.choices.redo && is_up_to_date(file, size, seconds, self.choices.stabilization) {
            Status::AlreadyThere
        } else {
            Status::Waiting
        })
    }

    /// Exports a video. `Waiting` if stopped.
    fn export(&self, item: &mut Item) -> Result<Status, String> {
        // the file may have appeared since the first check
        let found = self.check(item)?;
        if found != Status::Waiting {
            return Ok(found);
        }
        let exporter = Exporter::start(vec![self.job(item)], self.device.clone(), self.queue.clone(), self.wake.clone())?;
        loop {
            let progress = exporter.progress();
            match progress.outcome.clone() {
                Some(Outcome::Completed { bytes, .. }) => {
                    let trailer = Trailer::read(&item.video).unwrap_or(None);
                    return Ok(Status::Done { bytes, stabilized: trailer.as_ref().and_then(Stabilizer::from_trailer).is_some() });
                }
                Some(Outcome::Cancelled) => return Ok(Status::Waiting),
                Some(Outcome::Failed(e)) => return Err(e),
                None => self.state.lock().unwrap().current = Some(progress),
            }
            if self.stopped() {
                exporter.cancel();
            }
            thread::sleep(LOOK_EVERY);
        }
    }

    /// The whole video, whatever ranges are marked on it, with its own colors.
    fn job(&self, item: &Item) -> Job {
        let job = Job {
            video: item.video.clone(),
            spans: vec![(0.0, item.seconds)],
            format: Format::Spherical,
            size: item.size,
            framing: Framing { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: 100.0 },
            keyframes: None,
            codec: self.choices.codec(item.size),
            quality: self.choices.quality,
            engine: self.choices.engine,
            stabilization: self.choices.stabilization,
            rolling_shutter: true,
            dynamic_seam: true,
            color: crate::color::load(&item.video),
            output: item.output.clone(),
            light: self.choices.light,
            // as with the ranges and the keyframes: each video whole, as it was recorded
            speeds: Default::default(),
        };
        if item.light_only { light::alone(job) } else { job }
    }
}

/// Whether the disks of a video and of its file answer. Looks at the folders: a video that was deleted
/// is not a disk that went away.
fn is_there(item: &Item) -> bool {
    [&item.video, &item.output].iter().all(|p| p.parent().is_none_or(|folder| std::fs::read_dir(folder).is_ok()))
}

/// Whether a file made by Gyrex is the whole video, of `seconds`, with this stabilization, and not smaller
/// than the one to make.
fn is_up_to_date(file: &Path, size: [u32; 2], seconds: f64, stabilization: Mode) -> bool {
    let same = |input: ffmpeg::format::context::Input| input.metadata().get("comment") == Some(spherical::comment(stabilization));
    let whole = |([width, _], lasts): ([u32; 2], f64)| width >= size[0] && (lasts - seconds).abs() < 1.0;
    ffmpeg::format::input(file).is_ok_and(same) && video::size_and_duration(file).is_ok_and(whole)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choices() -> Choices {
        Choices {
            folder: None,
            original_size: true,
            light: false,
            codec: Codec::H264,
            quality: Quality::Medium,
            engine: Engine::Cpu,
            stabilization: Mode::Locked,
            redo: false,
            left_out: HashSet::new(),
        }
    }

    #[test]
    fn names_of_the_files() {
        let videos = ["/a/VID_1.insv", "/b/VID_1.insv", "/b/VID_2.insv"].map(PathBuf::from);
        assert_eq!(outputs(&videos, None), ["/a/VID_1_360.mp4", "/b/VID_1_360.mp4", "/b/VID_2_360.mp4"].map(PathBuf::from));
        let folder = Some(Path::new("/out"));
        assert_eq!(outputs(&videos, folder), ["/out/VID_1_360.mp4", "/out/VID_1_2_360.mp4", "/out/VID_2_360.mp4"].map(PathBuf::from));
    }

    #[test]
    fn some_left_out() {
        let videos = ["/a/VID_1.insv", "/b/VID_1.insv", "/b/VID_2.insv"].map(PathBuf::from);
        let mut c = Choices { folder: Some("/out".into()), ..choices() };
        c.left_out.insert(videos[0].clone());
        let made = files(videos.to_vec(), &c);
        assert_eq!(made, [("/b/VID_1.insv", "/out/VID_1_2_360.mp4"), ("/b/VID_2.insv", "/out/VID_2_360.mp4")].map(|(v, f)| (v.into(), f.into())));
        c.left_out.extend(videos.clone());
        assert!(files(videos.to_vec(), &c).is_empty());
    }

    /// H.265 only where the graphics card cannot do H.264.
    #[test]
    fn codec_for_the_size() {
        let mut c = choices();
        let sizes = [[2560, 1280], [3840, 1920], [5760, 2880], [7680, 3840]];
        assert_eq!(sizes.map(|s| c.codec(s)), [Codec::H264; 4]);
        c.engine = Engine::Gpu;
        assert_eq!(sizes.map(|s| c.codec(s)), [Codec::H264, Codec::H264, Codec::H265, Codec::H265]);
    }

    #[test]
    fn time_left() {
        let item = |status| Item { video: "/v".into(), output: "/o".into(), size: [0; 2], seconds: 10.0, light_only: false, tries: 0, status };
        let done = Status::Done { bytes: 1, stabilized: true };
        let items = vec![item(done), item(Status::AlreadyThere), item(Status::Waiting), item(Status::Waiting)];
        let mut s = State { items, current: None, disk_away: false, exported: 10.0, took: Duration::from_secs(20), over: false };
        // 10 seconds of video in 20: the one already there does not count
        assert!((s.seconds_left().unwrap() - 40.0).abs() < 1.0);
        s.exported = 0.0;
        assert_eq!(s.seconds_left(), None);
    }

    /// A folder with real videos and others that cannot be read, as a whole evening would go: stopped, done,
    /// done again, with a file of someone else, with the folder of the videos that goes away meanwhile.
    /// `GYREX_FOLDER=/dir/with/insv cargo test --release batch_of_a_folder -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn batch_of_a_folder() {
        let folder = PathBuf::from(std::env::var("GYREX_FOLDER").expect("GYREX_FOLDER"));
        crate::media::video::init().unwrap();
        let (device, queue) = crate::gpu::direct::without_window();
        let out = folder.join("batch test");
        std::fs::create_dir(&out).unwrap();
        std::fs::write(folder.join("broken.insv"), "not a video").unwrap();
        let mut videos: Vec<_> = std::fs::read_dir(&folder).unwrap().map(|e| crate::media::library::main_file(&e.unwrap().path())).collect();
        videos.retain(|p| p.extension().is_some_and(|e| e == "insv"));
        videos.sort();
        videos.dedup();
        let good = videos.len() - 1;
        // `during` is called while the videos are exported
        let run = |choices: Choices, during: &dyn Fn(&Batch, &State)| {
            let b = Batch::start(videos.clone(), choices, device.clone(), queue.clone(), || {}).unwrap();
            while !b.is_over() {
                during(&b, &b.state());
                thread::sleep(Duration::from_millis(20));
            }
            let s = b.state();
            s.items.iter().for_each(|i| println!("{}: {:?} {:?}", i.output.display(), i.size, i.status));
            println!();
            s
        };
        let encoding = |s: &State| s.current.as_ref().is_some_and(|p| p.frames_done > 3);
        let files = || std::fs::read_dir(&out).unwrap().count();
        let done = |s: &State| s.count(|s| matches!(s, Status::Done { .. }));
        let failed = |s: &State| s.count(|s| matches!(s, Status::Failed(_)));
        let there = |s: &State| s.count(|s| *s == Status::AlreadyThere);
        let mut c = Choices { folder: Some(out.clone()), original_size: false, ..choices() };

        let s = run(c.clone(), &|b, s| if encoding(s) { b.cancel() });
        assert_eq!((done(&s), files()), (0, 0), "nothing is left of a video that was stopped");
        let s = run(c.clone(), &|_, _| ());
        assert_eq!((done(&s), failed(&s), files()), (good, 1, good));
        let s = run(c.clone(), &|_, _| ());
        assert_eq!((done(&s), there(&s), failed(&s)), (0, good, 1));

        // made in another way, or smaller; and a file of someone else, which stays even when doing all again
        let of_others = s.items.iter().find(|i| i.status == Status::AlreadyThere).unwrap().output.clone();
        std::fs::write(&of_others, "mine").unwrap();
        c.stabilization = Mode::Horizon;
        assert_eq!(done(&run(c.clone(), &|_, _| ())), good - 1);
        c.original_size = true;
        assert_eq!(done(&run(c.clone(), &|_, _| ())), good - 1);
        c.original_size = false;
        assert_eq!(there(&run(c.clone(), &|_, _| ())), good - 1, "a larger one is good too");

        // the light copies: alone when the large files are there, then both in one go
        let changed = |i: &Item| std::fs::metadata(&i.output).unwrap().modified().unwrap();
        c.light = true;
        let before: Vec<_> = s.items.iter().filter(|i| i.output.exists()).map(changed).collect();
        let s = run(c.clone(), &|_, _| ());
        assert_eq!((done(&s), files()), (good - 1, 2 * good - 1));
        let after: Vec<_> = s.items.iter().filter(|i| i.output.exists()).map(changed).collect();
        assert_eq!(before, after, "the large files are not made again");
        assert_eq!(there(&run(c.clone(), &|_, _| ())), good - 1);
        c.stabilization = Mode::Locked;
        let s = run(c.clone(), &|b, s| if encoding(s) { b.cancel() });
        assert_eq!((done(&s), files()), (0, 2 * good - 1), "nothing is left of the two files that were stopped");
        assert_eq!(done(&run(c.clone(), &|_, _| ())), good - 1);
        assert_eq!(there(&run(c.clone(), &|_, _| ())), good - 1);
        c.redo = true;
        let s = run(c.clone(), &|_, _| ());
        assert_eq!((done(&s), failed(&s)), (good - 1, 2));
        assert_eq!(std::fs::read(&of_others).unwrap(), b"mine");

        // the disk goes away during an export, and comes back when that was noticed
        let away = folder.with_extension("away");
        let gone = AtomicBool::new(false);
        let s = run(c, &|_, s| {
            if encoding(s) && !gone.swap(true, Ordering::Relaxed) {
                std::fs::rename(&folder, &away).unwrap();
            } else if s.disk_away && away.exists() {
                std::fs::rename(&away, &folder).unwrap();
            }
        });
        assert!(gone.into_inner());
        assert_eq!((done(&s), failed(&s), files()), (good - 1, 2, 2 * good - 1));
        std::fs::remove_file(folder.join("broken.insv")).unwrap();
        std::fs::remove_dir_all(&out).unwrap();
    }
}
