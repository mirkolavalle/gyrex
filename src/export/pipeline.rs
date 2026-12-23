//! The frames of an export, from the video to the drawn image, one thread per stage connected by
//! small bounded channels:
//!   decode → [seam workers] → in-order prepare → GPU draw → (the calling thread) encode.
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
use crate::gpu::render::{Params, Projection, Renderer, YuvImage};
use crate::insta360::lenses::Lenses;
use crate::insta360::seam::{Measurement, SECTORS, SeamProbe, SeamTracker, Shift};
use crate::insta360::stabilization::{self, Stabilizer};
use crate::insta360::trailer::Trailer;
use crate::media::video::{Frame, SteadyReader};

/// A decoded frame with its number.
type Numbered = (u64, Frame);
/// The same with its seam measurement (`None` without the dynamic seam).
type Measured = (u64, Frame, Option<Measurement>);
/// What the draw stage gets: the frame and how to draw it.
type ToDraw = (Frame, Params);
/// What comes out of it: frame time (s) and the drawn planes.
type Drawn = (f64, YuvImage);

/// Everything ready to read and draw the span of a job.
pub struct Pipeline<'a> {
    reader: SteadyReader,
    stages: Stages<'a>,
}

/// What the stages share.
struct Stages<'a> {
    job: &'a Job,
    cancel: &'a AtomicBool,
    trailer: Option<Trailer>,
    stabilizer: Option<Stabilizer>,
    timings: Timings,
    /// The first error of any stage (the others just stop when their channels close).
    failure: Mutex<Option<String>>,
}

impl<'a> Pipeline<'a> {
    pub fn open(job: &'a Job, cancel: &'a AtomicBool) -> Result<Self, String> {
        let trailer = Trailer::read(&job.video).unwrap_or(None);
        let mut stabilizer = trailer.as_ref().and_then(Stabilizer::from_trailer);
        if let (Some(s), Some(offset)) = (&mut stabilizer, job.gyro_offset_ms) {
            s.set_offset(offset);
        }
        let reader = SteadyReader::open(&job.video, job.span.0)?;
        let stages = Stages { job, cancel, trailer, stabilizer, timings: Timings::default(), failure: Mutex::new(None) };
        Ok(Self { reader, stages })
    }

    /// Absolute time (s) of the start of the video, to add to the times of the frames.
    pub fn start_seconds(&self) -> f64 {
        self.reader.start_seconds()
    }

    /// Hands every drawn frame of the span to `encode`, in order and in this thread, with its
    /// time in seconds from the start of the video. `Ok(false)` if cancelled.
    pub fn run(
        self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        mut encode: impl FnMut(f64, YuvImage) -> Result<(), String>,
    ) -> Result<bool, String> {
        let Self { reader, stages } = self;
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

            scope.spawn(move || stages.decode(reader, permit_tx, work_tx));
            // shared by the workers and dropped with the last of them
            let work_rx = Arc::new(Mutex::new(work_rx));
            for _ in 0..workers {
                let (work_rx, done_tx) = (Arc::clone(&work_rx), done_tx.clone());
                scope.spawn(move || stages.measure_seam(&work_rx, done_tx));
            }
            drop((work_rx, done_tx));
            scope.spawn(move || stages.prepare(done_rx, permit_rx, draw_tx));
            // device and queue can be used from any thread
            scope.spawn(move || stages.draw(device, queue, draw_rx, image_tx));

            for (time, image) in image_rx {
                if stages.cancel.load(Ordering::Relaxed) {
                    return Ok(false);
                }
                let t = Instant::now();
                encode(time, image)?;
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
    /// Numbers the frames; stops at the end of the span or when cancelled.
    fn decode(&self, mut reader: SteadyReader, permits: SyncSender<()>, work: SyncSender<Numbered>) {
        for n in 0.. {
            let t = Instant::now();
            let next = reader.next_blocking();
            Timings::add(&self.timings.decode, t);
            let frame = match next {
                Ok(Some(frame)) => frame,
                Ok(None) => return,
                Err(e) => return self.fail(e),
            };
            if frame.time >= self.job.span.1 || self.cancel.load(Ordering::Relaxed) {
                return;
            }
            if permits.send(()).is_err() || work.send((n, frame)).is_err() {
                return;
            }
        }
    }

    /// One of the seam workers: any of them takes the next frame.
    fn measure_seam(&self, work: &Mutex<Receiver<Numbered>>, done: SyncSender<Measured>) {
        let mut probe: Option<SeamProbe> = None;
        loop {
            let Ok((n, frame)) = work.lock().unwrap().recv() else { return };
            let measurement = self.job.dynamic_seam.then(|| {
                let t = Instant::now();
                let probe = probe.get_or_insert_with(|| SeamProbe::new(self.lenses(&frame), frame.width, frame.height));
                let m = probe.measure(&frame.y, 1);
                Timings::add(&self.timings.seam, t);
                m
            });
            if done.send((n, frame, measurement)).is_err() {
                return;
            }
        }
    }

    /// Puts the frames back in order and works out how to draw each one.
    fn prepare(&self, done: Receiver<Measured>, permits: Receiver<()>, draw: SyncSender<ToDraw>) {
        let mut pending: BTreeMap<u64, (Frame, Option<Measurement>)> = BTreeMap::new();
        let mut next = 0u64;
        let mut seam: Option<SeamTracker> = None;
        for (n, frame, measurement) in done {
            pending.insert(n, (frame, measurement));
            while let Some((frame, measurement)) = pending.remove(&next) {
                let t = Instant::now();
                let params = self.params(&frame, measurement, &mut seam);
                Timings::add(&self.timings.prepare, t);
                next += 1;
                // frees the place of this frame for the decoder
                let _ = permits.recv();
                if draw.send((frame, params)).is_err() {
                    return;
                }
            }
        }
    }

    /// How to draw `frame`: stabilization, seam and framing.
    fn params(&self, frame: &Frame, measurement: Option<Measurement>, seam: &mut Option<SeamTracker>) -> Params {
        let job = self.job;
        let correction = self.stabilizer.as_ref().map_or(stabilization::IDENTITY, |s| s.correction(frame.time, job.stabilization));
        let seam_shifts = match measurement {
            Some(m) => {
                let tracker = seam.get_or_insert_with(|| SeamTracker::new(self.lenses(frame), frame.width, frame.height));
                tracker.apply(m);
                tracker.shifts()
            }
            None => [Shift::default(); SECTORS],
        };
        let (projection, [yaw, pitch, roll]) = match job.format {
            Format::Spherical => (Projection::Equirectangular, [0.0; 3]),
            Format::Flat => {
                // same time base as the stabilization: seconds from the start of the video
                let f = job.framing_at(frame.time);
                (Projection::flat(f.fov, job.size), [f.yaw, f.pitch, f.roll])
            }
        };
        Params { projection, yaw, pitch, roll, correction, seam_shifts, color: job.color }
    }

    /// Draws the frames on the graphics card and reads them back.
    fn draw(&self, device: &wgpu::Device, queue: &wgpu::Queue, frames: Receiver<ToDraw>, images: SyncSender<Drawn>) {
        let mut renderer: Option<Renderer> = None;
        for (frame, params) in frames {
            let t = Instant::now();
            let renderer = renderer.get_or_insert_with(|| Renderer::new(device, queue, self.job.size, self.lenses(&frame)));
            let image = renderer.render(&frame, &params);
            Timings::add(&self.timings.draw, t);
            match image {
                Ok(image) => {
                    if images.send((frame.time, image)).is_err() {
                        return;
                    }
                }
                Err(e) => return self.fail(e),
            }
        }
    }

    fn lenses(&self, frame: &Frame) -> Lenses {
        Lenses::from_trailer(self.trailer.as_ref(), frame.width as f32, frame.height as f32)
    }

    fn fail(&self, e: String) {
        self.failure.lock().unwrap().get_or_insert(e);
    }
}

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
            "export, ms of work per frame ({frames} frames, {:.1} fps): decode (wait) {:.1}, seam {:.1}, prepare {:.1}, draw {:.1}, encode+audio {:.1}",
            frames as f64 / wall.as_secs_f64().max(1e-3),
            ms(&self.decode),
            ms(&self.seam),
            ms(&self.prepare),
            ms(&self.draw),
            ms(&self.encode)
        );
    }
}
