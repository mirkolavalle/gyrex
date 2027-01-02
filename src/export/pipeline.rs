//! The frames of an export, from the video to the drawn image, one thread per stage connected by
//! small bounded channels:
//!   decode and take in → [seam workers] → in-order prepare → GPU draw → (the calling thread) encode.
//! Only `index`-ordered work is sequential (the tracker's temporal smoothing, the encoder);
//! the seam measurements of different frames run in parallel.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui_wgpu::wgpu;

use crate::export::{Engine, Format, Job};
use crate::gpu::{self, direct};
use crate::gpu::intake::{Input, Intake, Strips, within_memory};
use crate::gpu::render::{Params, Projection, Renderer, YuvImage};
use crate::insta360::lenses::Lenses;
use crate::insta360::seam::{Measurement, SECTORS, SeamProbe, SeamTracker, Shift};
use crate::insta360::stabilization::{Correction, Stabilizer};
use crate::insta360::trailer::Trailer;
use crate::media::hwdecode::DecodeOn;
use crate::media::stuck::Watch;
use crate::media::video::{Picture, SteadyReader};
use crate::reframe::speed::Turns;
use crate::tr;

/// A decoded frame with its place and, if it is on the graphics card, what the seam needs of it.
type Numbered = (Place, Input, Option<Strips>);
/// The same with its seam measurement (`None` without the dynamic seam).
type Measured = (Place, Input, Option<Measurement>);
/// What the draw stage gets: the frame, how to draw it and how many times it goes in the file.
type ToDraw = (Input, Params, u64);
/// What comes out of it: frame time (s), the drawn planes and how many times.
type Drawn = (f64, YuvImage, u64);

/// A frame among those to draw.
#[derive(Clone, Copy)]
struct Place {
    number: u64,
    /// How many times in a row it goes in the file: more than one where the video is slowed down.
    times: u64,
}

/// Why an export takes longer than this computer's graphics card allows with other videos.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Slower {
    /// The frames pass through the computer's memory.
    Memory,
    /// The other card decodes, because the chosen one cannot.
    OtherCard,
    /// The CPU decodes.
    Cpu,
}

/// Since when the graphics card has been working for the stages that wait for it.
#[derive(Default)]
pub struct CardWatch {
    take: Watch,
    draw: Watch,
}

impl CardWatch {
    /// Whether the card does not answer any more.
    pub fn expired(&self) -> bool {
        self.take.expired() || self.draw.expired()
    }
}

/// What to read of a video (seconds).
pub struct Part {
    pub start: f64,
    pub end: f64,
    /// From a frame to the next one.
    pub period: f64,
}

/// Everything ready to read and draw a span of a job.
pub struct Pipeline<'a> {
    reader: SteadyReader<Picture>,
    renderer: Renderer,
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    stages: Stages<'a>,
}

/// What the stages share.
struct Stages<'a> {
    job: &'a Job,
    /// Where to stop (seconds).
    end: f64,
    /// Seconds from a frame to the next one.
    period: f64,
    cancel: &'a AtomicBool,
    watch: &'a CardWatch,
    /// Told how the frames travel, when it changes.
    slower: &'a (dyn Fn(Option<Slower>) + Sync),
    trailer: Option<Trailer>,
    stabilizer: Option<Stabilizer>,
    timings: Timings,
    /// The first error of any stage (the others just stop when their channels close).
    failure: Mutex<Option<String>>,
}

impl<'a> Pipeline<'a> {
    /// The frames are drawn with `device`; they stay on its graphics card if it is the one that decodes.
    /// `slower` is called when it becomes known, or changes, why the export is slow (`None` = it is not).
    pub fn open(
        job: &'a Job,
        Part { start, end, period }: Part,
        device: &'a wgpu::Device,
        queue: &'a wgpu::Queue,
        cancel: &'a AtomicBool,
        watch: &'a CardWatch,
        slower: &'a (dyn Fn(Option<Slower>) + Sync),
    ) -> Result<Self, String> {
        let trailer = Trailer::read(&job.video).unwrap_or(None);
        let stabilizer = trailer.as_ref().and_then(Stabilizer::from_trailer);
        let mut reader = SteadyReader::open_for_export(&job.video, start, direct::supported(device))?;
        let stages = Stages { job, end, period, cancel, watch, slower, trailer, stabilizer, timings: Timings::default(), failure: Mutex::new(None) };
        // Drawing takes its memory now, because it cannot do without. If later there is too little for the
        // decoder, the CPU takes its place; the same if it has already taken too much.
        let prepare = |size| {
            within_memory(device, || {
                let mut renderer = Renderer::new(device, queue, job.size, stages.lenses(size));
                renderer.expect_frames(size);
                renderer
            })
        };
        let renderer = match prepare(reader.size()) {
            Some(renderer) => renderer,
            None => {
                eprintln!("little memory on the graphics card: decoding with the CPU");
                reader.leave_the_card()?;
                prepare(reader.size()).ok_or_else(|| tr!("error-export-gpu-memory"))?
            }
        };
        Ok(Self { reader, renderer, device, queue, stages })
    }

    /// Absolute time (s) of the start of the video, to add to the times of the frames.
    pub fn start_seconds(&self) -> f64 {
        self.reader.start_seconds()
    }

    /// Hands every drawn frame of the span to `encode`, in order and in this thread, with its
    /// time in seconds from the start of the video and how many times it goes in the file.
    /// `Ok(false)` if cancelled.
    pub fn run(self, mut encode: impl FnMut(f64, YuvImage, u64) -> Result<(), String>) -> Result<bool, String> {
        let Self { reader, renderer, device, queue, stages } = self;
        let clock = Instant::now();
        let mut frames = 0u64;
        let workers = seam_workers(stages.job.engine);
        // frames between the decoder and the end of `prepare`: workers busy + a few waiting
        let in_flight = workers + 2;

        let whole = thread::scope(|scope| -> Result<bool, String> {
            // Every receiver belongs to its stage, the last one to this closure: whoever ends
            // first (also on error or cancel) closes its channels, and that unblocks the others.
            let (work_tx, work_rx) = mpsc::sync_channel::<Numbered>(2);
            let (permit_tx, permit_rx) = mpsc::sync_channel::<()>(in_flight);
            let (done_tx, done_rx) = mpsc::sync_channel::<Measured>(in_flight);
            let (draw_tx, draw_rx) = mpsc::sync_channel::<ToDraw>(2);
            let (image_tx, image_rx) = mpsc::sync_channel::<Drawn>(2);
            let stages = &stages;

            scope.spawn(move || stages.decode(reader, Intake::new(device, queue, &stages.watch.take), permit_tx, work_tx));
            // shared by the workers and dropped with the last of them
            let work_rx = Arc::new(Mutex::new(work_rx));
            for _ in 0..workers {
                let (work_rx, done_tx) = (Arc::clone(&work_rx), done_tx.clone());
                scope.spawn(move || stages.measure_seam(&work_rx, done_tx));
            }
            drop((work_rx, done_tx));
            scope.spawn(move || stages.prepare(done_rx, permit_rx, draw_tx));
            // device and queue can be used from any thread
            scope.spawn(move || stages.draw(device, renderer, draw_rx, image_tx));

            for (time, image, times) in image_rx {
                if stages.cancel.load(Ordering::Relaxed) {
                    return Ok(false);
                }
                let t = Instant::now();
                encode(time, image, times)?;
                Timings::add(&stages.timings.encode, t);
                frames += 1;
            }
            Ok(true)
        })?;
        if let Some(e) = stages.failure.into_inner().unwrap() {
            return Err(e);
        }
        if !whole || stages.cancel.load(Ordering::Relaxed) {
            return Ok(false);
        }
        stages.timings.report(frames, clock.elapsed());
        Ok(true)
    }
}

impl Stages<'_> {
    /// Numbers the frames, without those that a faster part leaves out; stops at the end of the span or when cancelled.
    fn decode(&self, mut reader: SteadyReader<Picture>, mut intake: Intake<'_>, permits: SyncSender<()>, work: SyncSender<Numbered>) {
        let mut probe: Option<SeamProbe> = None;
        let mut said = None;
        let mut turns = Turns::new(self.job.speeds.clone(), self.period);
        // the last one that had its turn: after a failure it comes again
        let mut turn = (f64::MIN, 0);
        let mut number = 0;
        loop {
            let t = Instant::now();
            let next = reader.next_blocking();
            Timings::add(&self.timings.decode, t);
            let picture = match next {
                Ok(Some(picture)) => picture,
                Ok(None) => return,
                Err(e) => return self.fail(e),
            };
            let time = picture.time();
            if time >= self.end || self.cancel.load(Ordering::Relaxed) {
                return;
            }
            if time > turn.0 {
                turn = (time, turns.next(time));
            }
            let times = turn.1;
            if times == 0 {
                continue;
            }
            let t = Instant::now();
            let probe = self.job.dynamic_seam.then(|| &*probe.get_or_insert_with(|| self.probe(picture.size())));
            let taken = intake.take(picture, probe);
            Timings::add(&self.timings.take, t);
            let (input, strips) = match taken {
                Ok(taken) => taken,
                Err(e) => {
                    eprintln!("export, frames through memory from {time:.2} s: {e}");
                    match reader.pass_through_memory(time) {
                        Ok(()) => continue,
                        Err(e) => return self.fail(e),
                    }
                }
            };
            let slower = match (&input, reader.decoding().card) {
                (Input::Card(_), _) => None,
                (Input::Memory(_), Some(DecodeOn::Chosen)) => Some(Slower::Memory),
                (Input::Memory(_), Some(DecodeOn::Other)) => Some(Slower::OtherCard),
                (Input::Memory(_), None) => Some(Slower::Cpu),
            };
            if slower != said {
                (self.slower)(slower);
                said = slower;
            }
            if permits.send(()).is_err() || work.send((Place { number, times }, input, strips)).is_err() {
                return;
            }
            number += 1;
        }
    }

    /// One of the seam workers: any of them takes the next frame.
    fn measure_seam(&self, work: &Mutex<Receiver<Numbered>>, done: SyncSender<Measured>) {
        let mut probe: Option<SeamProbe> = None;
        loop {
            let Ok((place, input, strips)) = work.lock().unwrap().recv() else { return };
            let measurement = self.job.dynamic_seam.then(|| {
                let t = Instant::now();
                let probe = probe.get_or_insert_with(|| self.probe(input.size()));
                let m = match (&input, strips) {
                    (Input::Memory(frame), _) => probe.measure(&frame.y, 1),
                    (Input::Card(_), strips) => probe.measure_strips(&strips.unwrap_or_default(), 1),
                };
                Timings::add(&self.timings.seam, t);
                m
            });
            if done.send((place, input, measurement)).is_err() {
                return;
            }
        }
    }

    /// Puts the frames back in order and works out how to draw each one.
    fn prepare(&self, done: Receiver<Measured>, permits: Receiver<()>, draw: SyncSender<ToDraw>) {
        let mut pending: BTreeMap<u64, (Input, Option<Measurement>, u64)> = BTreeMap::new();
        let mut next = 0u64;
        let mut seam: Option<SeamTracker> = None;
        for (place, input, measurement) in done {
            pending.insert(place.number, (input, measurement, place.times));
            while let Some((input, measurement, times)) = pending.remove(&next) {
                let t = Instant::now();
                let params = self.params(&input, measurement, &mut seam);
                Timings::add(&self.timings.prepare, t);
                next += 1;
                // frees the place of this frame for the decoder
                let _ = permits.recv();
                if draw.send((input, params, times)).is_err() {
                    return;
                }
            }
        }
    }

    /// How to draw `input`: stabilization, seam and framing.
    fn params(&self, input: &Input, measurement: Option<Measurement>, seam: &mut Option<SeamTracker>) -> Params {
        let job = self.job;
        // seconds from the start of the video, for the stabilization as for the framing
        let time = input.time();
        let correction =
            self.stabilizer.as_ref().map_or(Correction::NONE, |s| s.correction(time, job.stabilization, job.rolling_shutter));
        let seam_shifts = match measurement {
            Some(m) => {
                let tracker = seam.get_or_insert_with(|| {
                    let size = input.size();
                    SeamTracker::new(self.lenses(size), size[0], size[1])
                });
                tracker.apply(m);
                tracker.shifts()
            }
            None => [Shift::default(); SECTORS],
        };
        let (projection, [yaw, pitch, roll]) = match job.format {
            Format::Spherical => (Projection::Equirectangular, [job.framing.yaw, 0.0, 0.0]),
            Format::Flat => {
                let f = job.framing_at(time);
                (Projection::flat(f.fov, job.size), [f.yaw, f.pitch, f.roll])
            }
        };
        Params { projection, yaw, pitch, roll, correction, seam_shifts, color: job.color }
    }

    /// Draws the frames on the graphics card and reads them back.
    fn draw(&self, device: &wgpu::Device, mut renderer: Renderer, frames: Receiver<ToDraw>, images: SyncSender<Drawn>) {
        let limited = gpu::time_limit(device).is_some();
        for (input, params, times) in frames {
            let t = Instant::now();
            let mut render = || {
                #[cfg(test)]
                crate::media::video::faults::block(FAULTY_DRAWING, input.time());
                within_memory(device, || renderer.render(&input, &params))
            };
            let image = if limited { self.watch.draw.during(render) } else { render() };
            let image = image.unwrap_or_else(|| Err(tr!("error-export-gpu-memory")));
            Timings::add(&self.timings.draw, t);
            match image {
                Ok(image) => {
                    if images.send((input.time(), image, times)).is_err() {
                        return;
                    }
                }
                Err(e) => return self.fail(e),
            }
        }
    }

    fn lenses(&self, [width, height]: [usize; 2]) -> Lenses {
        Lenses::from_trailer(self.trailer.as_ref(), width as f32, height as f32)
    }

    fn probe(&self, size: [usize; 2]) -> SeamProbe {
        SeamProbe::new(self.lenses(size), size[0], size[1])
    }

    fn fail(&self, e: String) {
        self.failure.lock().unwrap().get_or_insert(e);
    }
}

/// Stands for the stream in the `faults` of the tests.
#[cfg(test)]
pub const FAULTY_DRAWING: usize = usize::MAX - 2;

/// Number of threads that measure the seam of different frames at the same time. Each
/// measures one frame on a single thread (sectors in sequence): the frames are independent,
/// so this scales better than splitting one frame. The machine also runs the decoder
/// threads, the render thread and the encoder: with the GPU encoder (light) the seam gets
/// most of the cores, with x264/x265 (which use all the cores they find) about half.
fn seam_workers(engine: Engine) -> usize {
    let cores = thread::available_parallelism().map_or(4, |n| n.get());
    match engine {
        Engine::Gpu => cores.saturating_sub(4).max(2),
        Engine::Cpu => (cores / 2).max(2),
    }
}

/// Busy time of each pipeline stage (to find the bottleneck), summed over all its threads.
#[derive(Default)]
struct Timings {
    /// Waiting for the decoder.
    decode: AtomicU64,
    /// Copying into textures and reading the seam, for the frames that stay on the card.
    take: AtomicU64,
    /// Seam measurement (all workers together).
    seam: AtomicU64,
    /// Applying the seam measurements in order and preparing the parameters.
    prepare: AtomicU64,
    /// Drawing on the GPU and reading back.
    draw: AtomicU64,
    /// Encoding, writing and copying the audio.
    encode: AtomicU64,
}

impl Timings {
    /// Adds the time since `since` to `slot`.
    fn add(slot: &AtomicU64, since: Instant) {
        slot.fetch_add(since.elapsed().as_nanos() as u64, Ordering::Relaxed);
    }

    fn report(&self, frames: u64, wall: Duration) {
        let n = frames.max(1) as f64;
        let ms = |a: &AtomicU64| a.load(Ordering::Relaxed) as f64 / 1e6 / n;
        eprintln!(
            "export, ms of work per frame ({frames} frames, {:.1} fps): decode (wait) {:.1}, take in {:.1}, seam {:.1}, prepare {:.1}, draw {:.1}, encode+audio {:.1}",
            frames as f64 / wall.as_secs_f64().max(1e-3),
            ms(&self.decode),
            ms(&self.take),
            ms(&self.seam),
            ms(&self.prepare),
            ms(&self.draw),
            ms(&self.encode)
        );
    }
}
