//! The images decoded by an NVIDIA card, copied into textures without leaving the card. NVDEC
//! gives them in CUDA's memory, which Vulkan cannot see: so the textures are made by Vulkan in
//! memory that it can share, CUDA opens the same memory and copies the image there.

use std::ffi::{CStr, c_int, c_uint, c_void};
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use ash::vk;
use eframe::egui_wgpu::wgpu;
use wgpu::hal::api::Vulkan;

use crate::media::hwdecode::CudaImage;

/// Images copied and not yet drawn, at most: two frames of two lenses.
const IMAGES: usize = 4;

type Status = c_uint;
type Pointer = *mut c_void;

/// `CUDA_EXTERNAL_MEMORY_HANDLE_DESC`, for a file descriptor.
#[repr(C)]
struct MemoryHandle {
    kind: c_uint,
    /// A union of 16 bytes: the file descriptor is in the first four.
    fd: [u64; 2],
    size: u64,
    flags: c_uint,
    reserved: [c_uint; 16],
}

/// `CUDA_ARRAY3D_DESCRIPTOR`.
#[repr(C)]
struct ArrayDescriptor {
    width: usize,
    height: usize,
    depth: usize,
    format: c_uint,
    channels: c_uint,
    flags: c_uint,
}

/// `CUDA_EXTERNAL_MEMORY_MIPMAPPED_ARRAY_DESC`.
#[repr(C)]
struct MappedArray {
    offset: u64,
    array: ArrayDescriptor,
    levels: c_uint,
    reserved: [c_uint; 16],
}

/// `CUDA_MEMCPY2D`.
#[repr(C)]
struct Copy2D {
    src_x: usize,
    src_y: usize,
    src_kind: c_uint,
    src_host: Pointer,
    src_device: u64,
    src_array: Pointer,
    src_pitch: usize,
    dst_x: usize,
    dst_y: usize,
    dst_kind: c_uint,
    dst_host: Pointer,
    dst_device: u64,
    dst_array: Pointer,
    dst_pitch: usize,
    width: usize,
    height: usize,
}

/// The functions used of CUDA's library, which comes with NVIDIA's driver. They return 0 when
/// they succeed.
struct Cuda {
    push: unsafe extern "C" fn(Pointer) -> Status,
    pop: unsafe extern "C" fn(*mut Pointer) -> Status,
    import: unsafe extern "C" fn(*mut Pointer, *const MemoryHandle) -> Status,
    map: unsafe extern "C" fn(*mut Pointer, Pointer, *const MappedArray) -> Status,
    level: unsafe extern "C" fn(*mut Pointer, Pointer, c_uint) -> Status,
    unmap: unsafe extern "C" fn(Pointer) -> Status,
    release: unsafe extern "C" fn(Pointer) -> Status,
    copy: unsafe extern "C" fn(*const Copy2D) -> Status,
    wait: unsafe extern "C" fn() -> Status,
}

fn cuda() -> Option<&'static Cuda> {
    static CUDA: OnceLock<Option<Cuda>> = OnceLock::new();
    CUDA.get_or_init(|| {
        // SAFETY: plain C calls with NUL-terminated names. The library is never closed, so its
        // functions stay valid; their types are those of cuda.h, that the fields repeat.
        #[expect(clippy::missing_transmute_annotations, reason = "the types are those of the fields")]
        unsafe {
            let library = libc::dlopen(c"libcuda.so.1".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
            if library.is_null() {
                return None;
            }
            let find = |name: &CStr| Some(libc::dlsym(library, name.as_ptr())).filter(|f| !f.is_null());
            macro_rules! function {
                ($name:literal) => {
                    std::mem::transmute::<Pointer, _>(find($name)?)
                };
            }
            Some(Cuda {
                push: function!(c"cuCtxPushCurrent_v2"),
                pop: function!(c"cuCtxPopCurrent_v2"),
                import: function!(c"cuImportExternalMemory"),
                map: function!(c"cuExternalMemoryGetMappedMipmappedArray"),
                level: function!(c"cuMipmappedArrayGetLevel"),
                unmap: function!(c"cuMipmappedArrayDestroy"),
                release: function!(c"cuDestroyExternalMemory"),
                copy: function!(c"cuMemcpy2D_v2"),
                wait: function!(c"cuCtxSynchronize"),
            })
        }
    })
    .as_ref()
}

fn check(what: &str, status: Status) -> Result<(), String> {
    if status == 0 { Ok(()) } else { Err(format!("CUDA, {what}: error {status}")) }
}

/// Runs `work` with the decoder's CUDA context.
fn within<R>(cuda: &Cuda, context: Pointer, work: impl FnOnce() -> Result<R, String>) -> Result<R, String> {
    // SAFETY: the context belongs to the decoding device, which lives as long as the program.
    unsafe {
        check("context", (cuda.push)(context))?;
        let result = work();
        (cuda.pop)(&mut std::ptr::null_mut());
        result
    }
}

/// A texture whose memory CUDA sees as an array.
struct Plane {
    texture: wgpu::Texture,
    array: Pointer,
    mapped: Pointer,
    memory: Pointer,
    context: Pointer,
}

// SAFETY: CUDA's handles can be used by any thread that sets the context, as `within` does.
unsafe impl Send for Plane {}

impl Drop for Plane {
    fn drop(&mut self) {
        let Some(cuda) = cuda() else { return };
        let _ = within(cuda, self.context, || {
            // SAFETY: made by `Plane::new` and not used any more.
            unsafe {
                (cuda.unmap)(self.mapped);
                (cuda.release)(self.memory);
            }
            Ok(())
        });
    }
}

impl Plane {
    fn new(device: &wgpu::Device, cuda: &Cuda, context: Pointer, [width, height]: [u32; 2], channels: u32, ten_bits: bool) -> Result<Self, String> {
        let (format, raw_format) = match (channels, ten_bits) {
            (1, false) => (wgpu::TextureFormat::R8Unorm, vk::Format::R8_UNORM),
            (_, false) => (wgpu::TextureFormat::Rg8Unorm, vk::Format::R8G8_UNORM),
            (1, true) => (wgpu::TextureFormat::R16Uint, vk::Format::R16_UINT),
            (_, true) => (wgpu::TextureFormat::Rg16Uint, vk::Format::R16G16_UINT),
        };
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let (texture, fd, bytes) = shared_texture(device, size, format, raw_format)?;
        within(cuda, context, || {
            let handle = MemoryHandle {
                kind: 1, // opaque file descriptor, that CUDA closes
                fd: [fd as u64, 0],
                size: bytes,
                flags: 1, // memory for this image only
                reserved: [0; 16],
            };
            let mut memory = std::ptr::null_mut();
            // SAFETY: the descriptions are those of cuda.h, filled with what Vulkan has given.
            unsafe {
                if let Err(e) = check("shared memory", (cuda.import)(&mut memory, &handle)) {
                    libc::close(fd);
                    return Err(e);
                }
                let wanted = MappedArray {
                    offset: 0,
                    array: ArrayDescriptor {
                        width: width as usize,
                        height: height as usize,
                        depth: 0,
                        format: if ten_bits { 2 } else { 1 }, // unsigned, 16 or 8 bits
                        channels,
                        flags: 0,
                    },
                    levels: 1,
                    reserved: [0; 16],
                };
                let mut mapped = std::ptr::null_mut();
                if let Err(e) = check("shared image", (cuda.map)(&mut mapped, memory, &wanted)) {
                    (cuda.release)(memory);
                    return Err(e);
                }
                let mut plane = Self { texture, array: std::ptr::null_mut(), mapped, memory, context };
                check("shared image", (cuda.level)(&mut plane.array, mapped, 0))?;
                Ok(plane)
            }
        })
    }
}

/// A texture in memory that can be shared: the file descriptor of the memory, and its size.
fn shared_texture(
    device: &wgpu::Device,
    size: wgpu::Extent3d,
    format: wgpu::TextureFormat,
    raw_format: vk::Format,
) -> Result<(wgpu::Texture, c_int, u64), String> {
    const KIND: vk::ExternalMemoryHandleTypeFlags = vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD;
    let failed = |e: vk::Result| format!("texture shared with CUDA: {e}");
    // SAFETY: the usual calls to make an image with its own memory; what is made is destroyed if
    // a later step fails, and in the end belongs to the texture.
    unsafe {
        let (texture, fd, bytes) = {
            let hal = device.as_hal::<Vulkan>().ok_or("not drawing with Vulkan")?;
            let (raw, instance) = (hal.raw_device(), hal.shared_instance().raw_instance());
            let mut external = vk::ExternalMemoryImageCreateInfo::default().handle_types(KIND);
            let image = raw
                .create_image(
                    &vk::ImageCreateInfo::default()
                        .image_type(vk::ImageType::TYPE_2D)
                        .format(raw_format)
                        .extent(vk::Extent3D { width: size.width, height: size.height, depth: 1 })
                        .mip_levels(1)
                        .array_layers(1)
                        .samples(vk::SampleCountFlags::TYPE_1)
                        .tiling(vk::ImageTiling::OPTIMAL)
                        .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_SRC)
                        .push_next(&mut external),
                    None,
                )
                .map_err(failed)?;
            let needs = raw.get_image_memory_requirements(image);
            let kinds = instance.get_physical_device_memory_properties(hal.raw_physical_device());
            let own = (0..kinds.memory_type_count).find(|i| {
                needs.memory_type_bits & (1 << i) != 0
                    && kinds.memory_types[*i as usize].property_flags.contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
            });
            let mut export = vk::ExportMemoryAllocateInfo::default().handle_types(KIND);
            let mut only = vk::MemoryDedicatedAllocateInfo::default().image(image);
            let memory = raw.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(needs.size)
                    .memory_type_index(own.unwrap_or(0))
                    .push_next(&mut export)
                    .push_next(&mut only),
                None,
            );
            let memory = match memory {
                Ok(memory) => memory,
                Err(e) => {
                    raw.destroy_image(image, None);
                    return Err(failed(e));
                }
            };
            let share = ash::khr::external_memory_fd::Device::new(instance, raw);
            let fd = raw
                .bind_image_memory(image, memory, 0)
                .and_then(|()| share.get_memory_fd(&vk::MemoryGetFdInfoKHR::default().memory(memory).handle_type(KIND)));
            let fd = match fd {
                Ok(fd) => fd,
                Err(e) => {
                    raw.destroy_image(image, None);
                    raw.free_memory(memory, None);
                    return Err(failed(e));
                }
            };
            let texture = hal.texture_from_raw(
                image,
                &wgpu::hal::TextureDescriptor {
                    label: Some("cuda"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUses::RESOURCE | wgpu::TextureUses::COPY_SRC,
                    memory_flags: wgpu::hal::MemoryFlags::empty(),
                    view_formats: Vec::new(),
                },
                None,
                wgpu::hal::vulkan::TextureMemory::Dedicated(memory),
            );
            (texture, fd, needs.size)
        };
        let texture = device.create_texture_from_hal::<Vulkan>(
            texture,
            &wgpu::TextureDescriptor {
                label: Some("cuda"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            },
            wgpu::TextureUses::UNINITIALIZED,
        );
        Ok((texture, fd, bytes))
    }
}

/// The two planes of an image.
struct Image {
    width: u32,
    height: u32,
    ten_bits: bool,
    planes: [Plane; 2],
    /// The card may still have to read it.
    busy: Arc<AtomicBool>,
}

/// The shared textures, used in turn.
#[derive(Default)]
pub struct Shared(Vec<Image>);

/// Luma and chroma of a copied image, to use until `Reading` is dropped.
pub type Copied = ([wgpu::Texture; 2], Reading);

/// While it lives, the image is not used for another frame.
pub struct Reading(Arc<AtomicBool>);

impl Drop for Reading {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Shared {
    /// Copies a decoded image. Error if the card that draws is not the one that decodes.
    pub fn copy(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, image: &CudaImage) -> Result<Copied, String> {
        if device.adapter_info().vendor != 0x10de {
            return Err("decoded by another graphics card".into());
        }
        let cuda = cuda().ok_or("CUDA is not available")?;
        let same = |i: &Image| (i.width, i.height, i.ten_bits) == (image.width, image.height, image.ten_bits);
        // those of another video
        self.0.retain(|i| same(i) || i.busy.load(Ordering::Acquire));
        let free = |all: &[Image]| all.iter().position(|i| same(i) && !i.busy.load(Ordering::Acquire));
        let index = match free(&self.0) {
            Some(i) => i,
            None if self.0.len() < IMAGES => {
                self.0.push(new_image(device, queue, cuda, image)?);
                self.0.len() - 1
            }
            None => {
                device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
                free(&self.0).ok_or("the graphics card does not finish drawing")?
            }
        };
        let target = &self.0[index];
        within(cuda, image.context, || {
            for (i, plane) in target.planes.iter().enumerate() {
                let what = Copy2D {
                    src_x: 0,
                    src_y: 0,
                    src_kind: 2, // the card's memory
                    src_host: std::ptr::null_mut(),
                    src_device: image.planes[i].0,
                    src_array: std::ptr::null_mut(),
                    src_pitch: image.planes[i].1,
                    dst_x: 0,
                    dst_y: 0,
                    dst_kind: 3, // an array
                    dst_host: std::ptr::null_mut(),
                    dst_device: 0,
                    dst_array: plane.array,
                    dst_pitch: 0,
                    // the chroma has half the columns, with two values each
                    width: image.width as usize * if image.ten_bits { 2 } else { 1 },
                    height: image.height as usize >> i,
                };
                // SAFETY: the decoded image and the array have at least this size.
                check("copy", unsafe { (cuda.copy)(&what) })?;
            }
            // Vulkan must find the copy finished
            // SAFETY: no arguments; the context is set.
            check("copy", unsafe { (cuda.wait)() })
        })?;
        target.busy.store(true, Ordering::Release);
        Ok(([target.planes[0].texture.clone(), target.planes[1].texture.clone()], Reading(Arc::clone(&target.busy))))
    }
}

fn new_image(device: &wgpu::Device, queue: &wgpu::Queue, cuda: &Cuda, image: &CudaImage) -> Result<Image, String> {
    let (width, height) = (image.width, image.height);
    let plane = |size, channels| Plane::new(device, cuda, image.context, size, channels, image.ten_bits);
    let planes = [plane([width, height], 1)?, plane([width / 2, height / 2], 2)?];
    // the first use of a texture may throw away what is in it: done now, before CUDA writes
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("cuda") });
    let state = wgpu::TextureUses::RESOURCE;
    encoder.transition_resources(
        std::iter::empty(),
        planes.iter().map(|p| wgpu::wgt::TextureTransition { texture: &p.texture, selector: None, state }),
    );
    queue.submit([encoder.finish()]);
    device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
    Ok(Image { width, height, ten_bits: image.ten_bits, planes, busy: Arc::default() })
}
