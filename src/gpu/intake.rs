//! Takes the frames to export into textures. Those that the graphics card has decoded stay there: only
//! what the seam needs is copied to the computer's memory. With 8K, copying whole frames took most
//! of the time of an export.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui_wgpu::wgpu;

use super::direct::Direct;
use super::seam_strips::SeamStrips;
use super::view360;
use crate::insta360::seam::SeamProbe;
use crate::media::hwdecode;
use crate::media::stuck::Watch;
use crate::media::video::{CardPicture, Frame, Picture};

/// Frames in textures at the same time, at most: being measured, waiting and being drawn. With 8K each
/// takes 60 MB.
const FRAMES: usize = 6;

const NO_MEMORY: &str = "not enough memory on the graphics card";

/// A frame ready to be measured and drawn.
#[expect(clippy::large_enum_variant, reason = "few at a time, and only moved")]
pub enum Input {
    /// Copied into textures when it is drawn.
    Memory(Arc<Frame>),
    Card(CardFrame),
}

impl Input {
    /// Width, with the lenses side by side, and height.
    pub fn size(&self) -> [usize; 2] {
        match self {
            Self::Memory(f) => [f.width, f.height],
            Self::Card(f) => f.size,
        }
    }

    pub fn time(&self) -> f64 {
        match self {
            Self::Memory(f) => f.time,
            Self::Card(f) => f.time,
        }
    }

    /// Whether the values have the full range, and the BT.709 matrix (see `Frame`).
    pub fn colors(&self) -> (bool, bool) {
        match self {
            Self::Memory(f) => (f.full_range, f.bt709),
            Self::Card(f) => (f.full_range, f.bt709),
        }
    }
}

type Planes = [wgpu::Texture; 3];

/// A frame that has not left the graphics card. Its textures are used again after it is dropped: by then the
/// card must have drawn it.
pub struct CardFrame {
    /// Always there until it is dropped.
    planes: Option<Planes>,
    back: Sender<Planes>,
    size: [usize; 2],
    time: f64,
    full_range: bool,
    bt709: bool,
}

impl CardFrame {
    pub fn planes(&self) -> [&wgpu::Texture; 3] {
        self.planes.as_ref().expect("still in use").each_ref()
    }
}

impl Drop for CardFrame {
    fn drop(&mut self) {
        if let Some(planes) = self.planes.take() {
            // nobody takes them back at the end of the export
            let _ = self.back.send(planes);
        }
    }
}

/// Four pixels for each point that the seam compares (see `SeamProbe::measure_strips`).
pub type Strips = Vec<[u8; 4]>;

pub struct Intake<'a> {
    device: wgpu::Device,
    queue: wgpu::Queue,
    direct: Option<Direct>,
    strips: Option<SeamStrips>,
    /// Textures no longer in use, and how many have been made.
    free: Receiver<Planes>,
    back: Sender<Planes>,
    made: usize,
    /// Since when the card has been copying.
    watch: &'a Watch,
}

impl<'a> Intake<'a> {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, watch: &'a Watch) -> Self {
        let (back, free) = mpsc::channel();
        Self { device: device.clone(), queue: queue.clone(), direct: None, strips: None, free, back, made: 0, watch }
    }

    /// Prepares `picture`; if it is on the card, with what `probe` (the same for all the frames) needs to
    /// measure the seam. An error means that this card cannot do it: the frame must pass through memory.
    pub fn take(&mut self, picture: Picture, probe: Option<&SeamProbe>) -> Result<(Input, Option<Strips>), String> {
        let size = picture.size();
        let picture = match picture {
            Picture::Memory(frame) => return Ok((Input::Memory(frame), None)),
            Picture::Card(picture) => picture,
        };
        #[cfg(test)]
        if crate::media::video::faults::hit(FAULTY_INTAKE, picture.time) {
            return Err("fault of the test".into());
        }
        // the first frames also prepare what the copies need
        let device = self.device.clone();
        within_memory(&device, || self.copy(picture, size, probe)).unwrap_or_else(|| Err(NO_MEMORY.into()))
    }

    fn copy(&mut self, picture: Arc<CardPicture>, size: [usize; 2], probe: Option<&SeamProbe>) -> Result<(Input, Option<Strips>), String> {
        let planes = self.textures(size)?;
        let frame = CardFrame {
            planes: Some(planes),
            back: self.back.clone(),
            size,
            time: picture.time,
            full_range: picture.full_range,
            bt709: picture.bt709,
        };
        let (device, queue) = (&self.device, &self.queue);
        // not the wait for free textures: that one depends on the encoder, which may well be slow
        let strips = self.watch.during(|| {
            #[cfg(test)]
            crate::media::video::faults::block(FAULTY_INTAKE, picture.time);
            self.direct.get_or_insert_with(|| Direct::new(device)).copy(device, queue, frame.planes(), &picture)?;
            let strips = probe.map(|probe| {
                let [luma, ..] = frame.planes();
                self.strips.get_or_insert_with(|| SeamStrips::new(device, queue, probe)).read(luma)
            });
            strips.transpose()
        })?;
        Ok((Input::Card(frame), strips))
    }

    /// Textures for a frame: free ones, else new ones; when there are enough, waits for the first
    /// to be free.
    fn textures(&mut self, size: [usize; 2]) -> Result<Planes, String> {
        if let Ok(planes) = self.free.try_recv() {
            return Ok(planes);
        }
        // all or nothing: the decoder too takes more memory in the first frames
        if self.made == 0 && !hwdecode::has_spare((FRAMES * size[0] * size[1] * 3 / 2) as u64) {
            return Err(NO_MEMORY.into());
        }
        if self.made < FRAMES {
            match within_memory(&self.device, || view360::create_plane_textures(&self.device, size)) {
                Some(planes) => {
                    self.made += 1;
                    return Ok(planes);
                }
                None if self.made == 0 => return Err(NO_MEMORY.into()),
                // those that there are will do
                None => {}
            }
        }
        self.free.recv().map_err(|e| e.to_string())
    }
}

/// What `work` gives; `None` if the graphics card has no memory for it (wgpu would panic).
pub fn within_memory<T>(device: &wgpu::Device, work: impl FnOnce() -> T) -> Option<T> {
    // what could not be created is not valid when it is used
    let invalid = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let result = work();
    let (memory, invalid) = (ready(memory.pop()), ready(invalid.pop()));
    match (memory, invalid) {
        (None, None) => Some(result),
        (None, Some(e)) => panic!("{e}"),
        (Some(_), _) => None,
    }
}

/// The error of a scope: outside a browser it is known at once.
fn ready<T>(error: impl Future<Output = Option<T>>) -> Option<T> {
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    match std::pin::pin!(error).poll(&mut context) {
        std::task::Poll::Ready(error) => error,
        std::task::Poll::Pending => None,
    }
}

/// Stands for the stream in the `faults` of the tests.
#[cfg(test)]
pub const FAULTY_INTAKE: usize = usize::MAX - 1;
