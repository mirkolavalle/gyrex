//! Continuous reading: all the frames of a video in order, decoded in separate threads.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use ffmpeg::codec::threading;
use ffmpeg_next as ffmpeg;

use super::convert::Converter;
#[cfg(test)]
use super::faults;
use super::fit;
use super::frame::{CardPicture, Frame, Picture, compose};
use super::layout::{SourceSpec, find_sources};
use super::pace::{Group, Pace};
use super::source::{Hardware, Source, seek_forward};
use crate::media::hwdecode::{self, CardImage, DecodeOn};
use crate::media::stuck::{self, Watch};
use crate::tr;

/// How many decoded frames can wait in the queue (each ~11 MB in 4K).
const QUEUE_LEN: usize = 4;
/// The same for the frames that stay on the GPU: each holds images of the decoder.
const DIRECT_QUEUE_LEN: usize = 2;

/// Half a frame, so that the first one asked for is not discarded because of rounding.
const FROM_TOLERANCE: f64 = 0.5 / 30.0;

/// Outcome of a frame request to the reader.
pub enum Next<T = Frame> {
    Ready(T),
    /// The decoder has not finished the next frame yet.
    Pending,
    /// The video is over (or decoding stopped).
    End,
}

/// What a `VideoReader` delivers: `Frame`s in memory (export, measurements) or `Picture`s.
pub trait Deliver: Sized + Send + 'static {
    fn time(&self) -> f64;
    /// From a decoded frame; `direct` = leave it on the GPU, if the type allows it.
    fn from_decoded(raw: ffmpeg::frame::Video, time: f64, conv: &mut Converter, direct: bool) -> Result<Self, String>;
    /// Two images side by side; `None` if they do not match.
    fn compose(left: Self, right: Self) -> Option<Self>;
}

impl Deliver for Frame {
    fn time(&self) -> f64 {
        self.time
    }
    fn from_decoded(raw: ffmpeg::frame::Video, time: f64, conv: &mut Converter, _: bool) -> Result<Self, String> {
        conv.convert(&raw, time)
    }
    fn compose(left: Self, right: Self) -> Option<Self> {
        compose(left, right)
    }
}

impl Deliver for Picture {
    fn time(&self) -> f64 {
        self.time()
    }
    fn from_decoded(raw: ffmpeg::frame::Video, time: f64, conv: &mut Converter, direct: bool) -> Result<Self, String> {
        if !direct {
            return conv.convert(&raw, time).map(|f| Self::Memory(Arc::new(f)));
        }
        let (full_range, bt709) = conv.hint.of(&raw);
        Ok(Self::Card(Arc::new(CardPicture { images: vec![CardImage::new(raw)?], time, full_range, bt709 })))
    }
    fn compose(left: Self, right: Self) -> Option<Self> {
        match (left, right) {
            (Self::Card(l), Self::Card(r)) => {
                // just decoded: nobody else has them yet
                let (l, r) = (Arc::into_inner(l)?, Arc::into_inner(r)?);
                let images: Vec<_> = l.images.into_iter().chain(r.images).collect();
                let same = images.iter().all(|i| i.height() == images[0].height());
                same.then(|| Self::Card(Arc::new(CardPicture { images, ..r })))
            }
            (Self::Memory(l), Self::Memory(r)) => {
                compose(Arc::into_inner(l)?, Arc::into_inner(r)?).map(|f| Self::Memory(Arc::new(f)))
            }
            _ => None,
        }
    }
}

/// What the frames are for.
#[derive(Clone, Copy, PartialEq)]
enum Purpose {
    /// The images that would not be copied from the card in time may be smaller.
    Screen,
    /// All of them, as they are.
    Export,
    /// To read while the player plays: about 30 frames a second, with at least these pixels per
    /// degree (see `SteadyReader::open_beside_the_player`).
    BesidePlayer(f32),
}

/// Who decodes a video, for the user to know when it is not as usual.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Decoding {
    /// `None` = the CPU.
    pub card: Option<DecodeOn>,
    /// It takes the place of the chosen card, that cannot decode this video well.
    pub replacement: bool,
    /// Only because the chosen card has too little free memory.
    pub short_of_memory: bool,
    /// The frames are smaller than the video.
    pub reduced: bool,
}

/// Decodes a video in a separate thread and delivers its frames in order.
/// Dropping it waits for its threads: a decoder still at work while the program ends can crash it.
pub struct VideoReader<T = Frame> {
    receiver: Receiver<T>,
    /// Set when decoding stopped because of an error.
    failed: Arc<AtomicBool>,
    threads: Vec<thread::JoinHandle<()>>,
    /// For each thread that uses a graphics card: which one, and since when it has been waiting.
    watches: Vec<(DecodeOn, Arc<Watch>)>,
    /// For the player: the frames that it has no time to show are skipped.
    pub pace: Arc<Pace>,
    /// The frames stay on the GPU.
    pub direct: bool,
    /// Width, with the lenses side by side, and height of the video: the frames may be smaller.
    pub size: [usize; 2],
    pub decoding: Decoding,
    /// Duration in seconds (if known).
    pub duration: Option<f64>,
    /// Frames per second, if the file says them.
    pub fps: Option<f64>,
    /// Absolute time (s) of the video stream that corresponds to `time` 0 of the frames.
    pub start_seconds: f64,
}

impl VideoReader {
    /// Opens the file and starts decoding from second `from` (0 = from the start), with the
    /// frames in memory. `wake` is called for every ready frame.
    #[cfg(test)]
    pub fn open(path: &Path, from: f64, wake: impl Fn() + Send + 'static) -> Result<Self, String> {
        Self::start(&find_sources(path)?, from, Hardware::ToMemory, Purpose::Export, wake)
    }
}

impl VideoReader<Picture> {
    /// Like `VideoReader::open`, for the screen: with `Hardware::Direct` the frames stay on the
    /// GPU, if it can decode this video (see `direct`).
    pub fn open_for_screen(path: &Path, from: f64, hw: Hardware, wake: impl Fn() + Send + 'static) -> Result<Self, String> {
        let hw = if hw == Hardware::Direct && !hwdecode::shares_images() { Hardware::ToMemory } else { hw };
        Self::start(&find_sources(path)?, from, hw, Purpose::Screen, wake)
    }
}

impl<T> VideoReader<T> {
    /// Stops decoding and waits until the decoder is closed and its memory free (a few frames'
    /// time). From then on `next` gives `End`. If the graphics card does not answer, its threads
    /// are left behind.
    pub fn close(&mut self) {
        let start = Instant::now();
        // without a receiver the threads stop at the next frame
        self.receiver = mpsc::sync_channel(0).1;
        if let Some((first, _)) = self.watches.first() {
            let first = *first;
            while !self.threads.iter().all(|t| t.is_finished()) {
                let stuck = self.stuck();
                if stuck.is_some() || start.elapsed() > stuck::LIMIT {
                    self.failed.fetch_or(stuck.is_some(), Ordering::Relaxed);
                    stuck::leave(stuck.unwrap_or(first), std::mem::take(&mut self.threads));
                    self.watches.clear();
                    return;
                }
                thread::sleep(Duration::from_millis(1));
            }
        }
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }

    /// The card that does not answer.
    fn stuck(&self) -> Option<DecodeOn> {
        self.watches.iter().find(|(_, w)| w.expired()).map(|(card, _)| *card)
    }
}

impl<T> Drop for VideoReader<T> {
    fn drop(&mut self) {
        self.close();
    }
}

impl<T: Deliver> VideoReader<T> {
    fn start(
        specs: &[SourceSpec],
        from: f64,
        hw: Hardware,
        purpose: Purpose,
        wake: impl Fn() + Send + 'static,
    ) -> Result<Self, String> {
        let mut sources = specs
            .iter()
            .map(|s| Source::open(s, threading::Type::Frame, hw))
            .collect::<Result<Vec<_>, _>>()?;
        let direct = hw == Hardware::Direct && sources.iter().all(|s| s.can_stay());
        if let [l, r] = &sources[..]
            && (l.decoder.height() != r.decoder.height() || l.decoder.width() % 2 != 0)
        {
            return Err(tr!("error-image-sizes"));
        }
        match purpose {
            Purpose::Screen if !direct => sources = fit::fit(sources)?,
            Purpose::BesidePlayer(detail) => fit::fit_for_detail(&mut sources, detail),
            _ => {}
        }
        let beside = matches!(purpose, Purpose::BesidePlayer(_));
        let decoding = Decoding {
            card: sources.iter().map(|s| s.card).reduce(|a, b| a.and(b)).flatten(),
            replacement: sources.iter().any(Source::is_replacement),
            short_of_memory: sources.iter().any(|s| s.short_of_memory),
            reduced: sources.iter().any(|s| s.height.is_some()),
        };
        if from > 0.0 {
            // jump to the previous keyframe; the frames before `from` are discarded by the thread
            for s in &mut sources {
                s.seek(from)?;
            }
        }
        // the primary source (the last one) gives duration, start and the reference clock
        let primary = sources.last().expect("at least one source");
        let size = [sources.iter().map(|s| s.decoder.width() as usize).sum(), primary.decoder.height() as usize];
        let (duration, fps) = (primary.duration, primary.fps);
        let start_seconds = primary.start.map_or(0.0, |i| i as f64 * primary.time_base);
        let primary_period = primary.frame_period;
        let tolerance = primary_period * 0.5;

        let (sender, receiver) = mpsc::sync_channel(if direct { DIRECT_QUEUE_LEN } else { QUEUE_LEN });
        let mut threads = Vec::new();
        let mut spawn = |name: &str, f: Box<dyn FnOnce() + Send>| {
            let thread = thread::Builder::new().name(name.into()).spawn(f);
            threads.push(thread.map_err(|e| tr!("error-decode-thread", error = e.to_string()))?);
            Ok::<_, String>(())
        };
        let failed = Arc::new(AtomicBool::new(false));
        let error = Arc::clone(&failed);
        // where the CPU decodes, it is decoding that takes long: skipping would show nothing
        let pace = Pace::new(beside || (!direct && sources.iter().all(|s| s.card.is_some())));
        if beside {
            pace.thirty_a_second(primary_period, from);
        }
        let pace = Arc::new(pace);
        let shared = Arc::clone(&pace);
        let skipping = purpose != Purpose::Export;
        // two threads for each source
        let mut watches = Vec::new();
        let mut watched = |s: &Source| {
            let pair: [Arc<Watch>; 2] = Default::default();
            if let Some(card) = s.card {
                watches.extend(pair.iter().map(|w| (card, Arc::clone(w))));
            }
            pair
        };
        let run = move |s: Source, watch: [Arc<Watch>; 2], sender: SyncSender<T>, wake: Box<dyn Fn() + Send>| {
            if let Err(e) = decode(s, from, direct, skipping.then_some(&*shared), &watch, sender, wake) {
                eprintln!("decoding stopped: {e}");
                error.store(true, Ordering::Relaxed);
            }
        };
        if sources.len() == 1 {
            let s = sources.pop().unwrap();
            let watch = watched(&s);
            spawn("decode", Box::new(move || run(s, watch, sender, Box::new(wake))))?;
        } else {
            // one decoding thread per image, then a thread that pairs and composes
            let mut channels = Vec::new();
            for (name, s) in ["decode-left", "decode-right"].into_iter().zip(sources) {
                let (tx, rx) = mpsc::sync_channel(2);
                let (run, watch) = (run.clone(), watched(&s));
                spawn(name, Box::new(move || run(s, watch, tx, Box::new(|| {}))))?;
                channels.push(rx);
            }
            let right = channels.pop().unwrap();
            let left = channels.pop().unwrap();
            spawn("compose", Box::new(move || compose_loop(left, right, tolerance, sender, wake)))?;
        }
        Ok(Self { receiver, failed, threads, watches, pace, direct, size, decoding, duration, fps, start_seconds })
    }

    /// After `Next::End`: whether decoding stopped because of an error, or of a graphics card that
    /// does not answer, not at the end.
    pub fn failed(&mut self) -> bool {
        // the frames end an instant before the error is written
        self.close();
        self.failed.load(Ordering::Relaxed)
    }

    /// Takes the next frame without waiting.
    pub fn next(&self) -> Next<T> {
        match self.receiver.try_recv() {
            Ok(f) => Next::Ready(f),
            Err(TryRecvError::Empty) if self.stuck().is_some() => Next::End,
            Err(TryRecvError::Empty) => Next::Pending,
            Err(TryRecvError::Disconnected) => Next::End,
        }
    }

    /// Waits for the next frame.
    pub fn next_blocking(&self) -> Option<T> {
        loop {
            match self.receiver.recv_timeout(Duration::from_millis(100)) {
                Ok(f) => return Some(f),
                Err(RecvTimeoutError::Timeout) if self.stuck().is_none() => {}
                Err(_) => return None,
            }
        }
    }
}

/// Loop of the decoding thread: the frames of `source`, except those before second `from`; with
/// `direct` they stay on the GPU. Ends at end of file or when the receiver is gone.
/// The frames are prepared by a second thread: taking a hardware frame waits until it is decoded,
/// and meanwhile the decoder must already be working on the next ones.
fn decode<T: Deliver>(
    source: Source,
    from: f64,
    direct: bool,
    pace: Option<&Pace>,
    [reading, copying]: &[Arc<Watch>; 2],
    sender: SyncSender<T>,
    wake: impl Fn() + Send,
) -> Result<(), String> {
    #[cfg(test)]
    let on_card = source.card.is_some();
    let Source { mut input, mut decoder, index, time_base, start, hint, frame_period, height, .. } = source;
    let start = Cell::new(start);
    let mut raw = ffmpeg::frame::Video::empty();
    let threshold = from - FROM_TOLERANCE;
    #[cfg(test)]
    let mut broken = false;

    thread::scope(|scope| {
        let (decoded, to_copy) = mpsc::sync_channel::<(ffmpeg::frame::Video, f64)>(hwdecode::FRAMES_AHEAD);
        let copier = scope.spawn(move || -> Result<(), String> {
            let mut conv = Converter::new(hint).with_height(height);
            for (raw, time) in to_copy {
                let frame = copying.during(|| {
                    #[cfg(test)]
                    if on_card {
                        faults::block(index, time);
                    }
                    T::from_decoded(raw, time, &mut conv, direct)
                });
                if sender.send(frame?).is_err() {
                    break;
                }
                wake();
            }
            Ok(())
        });

        // Passes on all frames ready in the decoder; false if nobody wants them any more.
        let mut drain = |decoder: &mut ffmpeg::decoder::Video| -> bool {
            while reading.during(|| decoder.receive_frame(&mut raw)).is_ok() {
                let pts = raw.timestamp().unwrap_or(0);
                let t0 = start.get().unwrap_or(pts);
                start.set(Some(t0));
                let time = (pts - t0) as f64 * time_base;
                if time < threshold || pace.is_some_and(|p| p.skips(time, frame_period)) {
                    continue;
                }
                #[cfg(test)]
                if faults::hit(index, time) {
                    broken = true;
                    return false;
                }
                let frame = std::mem::replace(&mut raw, ffmpeg::frame::Video::empty());
                if decoded.send((frame, time)).is_err() {
                    return false;
                }
            }
            true
        };
        let mut read_all = || -> Result<(), String> {
            let (mut group, mut at) = (Group::default(), from);
            loop {
                if let Some(to) = pace.and_then(|p| p.jump(at, &mut group)) {
                    seek_forward(&mut input, to);
                }
                // a new one each time: reading into the one before would leave its bytes in memory
                let mut packet = ffmpeg::Packet::empty();
                // not `packets()`, which ends in the same way at the end of the file and when the
                // disk goes away: the export would be cut short without a word
                match packet.read(&mut input) {
                    Ok(()) => {}
                    Err(ffmpeg::Error::Eof) => break,
                    // a damaged packet: the next ones may be good
                    Err(ffmpeg::Error::InvalidData) => continue,
                    Err(e) => return Err(tr!("error-read", error = e.to_string())),
                }
                if packet.stream() != index {
                    continue;
                }
                if let (Some(pace), Some(pts), Some(t0)) = (pace, packet.pts(), start.get()) {
                    at = (pts - t0) as f64 * time_base;
                    if !pace.decodes(at, packet.is_key(), &mut group) {
                        continue;
                    }
                }
                reading.during(|| decoder.send_packet(&packet)).map_err(|e| format!("decoding error: {e}"))?;
                if !drain(&mut decoder) {
                    return Ok(());
                }
            }
            // end of file: flush the frames left in the decoder
            decoder.send_eof().map_err(|e| format!("decoding error: {e}"))?;
            drain(&mut decoder);
            Ok(())
        };
        let read = read_all();
        // closes the channel, so the copier ends after the last frame
        drop(decoded);
        #[cfg(test)]
        let read = if broken { Err("fault of the test".into()) } else { read };
        let copied = copier.join().unwrap_or_else(|_| Err("copy thread panicked".into()));
        read.and(copied)
    })
}

/// Pairs the frames of the two sources by time and sends the composed frames. Ends when
/// either source ends or the receiver is gone.
fn compose_loop<T: Deliver>(
    left: Receiver<T>,
    right: Receiver<T>,
    tolerance: f64,
    sender: SyncSender<T>,
    wake: impl Fn(),
) {
    let (mut l, mut r) = (left.recv().ok(), right.recv().ok());
    while let (Some(a), Some(b)) = (l.take(), r.take()) {
        let d = a.time() - b.time();
        if d.abs() <= tolerance {
            let Some(f) = T::compose(a, b) else { return };
            if sender.send(f).is_err() {
                return;
            }
            wake();
            (l, r) = (left.recv().ok(), right.recv().ok());
        } else if d < 0.0 {
            // left is behind: drop its frame
            (l, r) = (left.recv().ok(), Some(b));
        } else {
            (l, r) = (Some(a), right.recv().ok());
        }
    }
}

/// Reads a video for the export, where no frame may be missing: when decoding stops because of an
/// error (some GPUs now and then hang and are reset by the system) it starts again from the next
/// frame. If it stops again in the same place, it goes on with the CPU.
pub struct SteadyReader<T = Frame> {
    path: PathBuf,
    reader: VideoReader<T>,
    /// Where the reading starts, then the time of the last frame delivered.
    from: f64,
    last: Option<f64>,
    /// Whether a frame has arrived since the reader was opened.
    advanced: bool,
    hardware: Hardware,
    purpose: Purpose,
}

impl SteadyReader {
    #[cfg(test)]
    pub fn open(path: &Path, from: f64) -> Result<Self, String> {
        Self::open_with(path, from, Hardware::ToMemory, Purpose::Export)
    }

    /// To read while the player plays the same video: about 30 frames a second, whatever the video
    /// has. The player has the precedence for the memory of the graphics card, and what does not
    /// fit is decoded by the CPU. `detail`: how many pixels per degree are enough; the graphics card
    /// may make larger images smaller, because copying them takes long.
    pub fn open_beside_the_player(path: &Path, from: f64, detail: f32) -> Result<Self, String> {
        Self::open_with(path, from, Hardware::BesidePlayer, Purpose::BesidePlayer(detail))
    }
}

impl SteadyReader<Picture> {
    /// For the export. `on_card`: the frames stay on the graphics card, if it can decode this video.
    pub fn open_for_export(path: &Path, from: f64, on_card: bool) -> Result<Self, String> {
        let hardware = if on_card && hwdecode::shares_images() { Hardware::Direct } else { Hardware::ToMemory };
        Self::open_with(path, from, hardware, Purpose::Export)
    }

    /// The frame just delivered, of second `time`, could not be used on the card: gives it again, and
    /// from then on they all pass through memory.
    pub fn pass_through_memory(&mut self, time: f64) -> Result<(), String> {
        self.hardware = Hardware::ToMemory;
        self.last = Some(time - 1e-4);
        self.advanced = false;
        self.restart(time)
    }
}

impl<T: Deliver> SteadyReader<T> {
    /// Width, with the lenses side by side, and height of the frames.
    pub fn size(&self) -> [usize; 2] {
        self.reader.size
    }

    /// Who decodes now.
    pub fn decoding(&self) -> Decoding {
        self.reader.decoding
    }

    /// Starts again with the CPU, leaving the memory of the graphics card free.
    pub fn leave_the_card(&mut self) -> Result<(), String> {
        self.hardware = Hardware::Never;
        self.advanced = false;
        self.restart(self.last.map_or(self.from, |l| l + FROM_TOLERANCE))
    }

    fn open_with(path: &Path, from: f64, hardware: Hardware, purpose: Purpose) -> Result<Self, String> {
        let reader = VideoReader::start(&find_sources(path)?, from, hardware, purpose, || {})?;
        Ok(Self { path: path.to_path_buf(), reader, from, last: None, advanced: false, hardware, purpose })
    }

    fn restart(&mut self, from: f64) -> Result<(), String> {
        // the decoder in use is closed first: there may be no memory for two
        self.reader.close();
        self.reader = VideoReader::start(&find_sources(&self.path)?, from, self.hardware, self.purpose, || {})?;
        Ok(())
    }

    /// See `VideoReader::start_seconds`.
    pub fn start_seconds(&self) -> f64 {
        self.reader.start_seconds
    }

    /// The next frame, `None` at the end of the video. Error if it cannot be read in any way.
    pub fn next_blocking(&mut self) -> Result<Option<T>, String> {
        loop {
            if let Some(f) = self.reader.next_blocking() {
                // after starting again: only what is still missing
                if self.last.is_some_and(|l| f.time() <= l + 1e-6) {
                    continue;
                }
                self.last = Some(f.time());
                self.advanced = true;
                return Ok(Some(f));
            }
            if !self.reader.failed() {
                return Ok(None);
            }
            // just after the last frame: `from` lets through also those half a frame before it
            let from = self.last.map_or(self.from, |l| l + FROM_TOLERANCE);
            if !self.advanced {
                if self.hardware == Hardware::Never {
                    return Err(tr!("error-export-read", time = crate::playback::format_time(from)));
                }
                self.hardware = Hardware::Never;
            }
            eprintln!("decoding starts again at {from:.2} s{}", if self.hardware == Hardware::Never { " on the CPU" } else { "" });
            self.advanced = false;
            if self.hardware == Hardware::Direct {
                // the card may be starting again: in a moment it works, and the frames can stay there
                thread::sleep(stuck::RESET);
            }
            self.restart(from)?;
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::media::video::{env_path, init};

    /// `GYREX_VIDEO=… cargo test --release closes_with_a_stuck_card -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn closes_with_a_stuck_card() {
        init().unwrap();
        let path = env_path("GYREX_VIDEO");
        let reader = SteadyReader::open(&path, 3.0).unwrap();
        faults::set_blocks(&[(0, 3.2)]);
        while (reader.reader.next_blocking().unwrap()).time < 3.1 {}
        // the time for the thread to get there
        thread::sleep(Duration::from_millis(300));
        let start = Instant::now();
        drop(reader);
        println!("closed in {:.1} s", start.elapsed().as_secs_f64());
        assert!(stuck::any() && start.elapsed() < stuck::LIMIT + Duration::from_secs(1));
    }

    /// With a decoder that stops, the frames must be the same as without: none missing, none twice.
    /// `GYREX_VIDEO=… cargo test --release steady_reader -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn steady_reader() {
        init().unwrap();
        let path = env_path("GYREX_VIDEO");
        let read = |faults: &[(usize, f64, u32)]| -> Result<Vec<(f64, u64)>, String> {
            faults::set(faults);
            let mut reader = SteadyReader::open(&path, 3.0)?;
            let mut frames = Vec::new();
            while let Some(f) = reader.next_blocking()? {
                if f.time >= 6.0 {
                    break;
                }
                let sum = f.y.iter().step_by(97).fold(0u64, |s, v| s.wrapping_mul(31).wrapping_add(u64::from(*v)));
                frames.push((f.time, sum));
            }
            Ok(frames)
        };
        let expected = read(&[]).unwrap();
        println!("{} frames", expected.len());
        assert!(expected.len() >= 74);
        // now and then, in one stream; also right at the start
        assert!(read(&[(0, 4.0, 1), (0, 5.1, 1)]).unwrap() == expected, "scattered interruptions");
        assert!(read(&[(0, 3.0, 1)]).unwrap() == expected, "interruption at the start");
        // twice in the same place: goes on with the CPU
        assert!(read(&[(0, 4.5, 2)]).unwrap() == expected, "on the CPU");
        // the card stops answering, then so does the one that has taken its place
        for at in [4.2, 4.8] {
            faults::set_blocks(&[(0, at)]);
            assert!(read(&[]).unwrap() == expected, "card that does not answer");
        }
        // always: an error, not a short video
        let error = read(&[(0, 4.5, 100)]).unwrap_err();
        println!("{error}");
        faults::set(&[]);
    }

    /// Measures decoding speed on a real file (given by GYREX_VIDEO), on the card given by GYREX_CARD.
    /// `GYREX_VIDEO=/path/file.insv cargo test --release decoding_speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn decoding_speed() {
        init().unwrap();
        crate::media::hwdecode::prefer(&std::env::var("GYREX_CARD").unwrap_or_default());
        let path = std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO");
        let reader = VideoReader::open(Path::new(&path), 0.0, || {}).unwrap();
        let start = std::time::Instant::now();
        let mut n = 0;
        let mut last = 0.0;
        while n < 300 {
            let Some(f) = reader.next_blocking() else { break };
            last = f.time;
            n += 1;
        }
        let s = start.elapsed().as_secs_f64();
        println!("{n} frames (up to {last:.2} s of video) in {s:.2} s = {:.1} fps", n as f64 / s);
    }

    /// Seeking must reach the right frame in little time.
    #[test]
    #[ignore]
    fn seek() {
        init().unwrap();
        let path = std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO");
        for from in [60.0, 120.5] {
            let start = std::time::Instant::now();
            let reader = VideoReader::open(Path::new(&path), from, || {}).unwrap();
            let f = reader.next_blocking().unwrap();
            println!("jump to {from} s: first frame at {:.3} s, in {:.0} ms", f.time, start.elapsed().as_secs_f64() * 1000.0);
            assert!((f.time - from).abs() < 1.0 / 30.0);
        }
    }

    /// Jumps like the player: the old reader closed, then the new one. Prints how long closing takes.
    /// `GYREX_VIDEO=… cargo test --release close_before_jump -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn close_before_jump() {
        init().unwrap();
        let path = env_path("GYREX_VIDEO");
        let mut reader = VideoReader::open(&path, 0.0, || {}).unwrap();
        for from in [3.5, 12.0, 7.7, 20.0, 1.0, 15.0] {
            let first = reader.next_blocking().unwrap();
            thread::sleep(std::time::Duration::from_millis(300));
            let start = std::time::Instant::now();
            reader.close();
            let closed = start.elapsed().as_secs_f64() * 1000.0;
            assert!(matches!(reader.next(), Next::End) && !reader.failed());
            reader = VideoReader::open(&path, from, || {}).unwrap();
            println!("from {:.2} s: closed in {closed:.0} ms", first.time);
        }
    }

    /// Pairing by time must drop frames of the source that is ahead.
    #[test]
    fn pairs_by_time() {
        let mk = |w: usize, t: f64, val: u8| Frame {
            width: w,
            height: 2,
            y: vec![val; w * 2],
            u: vec![val; w.div_ceil(2)],
            v: vec![val; w.div_ceil(2)],
            time: t,
            full_range: true,
            bt709: false,
        };
        let (ls, lr) = mpsc::sync_channel(8);
        let (rs, rr) = mpsc::sync_channel(8);
        let (os, or) = mpsc::sync_channel(8);
        for t in [0.0, 1.0, 2.0] {
            ls.send(mk(4, t, 1)).unwrap();
        }
        for t in [1.0, 2.0] {
            rs.send(mk(4, t, 2)).unwrap();
        }
        drop((ls, rs));
        compose_loop(lr, rr, 0.5, os, || {});
        let times: Vec<f64> = or.iter().map(|f| f.time).collect();
        assert_eq!(times, vec![1.0, 2.0]);
    }
}
