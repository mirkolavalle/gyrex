//! Copy of the imported videos, in a separate thread, with progress and cancel.
//! Each file is written as `NAME.part`, checked, synced to disk and only then renamed: a file with
//! its final name is always complete. The check is the size and, if asked, a second reading of the
//! source compared with the copy: over USB a camera can return wrong data without any error.

use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use crate::media::library;
use crate::tr;

/// Size of the blocks read and written.
const BLOCK: usize = 8 * 1024 * 1024;

/// How many times a block that differs from the copy is read again before giving up.
const REREADS: usize = 4;

/// How the copy went. The counts are of videos (a 5.7K pair is one video).
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// `copied` videos written, `skipped` already present (same names and sizes);
    /// `repaired` files had wrong data after the copy, put right by the check.
    Completed { copied: usize, skipped: usize, bytes: u64, repaired: usize },
    /// Stopped by the user: the files finished before stay, the one in progress is removed.
    Cancelled { copied: usize },
    /// Stopped by an error.
    Failed(String),
}

/// State of the copy, read by the window at every repaint.
#[derive(Clone, Debug)]
pub struct Progress {
    /// Video being copied (0-based) and how many in all.
    pub index: usize,
    pub files: usize,
    /// Name of the file being copied.
    pub current: String,
    /// The file is being checked, after its copy.
    pub checking: bool,
    /// Bytes read so far, out of the total: with the check every file counts twice.
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub started: Instant,
    /// Present when the copy is over.
    pub outcome: Option<Outcome>,
}

impl Progress {
    /// Average speed so far, bytes per second.
    pub fn speed(&self) -> f64 {
        let s = self.started.elapsed().as_secs_f64();
        if s > 0.5 { self.done_bytes as f64 / s } else { 0.0 }
    }

    /// Estimated seconds left (`None` while the speed is not known yet).
    pub fn seconds_left(&self) -> Option<f64> {
        let speed = self.speed();
        (speed > 0.0).then(|| self.total_bytes.saturating_sub(self.done_bytes) as f64 / speed)
    }
}

/// A copy in progress. Dropping it cancels the copy and waits for the thread
/// (so no `.part` file is left behind).
pub struct Copier {
    progress: Arc<Mutex<Progress>>,
    cancel: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Copier {
    /// Starts copying `videos` into `destination`: each video is the list of its files
    /// (source path and size), copied in that order (a 5.7K pair: `_10_` first, so a
    /// `_00_` file in the destination means the pair is complete; the small copy, if any, before
    /// the video). If a small copy cannot be copied the video is copied anyway.
    /// Files already in the destination with the same size are skipped.
    /// With `check` every copy is compared with a second reading of its source.
    /// `wake` is called whenever the progress changes.
    pub fn start(videos: Vec<Vec<(PathBuf, u64)>>, destination: &Path, check: bool, wake: impl Fn() + Send + 'static) -> Result<Self, String> {
        let total_bytes = videos.iter().flatten().map(|(_, b)| b * passes(check)).sum();
        let progress = Arc::new(Mutex::new(Progress {
            index: 0,
            files: videos.len(),
            current: String::new(),
            checking: false,
            done_bytes: 0,
            total_bytes,
            started: Instant::now(),
            outcome: None,
        }));
        let cancel = Arc::new(AtomicBool::new(false));
        let (p, c, d) = (Arc::clone(&progress), Arc::clone(&cancel), destination.to_path_buf());
        let thread = thread::Builder::new()
            .name("import".into())
            .spawn(move || {
                let outcome = copy_all(&videos, &d, check, &p, &c, &wake);
                p.lock().unwrap().outcome = Some(outcome);
                wake();
            })
            .map_err(|e| tr!("error-copy-thread", error = e.to_string()))?;
        Ok(Self { progress, cancel, thread: Some(thread) })
    }

    pub fn progress(&self) -> Progress {
        self.progress.lock().unwrap().clone()
    }

    /// Asks to stop; the thread stops after the block in progress.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Cancels and waits for the thread to finish.
    pub fn cancel_and_wait(&mut self) {
        self.cancel();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Copier {
    fn drop(&mut self) {
        self.cancel_and_wait();
    }
}

/// The file is already in the destination: same name and same size.
pub fn already_there(source: &Path, bytes: u64, destination: &Path) -> bool {
    source
        .file_name()
        .and_then(|name| std::fs::metadata(destination.join(name)).ok())
        .is_some_and(|m| m.is_file() && m.len() == bytes)
}

/// Free space for the user in the file system of `path`, in bytes.
pub fn free_space(path: &Path) -> Result<u64, String> {
    use std::os::unix::ffi::OsStrExt;
    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
    // SAFETY: `c_path` is a valid C string and `stat` is a plain struct filled in by statvfs.
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) } != 0 {
        let error = std::io::Error::last_os_error().to_string();
        return Err(tr!("error-free-space", path = path.display().to_string(), error = error));
    }
    Ok(stat.f_bavail as u64 * stat.f_frsize as u64)
}

/// How many times each file is read.
fn passes(check: bool) -> u64 {
    if check { 2 } else { 1 }
}

fn copy_all(
    videos: &[Vec<(PathBuf, u64)>],
    destination: &Path,
    check: bool,
    progress: &Mutex<Progress>,
    cancel: &AtomicBool,
    wake: &dyn Fn(),
) -> Outcome {
    let (mut copied, mut skipped, mut bytes, mut repaired) = (0, 0, 0, 0);
    let mut buffer = vec![0u8; BLOCK];
    for (i, files) in videos.iter().enumerate() {
        let mut wrote = false;
        for (source, size) in files {
            let name = source.file_name().unwrap_or_default().to_string_lossy().into_owned();
            {
                let mut p = progress.lock().unwrap();
                p.index = i;
                p.current = name.clone();
                p.checking = false;
            }
            wake();
            if already_there(source, *size, destination) {
                progress.lock().unwrap().done_bytes += size * passes(check);
                continue;
            }
            let before = progress.lock().unwrap().done_bytes;
            match copy_one(source, *size, destination, check, &mut buffer, progress, cancel, wake) {
                Ok(Some(wrong)) => {
                    wrote = true;
                    bytes += size;
                    if wrong > 0 {
                        eprintln!("{name}: {wrong} blocks were wrong after the copy, put right");
                        repaired += 1;
                    }
                }
                Ok(None) => return Outcome::Cancelled { copied },
                Err(e) if !library::is_video_name(&name) => {
                    eprintln!("{name}: {e}");
                    progress.lock().unwrap().done_bytes = before + size * passes(check);
                }
                Err(e) => return Outcome::Failed(format!("{name}: {e}")),
            }
        }
        if wrote {
            copied += 1;
        } else {
            skipped += 1;
        }
    }
    Outcome::Completed { copied, skipped, bytes, repaired }
}

/// Copies one file through `NAME.part`. Returns how many blocks the check put right, `None` if
/// cancelled (the `.part` is removed).
#[allow(clippy::too_many_arguments)]
fn copy_one(
    source: &Path,
    size: u64,
    destination: &Path,
    check: bool,
    buffer: &mut [u8],
    progress: &Mutex<Progress>,
    cancel: &AtomicBool,
    wake: &dyn Fn(),
) -> Result<Option<usize>, String> {
    let name = source.file_name().ok_or_else(|| tr!("error-file-name"))?;
    let target = destination.join(name);
    let mut part_name = name.to_os_string();
    part_name.push(".part");
    let part = destination.join(part_name);

    let outcome = (|| -> Result<Option<usize>, String> {
        let mut input = File::open(source).map_err(|e| tr!("error-cannot-read", error = e.to_string()))?;
        let mut output = File::options().read(true).write(true).create(true).truncate(true).open(&part).map_err(|e| tr!("error-write-path", path = part.display().to_string(), error = e.to_string()))?;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Ok(None);
            }
            let n = input.read(buffer).map_err(|e| tr!("error-read", error = e.to_string()))?;
            if n == 0 {
                break;
            }
            output.write_all(&buffer[..n]).map_err(|e| tr!("error-write", error = e.to_string()))?;
            progress.lock().unwrap().done_bytes += n as u64;
            wake();
        }
        output.sync_all().map_err(|e| tr!("error-disk-sync", error = e.to_string()))?;
        let written = output.metadata().map_err(|e| e.to_string())?.len();
        if written != size {
            return Err(tr!("error-copy-incomplete", written = written, size = size));
        }
        let mut repaired = 0;
        if check {
            progress.lock().unwrap().checking = true;
            let read = |offset: u64, block: &mut [u8]| {
                forget_cached(&input, offset, block.len());
                input.read_exact_at(block, offset)
            };
            let step = |n: usize| {
                progress.lock().unwrap().done_bytes += n as u64;
                wake();
                !cancel.load(Ordering::Relaxed)
            };
            match check_copy(read, &output, size, step)? {
                Some(n) => repaired = n,
                None => return Ok(None),
            }
        }
        // same modification date as the original
        if let Ok(modified) = std::fs::metadata(source).and_then(|m| m.modified()) {
            let _ = output.set_modified(modified);
        }
        drop(output);
        std::fs::rename(&part, &target).map_err(|e| tr!("error-rename", path = part.display().to_string(), error = e.to_string()))?;
        Ok(Some(repaired))
    })();
    if !matches!(outcome, Ok(Some(_))) {
        let _ = std::fs::remove_file(&part);
    }
    outcome
}

/// Compares the copy with a second reading of the source (`read`: offset, block to fill) and puts
/// right the blocks that differ. A block counts as good when two readings of it agree.
/// `step` is told the bytes checked, `false` stops. Returns the blocks put right, `None` if stopped.
fn check_copy(
    mut read: impl FnMut(u64, &mut [u8]) -> io::Result<()>,
    output: &File,
    size: u64,
    mut step: impl FnMut(usize) -> bool,
) -> Result<Option<usize>, String> {
    let cannot_read = |e: io::Error| tr!("error-read", error = e.to_string());
    let (mut source, mut again, mut copy) = (vec![0u8; BLOCK], vec![0u8; BLOCK], vec![0u8; BLOCK]);
    let mut repaired = 0;
    let mut offset = 0;
    while offset < size {
        let n = (size - offset).min(BLOCK as u64) as usize;
        let (source, again, copy) = (&mut source[..n], &mut again[..n], &mut copy[..n]);
        read(offset, source).map_err(cannot_read)?;
        forget_cached(output, offset, n);
        output.read_exact_at(copy, offset).map_err(cannot_read)?;
        if source != copy {
            let mut settled = false;
            for _ in 0..REREADS {
                read(offset, again).map_err(cannot_read)?;
                if again == copy {
                    // the copy was good, the second reading was not
                    settled = true;
                } else if again == source {
                    output.write_all_at(source, offset).map_err(|e| tr!("error-write", error = e.to_string()))?;
                    output.sync_all().map_err(|e| tr!("error-disk-sync", error = e.to_string()))?;
                    forget_cached(output, offset, n);
                    output.read_exact_at(copy, offset).map_err(cannot_read)?;
                    settled = source == copy;
                    repaired += 1;
                } else {
                    source.copy_from_slice(again);
                    continue;
                }
                break;
            }
            if !settled {
                return Err(tr!("error-copy-differs"));
            }
        }
        offset += n as u64;
        if !step(n) {
            return Ok(None);
        }
    }
    Ok(Some(repaired))
}

/// Drops a part of the file from the memory of the system, so that the next reading comes from the
/// device. Only a request: if it is refused the reading is still right, just not a new one.
fn forget_cached(file: &File, offset: u64, bytes: usize) {
    // SAFETY: the descriptor is open for the whole call, which does not touch our memory.
    unsafe { libc::posix_fadvise(file.as_raw_fd(), offset as i64, bytes as i64, libc::POSIX_FADV_DONTNEED) };
}

#[cfg(test)]
mod test {
    use super::*;

    fn wait(copier: &Copier) -> Outcome {
        loop {
            if let Some(o) = copier.progress().outcome {
                return o;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Copies, skips what is already there, keeps the date, leaves no `.part`.
    #[test]
    fn copy_and_skip() {
        let root = std::env::temp_dir().join(format!("gyrex_copier_{}", std::process::id()));
        let (card, pc) = (root.join("card"), root.join("pc"));
        std::fs::create_dir_all(&card).unwrap();
        std::fs::create_dir_all(&pc).unwrap();
        let a = card.join("VID_a.insv");
        let b = card.join("VID_b.insv");
        std::fs::write(&a, vec![7u8; 3 * BLOCK + 10]).unwrap();
        std::fs::write(&b, b"hello").unwrap();
        std::fs::write(pc.join("VID_b.insv"), b"HELLO").unwrap(); // same size: skipped
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        File::options().write(true).open(&a).unwrap().set_modified(old).unwrap();

        let videos = vec![vec![(a.clone(), (3 * BLOCK + 10) as u64)], vec![(b.clone(), 5)]];
        let copier = Copier::start(videos, &pc, true, || {}).unwrap();
        assert_eq!(wait(&copier), Outcome::Completed { copied: 1, skipped: 1, bytes: (3 * BLOCK + 10) as u64, repaired: 0 });
        assert_eq!(std::fs::read(pc.join("VID_a.insv")).unwrap(), std::fs::read(&a).unwrap());
        assert_eq!(std::fs::metadata(pc.join("VID_a.insv")).unwrap().modified().unwrap(), old);
        assert_eq!(std::fs::read(pc.join("VID_b.insv")).unwrap(), b"HELLO");
        assert!(!pc.join("VID_a.insv.part").exists());
        assert!(free_space(&pc).unwrap() > 0);
        drop(copier);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// A pair is one video: copied together, counted once.
    #[test]
    fn pair_is_one_video() {
        let root = std::env::temp_dir().join(format!("gyrex_pair_{}", std::process::id()));
        let (card, pc) = (root.join("card"), root.join("pc"));
        std::fs::create_dir_all(&card).unwrap();
        std::fs::create_dir_all(&pc).unwrap();
        let a0 = card.join("VID_x_y_00_1.insv");
        let a1 = card.join("VID_x_y_10_1.insv");
        std::fs::write(&a0, b"front").unwrap();
        std::fs::write(&a1, b"back!").unwrap();
        let videos = vec![vec![(a1.clone(), 5), (a0.clone(), 5)]];
        let copier = Copier::start(videos.clone(), &pc, true, || {}).unwrap();
        assert_eq!(wait(&copier), Outcome::Completed { copied: 1, skipped: 0, bytes: 10, repaired: 0 });
        drop(copier);
        assert!(pc.join("VID_x_y_00_1.insv").is_file() && pc.join("VID_x_y_10_1.insv").is_file());
        let copier = Copier::start(videos, &pc, true, || {}).unwrap();
        assert_eq!(wait(&copier), Outcome::Completed { copied: 0, skipped: 1, bytes: 0, repaired: 0 });
        drop(copier);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Cancelling removes the file in progress.
    #[test]
    fn cancel_removes_part() {
        let root = std::env::temp_dir().join(format!("gyrex_cancel_{}", std::process::id()));
        let (card, pc) = (root.join("card"), root.join("pc"));
        std::fs::create_dir_all(&card).unwrap();
        std::fs::create_dir_all(&pc).unwrap();
        let a = card.join("VID_a.insv");
        std::fs::write(&a, vec![1u8; 4 * BLOCK]).unwrap();

        // cancelled before starting: stops at the first block
        let mut copier = Copier::start(vec![vec![(a, (4 * BLOCK) as u64)]], &pc, true, || {}).unwrap();
        copier.cancel_and_wait();
        let outcome = copier.progress().outcome.unwrap();
        assert!(matches!(outcome, Outcome::Cancelled { copied: 0 } | Outcome::Completed { .. }), "{outcome:?}");
        assert!(!pc.join("VID_a.insv.part").exists());
        drop(copier);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The check: a hole in the copy is filled, a wrong second reading does no harm, a source that
    /// never gives the same data twice is an error, stopping works.
    #[test]
    fn check_finds_wrong_data() {
        let path = std::env::temp_dir().join(format!("gyrex_check_{}", std::process::id()));
        let good: Vec<u8> = (0..2 * BLOCK + 100).map(|i| (i / 7) as u8).collect();
        let size = good.len() as u64;
        let file = File::options().read(true).write(true).create(true).truncate(true).open(&path).unwrap();
        let fill = |offset: u64, block: &mut [u8]| {
            block.copy_from_slice(&good[offset as usize..][..block.len()]);
            Ok(())
        };

        file.write_all_at(&good, 0).unwrap();
        assert_eq!(check_copy(fill, &file, size, |_| true), Ok(Some(0)));

        file.write_all_at(&[0; 8192], BLOCK as u64 + 4096).unwrap();
        assert_eq!(check_copy(fill, &file, size, |_| true), Ok(Some(1)));
        assert!(std::fs::read(&path).unwrap() == good);

        let mut readings = 0;
        let wrong_once = |offset: u64, block: &mut [u8]| {
            readings += 1;
            fill(offset, block)?;
            block[0] ^= (readings == 1) as u8;
            Ok(())
        };
        assert_eq!(check_copy(wrong_once, &file, size, |_| true), Ok(Some(0)));
        assert!(std::fs::read(&path).unwrap() == good);

        let mut readings = 0u8;
        let never_the_same = |_: u64, block: &mut [u8]| {
            readings += 1;
            block.fill(readings);
            Ok(())
        };
        assert!(check_copy(never_the_same, &file, size, |_| true).is_err());
        assert_eq!(check_copy(fill, &file, size, |_| false), Ok(None));
        std::fs::remove_file(&path).unwrap();
    }

    /// Copies and checks a real file (`GYREX_VIDEO`, better on a card) and prints the two times: the
    /// check must be about as slow as the copy, or it read the memory of the system.
    #[test]
    #[ignore]
    fn check_real_file() {
        let source = PathBuf::from(std::env::var("GYREX_VIDEO").expect("GYREX_VIDEO=<file>"));
        let size = std::fs::metadata(&source).unwrap().len();
        let pc = std::env::temp_dir().join(format!("gyrex_check_real_{}", std::process::id()));
        std::fs::create_dir_all(&pc).unwrap();
        forget_cached(&File::open(&source).unwrap(), 0, size as usize);
        let copier = Copier::start(vec![vec![(source, size)]], &pc, true, || {}).unwrap();
        let mut copied = None;
        let outcome = loop {
            let p = copier.progress();
            if p.checking && copied.is_none() {
                copied = Some(p.started.elapsed());
            }
            if let Some(o) = p.outcome {
                let all = p.started.elapsed();
                println!("copy {:?}, check {:?}, {o:?}", copied.unwrap(), all - copied.unwrap());
                break o;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        };
        std::fs::remove_dir_all(&pc).unwrap();
        assert!(matches!(outcome, Outcome::Completed { copied: 1, .. }), "{outcome:?}");
    }
}
