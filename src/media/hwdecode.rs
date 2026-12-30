//! Hardware (VAAPI) decoding support: one shared device, and the `get_format` callback that
//! makes a decoder use it.

use std::ffi::{CStr, CString};
use std::os::fd::{BorrowedFd, OwnedFd};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use ffmpeg::ffi::{AVBufferRef, AVCodecContext, AVHWDeviceContext, AVHWDeviceType, AVPixelFormat};
use ffmpeg::format::Pixel;
use ffmpeg_next as ffmpeg;
use crate::media::memory::{self, Memory};
use crate::media::stuck;
use crate::tr;

/// Decoded frames that can wait to be taken while the decoder goes on.
pub const FRAMES_AHEAD: usize = 3;

/// How a graphics card decodes and encodes videos.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Api {
    /// Intel and AMD (VAAPI).
    Vaapi,
    /// NVIDIA with its own driver (NVDEC and NVENC).
    Nvidia,
}

/// A graphics card to try.
#[derive(Clone, PartialEq, Debug)]
struct Candidate {
    api: Api,
    /// Render node (`renderD128`…); `None` = the default device of ffmpeg.
    node: Option<String>,
    /// Address on the PCI bus (`0000:00:02.0`), if known.
    card: Option<String>,
    /// A screen is connected to it.
    screen: bool,
}

impl Candidate {
    /// What identifies the card in the settings.
    fn id(&self) -> Option<String> {
        self.card.clone().or_else(|| (self.api == Api::Nvidia).then(|| "nvidia".into()))
    }

    /// Its name for the user.
    fn name(&self) -> Option<String> {
        let id = self.id()?;
        let known = NAMES.get().and_then(|names| names.iter().find(|(card, _)| *card == id));
        Some(known.map(|(_, name)| short_name(name)).unwrap_or_else(|| match self.api {
            Api::Nvidia => "NVIDIA".into(),
            // no better name than its address
            Api::Vaapi => id,
        }))
    }
}

/// The card chosen in the settings, if any (its `id`).
static PREFERRED: OnceLock<String> = OnceLock::new();

/// Uses this card, if it is there and works. To be called at startup: the card stays the same
/// as long as the app is open.
pub fn prefer(id: &str) {
    let _ = PREFERRED.set(id.into());
}

/// Names of the cards, by PCI address, as their drivers give them.
static NAMES: OnceLock<Vec<(String, String)>> = OnceLock::new();

/// To be called with the cards found when the window opens.
pub fn set_names(names: Vec<(String, String)>) {
    let _ = NAMES.set(names);
}

/// "Intel(R) Iris(R) Xe Graphics (ADL GT2)" → "Intel Iris Xe Graphics".
fn short_name(name: &str) -> String {
    let name = name.replace("(R)", "").replace("(TM)", "");
    let name = name.split_once(" (").map_or(name.as_str(), |(n, _)| n);
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A card, to be shown to the user.
pub struct Card {
    pub id: String,
    pub name: String,
    pub memory: Option<Memory>,
    /// The one in use now.
    pub in_use: bool,
}

/// The cards that can be chosen, with their memory as it is now.
pub fn cards() -> Vec<Card> {
    let used = shared_device().and_then(|d| d.chosen.id());
    let describe = |c: Candidate| {
        let (id, name) = (c.id()?, c.name()?);
        Some(Card { memory: memory::of(c.api, c.card.as_deref()), in_use: used.as_ref() == Some(&id), id, name })
    };
    // always in the same order, whichever is preferred
    let mut cards: Vec<_> = candidates(None).into_iter().filter_map(describe).collect();
    cards.sort_by(|a, b| a.id.cmp(&b.id));
    cards
}

/// Names in a folder (none if it does not exist).
fn names(folder: impl AsRef<Path>) -> Vec<String> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries.map(|e| e.file_name().to_string_lossy().into_owned()).collect()
}

/// Whether a screen is connected to the card at this PCI address.
fn has_screen(card: &str) -> bool {
    let drm = Path::new("/sys/bus/pci/devices").join(card).join("drm");
    names(&drm).iter().any(|c| {
        let connectors = names(drm.join(c));
        connectors.iter().any(|n| {
            std::fs::read_to_string(drm.join(c).join(n).join("status")).is_ok_and(|s| s.trim() == "connected")
        })
    })
}

/// The cards of this computer, the `preferred` one first, then from the best.
fn candidates(preferred: Option<&str>) -> Vec<Candidate> {
    // this folder exists only with NVIDIA's own driver, the one that has NVDEC and NVENC
    let nvidia = names("/proc/driver/nvidia/gpus");
    let mut cards: Vec<_> = (128..136)
        .map(|n| format!("renderD{n}"))
        .filter(|n| Path::new("/dev/dri").join(n).exists())
        .map(|node| {
            let card = std::fs::canonicalize(format!("/sys/class/drm/{node}/device"))
                .ok()
                .and_then(|p| Some(p.file_name()?.to_string_lossy().into_owned()));
            let screen = card.as_deref().is_some_and(has_screen);
            Candidate { api: Api::Vaapi, node: Some(node), card, screen }
        })
        .filter(|c| !c.card.as_ref().is_some_and(|card| nvidia.contains(card)))
        .collect();
    if !nvidia.is_empty() {
        cards.push(Candidate {
            api: Api::Nvidia,
            node: None,
            screen: nvidia.iter().any(|card| has_screen(card)),
            // with more than one, NVIDIA's library chooses
            card: if let [only] = &nvidia[..] { Some(only.clone()) } else { None },
        });
    }
    sort_by_preference(&mut cards, preferred);
    // as a last resort, whatever ffmpeg finds
    cards.push(Candidate { api: Api::Vaapi, node: None, card: None, screen: false });
    cards
}

/// First the one chosen in the settings, then the cards with a screen: what they draw is already where it is shown. Among equals
/// VAAPI, whose frames stay on the card (`shares_images`).
fn sort_by_preference(cards: &mut [Candidate], preferred: Option<&str>) {
    cards.sort_by_key(|c| (preferred.is_none() || c.id().as_deref() != preferred, !c.screen, c.api == Api::Nvidia));
}

/// Opens the decoding device of a card. The caller owns the reference.
fn open_device(api: Api, node: Option<&str>) -> Option<*mut AVBufferRef> {
    let path = node.map(|n| CString::new(format!("/dev/dri/{n}")).expect("no NUL in the name"));
    let kind = match api {
        Api::Vaapi => AVHWDeviceType::AV_HWDEVICE_TYPE_VAAPI,
        Api::Nvidia => AVHWDeviceType::AV_HWDEVICE_TYPE_CUDA,
    };
    let mut device = std::ptr::null_mut();
    // SAFETY: `device` is a valid out pointer; the name is null or a NUL-terminated string.
    let r = unsafe {
        ffmpeg::ffi::av_hwdevice_ctx_create(
            &mut device,
            kind,
            path.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()),
            std::ptr::null_mut(),
            0,
        )
    };
    (r >= 0 && !device.is_null()).then_some(device)
}

/// Creates a new VAAPI device on the chosen card (`None` if it does not use VAAPI). The caller
/// owns the reference.
pub fn create_vaapi_device() -> Option<*mut AVBufferRef> {
    let chosen = &shared_device()?.chosen;
    (chosen.api == Api::Vaapi).then(|| open_device(Api::Vaapi, chosen.node.as_deref()))?
}

/// The shared decoding device. `AVBufferRef`s are reference counted and thread-safe.
struct SharedDevice {
    device: *mut AVBufferRef,
    chosen: Candidate,
}

// SAFETY: the buffer is only used to take new references (`av_buffer_ref`), which is thread-safe.
unsafe impl Send for SharedDevice {}
unsafe impl Sync for SharedDevice {}

/// The shared device, created on first use. It lives for the whole process.
fn shared_device() -> Option<&'static SharedDevice> {
    static DEVICE: OnceLock<Option<SharedDevice>> = OnceLock::new();
    DEVICE
        .get_or_init(|| {
            candidates(PREFERRED.get().map(String::as_str)).into_iter().find_map(|chosen| {
                let device = open_device(chosen.api, chosen.node.as_deref())?;
                Some(SharedDevice { device, chosen })
            })
        })
        .as_ref()
}

/// Another graphics card of this computer, if there is one: it decodes, passing through memory,
/// what the chosen one cannot.
fn other_device() -> Option<&'static SharedDevice> {
    static DEVICE: OnceLock<Option<SharedDevice>> = OnceLock::new();
    DEVICE
        .get_or_init(|| {
            let first = shared_device()?.chosen.card.as_deref()?;
            candidates(None).into_iter().filter(|c| c.card.as_deref().is_some_and(|c| c != first)).find_map(|chosen| {
                let device = open_device(chosen.api, chosen.node.as_deref())?;
                Some(SharedDevice { device, chosen })
            })
        })
        .as_ref()
}

/// Which graphics card decodes a stream.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum DecodeOn {
    Chosen,
    Other,
}

impl DecodeOn {
    fn device(self) -> Option<&'static SharedDevice> {
        match self {
            Self::Chosen => shared_device(),
            Self::Other => other_device(),
        }
    }

    /// The first of `cards` that can decode these images, as far as is known; with `spare`, only
    /// if it has memory to spare. `None` = leave it to the CPU.
    pub fn for_images(cards: &[Self], images: Images, spare: bool) -> Option<Self> {
        // the other is opened only if it is needed
        cards.iter().copied().find(|c| {
            !stuck::is_stuck(*c) && c.is_right(images) != Some(false) && c.device().is_some() && (!spare || c.has_room(images))
        })
    }

    /// Its name for the user; `None` if there is no such card.
    pub fn name(self) -> Option<String> {
        self.device()?.chosen.name()
    }

    /// Whether it decodes these images well; `None` = not checked yet.
    pub fn is_right(self, images: Images) -> Option<bool> {
        let checked = CHECKED.lock().unwrap_or_else(|e| e.into_inner());
        checked.iter().find(|(card, i, _)| (*card, *i) == (self, images)).map(|(_, _, right)| *right)
    }

    /// Remembers the outcome of a check, until the app is closed.
    pub fn set_right(self, images: Images, right: bool) {
        CHECKED.lock().unwrap_or_else(|e| e.into_inner()).push((self, images, right));
    }

    /// Whether a decoder of these images that has just failed did not have enough memory. A bit more than it takes,
    /// which is only known about.
    pub fn is_short_of_memory(self, Images { width, height, ten_bits, .. }: Images) -> bool {
        let Some(chosen) = self.device().map(|d| &d.chosen) else { return false };
        let needed = decoder_memory(width, height) * (1 + u64::from(ten_bits));
        memory::of(chosen.api, chosen.card.as_deref()).is_some_and(|m| m.free < needed + needed / 4)
    }

    /// Whether it has room for one more decoder for the work in the background, which can also be
    /// done elsewhere. If its memory is unknown, it is tried. 10-bit images take twice as much.
    fn has_room(self, Images { width, height, ten_bits, .. }: Images) -> bool {
        let Some(chosen) = self.device().map(|d| &d.chosen) else { return false };
        let Some(memory) = memory::of(chosen.api, chosen.card.as_deref()) else { return true };
        let promised = if self == Self::Chosen { PROMISED.load(Ordering::Relaxed) } else { 0 };
        let fits = memory.has_room(decoder_memory(width, height) * (1 + u64::from(ten_bits)) + promised);
        static SAID: AtomicBool = AtomicBool::new(false);
        if !fits && !SAID.swap(true, Ordering::Relaxed) {
            eprintln!("little memory left for the graphics card ({} MB): background work elsewhere", memory.free >> 20);
        }
        fits
    }
}

/// A kind of images, that a card decodes well or not. An NVIDIA T550 (driver 620) fills with
/// stripes the 10-bit HEVC ones of 4864 and 4912 pixels, without any error; 3840 are right.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Images {
    pub codec: ffmpeg::codec::Id,
    pub width: u32,
    pub height: u32,
    pub ten_bits: bool,
}

/// What has been found of the images decoded by each card (see `video/check.rs`).
static CHECKED: Mutex<Vec<(DecodeOn, Images, bool)>> = Mutex::new(Vec::new());

/// PCI address of the graphics card that decodes. Drawing on the same one, the frames never
/// leave it: many laptops have two.
pub fn card() -> Option<&'static str> {
    shared_device()?.chosen.card.as_deref()
}

/// How the chosen card decodes and encodes (`None` = no card can).
pub fn api() -> Option<Api> {
    Some(shared_device()?.chosen.api)
}

/// Whether the chosen card can give `bytes` and still have some for the rest. One that uses the computer's
/// memory always can: elsewhere the same images would take that memory anyway.
pub fn has_spare(bytes: u64) -> bool {
    let Some(chosen) = shared_device().map(|d| &d.chosen) else { return false };
    memory::of(chosen.api, chosen.card.as_deref()).is_none_or(|m| m.shared || m.has_room(bytes))
}

/// Images in the memory of an open decoder, about: with the X5 (3840×3840, 22 MB each) an Intel
/// card takes 456 MB and an NVIDIA 440.
const DECODER_IMAGES: u64 = 20;

/// Memory that a decoder of images of this size takes, in bytes.
pub fn decoder_memory(width: u32, height: u32) -> u64 {
    u64::from(width) * u64::from(height) * 3 / 2 * DECODER_IMAGES
}

/// Memory that the player has just freed and is about to take again.
static PROMISED: AtomicU64 = AtomicU64::new(0);

/// While it lives, the work in the background leaves this memory to the player.
pub struct Promise(u64);

impl Promise {
    pub fn new(bytes: u64) -> Self {
        PROMISED.fetch_add(bytes, Ordering::Relaxed);
        Self(bytes)
    }
}

impl Drop for Promise {
    fn drop(&mut self) {
        PROMISED.fetch_sub(self.0, Ordering::Relaxed);
    }
}

/// Whether the decoded images can be drawn without leaving the card: as DMA-BUFs with VAAPI,
/// copied by CUDA into textures with NVIDIA.
pub fn shares_images() -> bool {
    api().is_some()
}

/// Images to add to those of a decoder whose frames stay on the card. NVIDIA's gives a copy of
/// each, so it needs none.
pub fn held_on_card() -> usize {
    if api() == Some(Api::Nvidia) { 0 } else { FRAMES_HELD }
}

/// Whether a decoded frame is in the memory of the graphics card.
pub fn on_card(format: Pixel) -> bool {
    matches!(format, Pixel::VAAPI | Pixel::CUDA)
}

/// Picks the pixel format of the decoding device when the decoder offers it, else the last
/// (software) one.
unsafe extern "C" fn get_format(ctx: *mut AVCodecContext, formats: *const AVPixelFormat) -> AVPixelFormat {
    let mut p = formats;
    // SAFETY: ffmpeg passes a list terminated by AV_PIX_FMT_NONE and a valid context, whose
    // device was set by `attach`.
    unsafe {
        let device = (*ctx).hw_device_ctx;
        let nvidia = !device.is_null()
            && (*(*device).data.cast::<AVHWDeviceContext>()).type_ == AVHWDeviceType::AV_HWDEVICE_TYPE_CUDA;
        let wanted = if nvidia { AVPixelFormat::AV_PIX_FMT_CUDA } else { AVPixelFormat::AV_PIX_FMT_VAAPI };
        let mut software = *formats;
        while *p != AVPixelFormat::AV_PIX_FMT_NONE {
            if *p == wanted {
                return *p;
            }
            software = *p;
            p = p.add(1);
        }
        software
    }
}

/// Makes `context` (not yet opened) decode on the graphics card, with `held` images more than the decoder
/// itself needs. Error text if the device is unusable.
pub fn attach(card: DecodeOn, context: &mut ffmpeg::codec::context::Context, held: usize) -> Result<(), String> {
    let device = card.device().ok_or("no graphics card can decode")?.device;
    // SAFETY: `device` is a valid buffer that lives for the whole process; `av_buffer_ref` gives
    // the codec context its own reference, which it releases when it is freed. The context is
    // valid and not opened yet, so setting these fields is allowed.
    unsafe {
        let r = ffmpeg::ffi::av_buffer_ref(device);
        if r.is_null() {
            return Err("out of memory".into());
        }
        let ctx = context.as_mut_ptr();
        (*ctx).hw_device_ctx = r;
        (*ctx).get_format = Some(get_format);
        (*ctx).extra_hw_frames = held as i32;
    }
    Ok(())
}

/// Copies a hardware frame into `dst` (system memory, normally NV12, or P010 if it is 10-bit). Properties are copied too.
pub fn download(src: &ffmpeg::frame::Video, dst: &mut ffmpeg::frame::Video) -> Result<(), String> {
    // SAFETY: both frames are valid; `dst` gets its buffers from the transfer.
    let r = unsafe { ffmpeg::ffi::av_hwframe_transfer_data(dst.as_mut_ptr(), src.as_ptr(), 0) };
    if r < 0 {
        return Err(tr!("error-hw-download", error = ffmpeg::Error::from(r).to_string()));
    }
    Ok(())
}

/// Makes images lighter on the card, before they are copied to memory: 8-bit (NV12) instead of
/// 10-bit, and smaller if they would not be copied in time (see `video/fit.rs`). On an Intel card the copy
/// of a 10-bit image then takes half the time. Only VAAPI: with NVIDIA it is slower.
pub struct Lighter {
    /// Owns the two filters.
    _graph: ffmpeg::filter::Graph,
    input: *mut ffmpeg::ffi::AVFilterContext,
    output: *mut ffmpeg::ffi::AVFilterContext,
}

impl Lighter {
    /// Whether the size of `f` can be changed on its card.
    pub fn can_resize(f: &ffmpeg::frame::Video) -> bool {
        f.format() == Pixel::VAAPI
    }

    /// Whether `f` is an image that this makes lighter; `height` = that of the copy, if smaller.
    pub fn suits(f: &ffmpeg::frame::Video, height: Option<u32>) -> bool {
        // SAFETY: the pointers are checked; a hardware frame's `hw_frames_ctx` holds an
        // `AVHWFramesContext`.
        unsafe {
            let frames = (*f.as_ptr()).hw_frames_ctx;
            f.format() == Pixel::VAAPI
                && !frames.is_null()
                && (height.is_some()
                    || (*(*frames).data.cast::<ffmpeg::ffi::AVHWFramesContext>()).sw_format == AVPixelFormat::AV_PIX_FMT_P010LE)
        }
    }

    /// For images like `f`. Error text if the card cannot do it.
    pub fn new(f: &ffmpeg::frame::Video, height: Option<u32>) -> Result<Self, String> {
        use ffmpeg::ffi::*;
        let height = height.unwrap_or(f.height());
        // even, for the chroma
        let width = (f.width() * height / f.height()) & !1;
        let arguments = CString::new(format!("w={width}:h={height}:format=nv12")).expect("no NUL in the arguments");
        let mut graph = ffmpeg::filter::Graph::new();
        let check = |r: i32| if r < 0 { Err(ffmpeg::Error::from(r).to_string()) } else { Ok(()) };
        // SAFETY: plain calls of ffmpeg on a valid graph, which owns the filters; the parameters
        // are copied by `av_buffersrc_parameters_set`, that takes its own reference to the images'
        // context, and then freed.
        unsafe {
            let g = graph.as_mut_ptr();
            let input = avfilter_graph_alloc_filter(g, avfilter_get_by_name(c"buffer".as_ptr()), c"in".as_ptr());
            let parameters = av_buffersrc_parameters_alloc();
            if input.is_null() || parameters.is_null() {
                av_free(parameters.cast());
                return Err("out of memory".into());
            }
            (*parameters).format = AVPixelFormat::AV_PIX_FMT_VAAPI as i32;
            (*parameters).width = f.width() as i32;
            (*parameters).height = f.height() as i32;
            (*parameters).time_base = AVRational { num: 1, den: 1000 };
            (*parameters).hw_frames_ctx = (*f.as_ptr()).hw_frames_ctx;
            let set = av_buffersrc_parameters_set(input, parameters);
            av_free(parameters.cast());
            check(set)?;
            check(avfilter_init_str(input, std::ptr::null()))?;
            let filter = |kind: &CStr, name: &CStr, arguments: *const std::ffi::c_char| {
                let mut made = std::ptr::null_mut();
                let kind = avfilter_get_by_name(kind.as_ptr());
                if kind.is_null() {
                    return Err("filter missing in ffmpeg".to_string());
                }
                check(avfilter_graph_create_filter(&mut made, kind, name.as_ptr(), arguments, std::ptr::null_mut(), g))?;
                Ok(made)
            };
            let scale = filter(c"scale_vaapi", c"lighter", arguments.as_ptr())?;
            let output = filter(c"buffersink", c"out", std::ptr::null())?;
            check(avfilter_link(input, 0, scale, 0))?;
            check(avfilter_link(scale, 0, output, 0))?;
            check(avfilter_graph_config(g, std::ptr::null_mut()))?;
            Ok(Self { _graph: graph, input, output })
        }
    }

    /// The lighter image, still on the card.
    pub fn convert(&mut self, f: &ffmpeg::frame::Video) -> Result<ffmpeg::frame::Video, String> {
        let mut out = ffmpeg::frame::Video::empty();
        // SAFETY: the filters live as long as the graph; with KEEP_REF `f` is not touched.
        let r = unsafe {
            let flags = ffmpeg::ffi::AV_BUFFERSRC_FLAG_KEEP_REF as i32;
            match ffmpeg::ffi::av_buffersrc_add_frame_flags(self.input, f.as_ptr().cast_mut(), flags) {
                r if r < 0 => r,
                _ => ffmpeg::ffi::av_buffersink_get_frame(self.output, out.as_mut_ptr()),
            }
        };
        if r < 0 { Err(ffmpeg::Error::from(r).to_string()) } else { Ok(out) }
    }
}

/// Frames that the player may hold while the decoder goes on, when they stay on the GPU:
/// waiting in the queues, shown, and measured for the seam.
const FRAMES_HELD: usize = 13;

/// Description of a shared image (`AVDRMFrameDescriptor`, hwcontext_drm.h; not in the bindings).
#[repr(C)]
struct DrmDescriptor {
    n_objects: i32,
    objects: [DrmObject; 4],
    n_layers: i32,
    layers: [DrmLayer; 4],
}

#[repr(C)]
struct DrmObject {
    fd: i32,
    size: usize,
    modifier: u64,
}

#[repr(C)]
struct DrmLayer {
    format: u32,
    n_planes: i32,
    planes: [DrmPlane; 4],
}

#[repr(C)]
struct DrmPlane {
    object: i32,
    offset: isize,
    pitch: isize,
}

/// One plane of a decoded image, to be seen as a texture.
pub struct CardPlane {
    pub fd: OwnedFd,
    pub modifier: u64,
    pub offset: u64,
    pub pitch: u64,
    pub width: u32,
    pub height: u32,
}

/// A decoded image that stays in the GPU's memory. The decoder does not reuse it while this lives.
pub struct CardImage {
    surface: ffmpeg::frame::Video,
    /// The same image, shared as DMA-BUF (VAAPI only).
    shared: Option<ffmpeg::frame::Video>,
}

/// A decoded image in CUDA's memory, valid while its `CardImage` lives.
pub struct CudaImage {
    pub context: *mut std::ffi::c_void,
    /// Address and bytes per row of luma and interleaved chroma.
    pub planes: [(u64, usize); 2],
    pub width: u32,
    pub height: u32,
    pub ten_bits: bool,
}

impl CardImage {
    /// Waits until the image is decoded.
    pub fn new(surface: ffmpeg::frame::Video) -> Result<Self, String> {
        if surface.format() == Pixel::CUDA {
            return Ok(Self { surface, shared: None });
        }
        let mut shared = ffmpeg::frame::Video::empty();
        // SAFETY: both frames are valid; the format says what kind of mapping is wanted.
        let r = unsafe {
            (*shared.as_mut_ptr()).format = AVPixelFormat::AV_PIX_FMT_DRM_PRIME as i32;
            ffmpeg::ffi::av_hwframe_map(shared.as_mut_ptr(), surface.as_ptr(), ffmpeg::ffi::AV_HWFRAME_MAP_READ as i32)
        };
        if r < 0 {
            return Err(format!("sharing a decoded image: {}", ffmpeg::Error::from(r)));
        }
        Ok(Self { surface, shared: Some(shared) })
    }

    pub fn width(&self) -> usize {
        self.surface.width() as usize
    }

    pub fn height(&self) -> usize {
        self.surface.height() as usize
    }

    /// Luma and interleaved chroma, and whether they are 10-bit (P010: 16 bits per value, the
    /// low 6 empty) instead of 8-bit (NV12). Error for other formats.
    pub fn planes(&self) -> Result<([CardPlane; 2], bool), String> {
        const NV12: [u32; 2] = [u32::from_le_bytes(*b"R8  "), u32::from_le_bytes(*b"GR88")];
        const P010: [u32; 2] = [u32::from_le_bytes(*b"R16 "), u32::from_le_bytes(*b"GR32")];
        // SAFETY: a mapped DRM_PRIME frame has its descriptor in `data[0]`, valid while it lives.
        let shared = self.shared.as_ref().ok_or("not shared as DMA-BUF")?;
        let d = unsafe { &*(*shared.as_ptr()).data[0].cast::<DrmDescriptor>() };
        let formats = [d.layers[0].format, d.layers[1].format];
        let one_plane_each = d.n_layers == 2 && d.layers[..2].iter().all(|l| l.n_planes == 1);
        if !one_plane_each || ![NV12, P010].contains(&formats) {
            return Err("decoded images in a format not handled on the GPU".into());
        }
        let plane = |i: usize| {
            let p = &d.layers[i].planes[0];
            let object = &d.objects[p.object as usize];
            // SAFETY: the descriptor stays open as long as `shared`.
            let fd = unsafe { BorrowedFd::borrow_raw(object.fd) }.try_clone_to_owned().map_err(|e| e.to_string())?;
            Ok::<_, String>(CardPlane {
                fd,
                modifier: object.modifier,
                offset: p.offset as u64,
                pitch: p.pitch as u64,
                width: self.surface.width() >> i,
                height: self.surface.height() >> i,
            })
        };
        Ok(([plane(0)?, plane(1)?], formats == P010))
    }

    /// The image in CUDA's memory, if NVIDIA's card decoded it. Error for formats not handled.
    pub fn cuda(&self) -> Option<Result<CudaImage, String>> {
        /// Start of `AVCUDADeviceContext` (hwcontext_cuda.h; not in the bindings).
        #[repr(C)]
        struct CudaDevice {
            context: *mut std::ffi::c_void,
        }
        (self.surface.format() == Pixel::CUDA).then(|| {
            // SAFETY: a frame in this format has the context of its images, of its device, and
            // two planes whose `data` are CUDA addresses.
            unsafe {
                let f = &*self.surface.as_ptr();
                let images = &*(*f.hw_frames_ctx).data.cast::<ffmpeg::ffi::AVHWFramesContext>();
                let ten_bits = match images.sw_format {
                    AVPixelFormat::AV_PIX_FMT_NV12 => false,
                    AVPixelFormat::AV_PIX_FMT_P010LE => true,
                    _ => return Err("decoded images in a format not handled on the GPU".into()),
                };
                let plane = |i: usize| (f.data[i] as u64, f.linesize[i] as usize);
                Ok(CudaImage {
                    context: (*(*images.device_ctx).hwctx.cast::<CudaDevice>()).context,
                    planes: [plane(0), plane(1)],
                    width: self.surface.width(),
                    height: self.surface.height(),
                    ten_bits,
                })
            }
        })
    }

    /// Copy in the computer's memory (slow: only for what is measured on the CPU).
    pub fn download(&self) -> Result<ffmpeg::frame::Video, String> {
        let mut copy = ffmpeg::frame::Video::empty();
        download(&self.surface, &mut copy)?;
        Ok(copy)
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn card(api: Api, name: &str, screen: bool) -> Candidate {
        Candidate { api, node: None, card: Some(name.into()), screen }
    }

    fn first(mut cards: Vec<Candidate>) -> String {
        sort_by_preference(&mut cards, None);
        cards[0].card.clone().unwrap()
    }

    #[test]
    fn memory_of_a_decoder() {
        // measured with the X5: 440–456 MB
        let mb = decoder_memory(3840, 3840) / (1024 * 1024);
        assert!((400..=480).contains(&mb), "{mb} MB");
    }

    #[test]
    fn the_card_with_the_screen_comes_first() {
        // laptop with two cards, screens on the integrated one
        assert_eq!(first(vec![card(Api::Vaapi, "nouveau", false), card(Api::Vaapi, "intel", true)]), "intel");
        assert_eq!(first(vec![card(Api::Nvidia, "nvidia", false), card(Api::Vaapi, "intel", true)]), "intel");
        // desktop computer with the screen on the NVIDIA, and one with only that
        assert_eq!(first(vec![card(Api::Vaapi, "intel", false), card(Api::Nvidia, "nvidia", true)]), "nvidia");
        assert_eq!(first(vec![card(Api::Nvidia, "nvidia", true)]), "nvidia");
        // a screen on both: the one whose frames stay on the card
        assert_eq!(first(vec![card(Api::Nvidia, "nvidia", true), card(Api::Vaapi, "intel", true)]), "intel");
    }

    #[test]
    fn the_card_of_the_settings_comes_first() {
        let cards = || vec![card(Api::Vaapi, "intel", true), card(Api::Nvidia, "nvidia", false)];
        let first = |preferred| {
            let mut cards = cards();
            sort_by_preference(&mut cards, preferred);
            cards[0].id().unwrap()
        };
        assert_eq!(first(None), "intel");
        assert_eq!(first(Some("nvidia")), "nvidia");
        assert_eq!(first(Some("intel")), "intel");
        // no longer there: as if nothing had been chosen
        assert_eq!(first(Some("removed")), "intel");
    }

    #[test]
    fn names_without_marks() {
        assert_eq!(short_name("Intel(R) Iris(R) Xe Graphics (ADL GT2)"), "Intel Iris Xe Graphics");
        assert_eq!(short_name("NVIDIA T550 Laptop GPU"), "NVIDIA T550 Laptop GPU");
        assert_eq!(short_name("AMD Radeon RX 6600 (RADV NAVI23)"), "AMD Radeon RX 6600");
    }

    /// `cargo test chosen_card -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn chosen_card() {
        ffmpeg::init().unwrap();
        println!("{:#?}", candidates(None));
        for c in cards() {
            println!("{} {}: {:?}, in use: {}", c.id, c.name, c.memory, c.in_use);
        }
        println!("chosen: {:?} {:?}, frames stay on the card: {}", api(), card_address(), shares_images());
    }

    fn card_address() -> Option<&'static str> {
        super::card()
    }
}
