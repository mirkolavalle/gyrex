//! Takes the frames decoded by the GPU without passing through the computer's memory: the
//! decoder's images are shared as DMA-BUFs, seen as textures, and copied on the GPU into the
//! planes that the shader draws. With the X5 (44 MB per frame) the way through memory could
//! not keep up.

use std::sync::{Arc, Mutex};

use eframe::egui_wgpu::{RenderState, WgpuSetupCreateNew, wgpu};
use wgpu::hal::api::Vulkan;

use super::cuda;
use crate::media::hwdecode::{self, CardPlane};
use crate::media::video::CardPicture;

/// What the device must offer.
pub const FEATURE: wgpu::Features = wgpu::Features::VULKAN_EXTERNAL_MEMORY_DMA_BUF;

/// Whether this device can take the decoder's images.
pub fn supported(device: &wgpu::Device) -> bool {
    device.features().contains(FEATURE)
}

/// The usual limit of 8192 pixels is less than the widest frames (two lenses of 4912 pixels):
/// asks for all that the card can do.
fn allow_big_frames(device: &mut wgpu::DeviceDescriptor, adapter: &wgpu::Adapter) {
    let side = &mut device.required_limits.max_texture_dimension_2d;
    *side = adapter.limits().max_texture_dimension_2d.max(*side);
}

/// The device for an export, on the same card as the window but not the same device. To change the size of the
/// window wgpu waits until its device has nothing left to do: with an export that keeps giving it work that
/// fails, and the program stops.
pub fn for_export(rs: &RenderState) -> (wgpu::Device, wgpu::Queue) {
    let descriptor = (setup().device_descriptor)(&rs.adapter);
    block_on(rs.adapter.request_device(&descriptor)).unwrap_or_else(|e| {
        eprintln!("export: no device of its own: {e}");
        (rs.device.clone(), rs.queue.clone())
    })
}

fn block_on<T>(f: impl Future<Output = T>) -> T {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::yield_now();
    }
}

/// The GPU as the app opens it, but without a window. `GYREX_CARD`: PCI address of the card, as in the settings;
/// with `GYREX_MEMORY` the frames cannot stay there, and pass through memory.
#[cfg(test)]
pub fn without_window() -> (wgpu::Device, wgpu::Queue) {
    use eframe::egui_wgpu::WgpuConfiguration;
    if let Ok(card) = std::env::var("GYREX_CARD") {
        hwdecode::prefer(&card);
    }
    let mut setup = setup();
    if std::env::var("GYREX_MEMORY").is_ok() {
        let usual = setup.device_descriptor.clone();
        setup.device_descriptor = Arc::new(move |adapter| {
            let mut device = usual(adapter);
            device.required_features.remove(FEATURE);
            device
        });
    }
    let config = WgpuConfiguration { wgpu_setup: setup.into(), ..Default::default() };
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let rs = block_on(RenderState::create(&config, &instance, None, Default::default())).expect("GPU");
    println!("draws on {}", rs.adapter.get_info().name);
    (rs.device.clone(), rs.queue.clone())
}

/// How to open the GPU for the window: on the graphics card that decodes the videos, with what
/// is needed to share its images.
pub fn setup() -> WgpuSetupCreateNew {
    let mut setup = WgpuSetupCreateNew::without_display_handle();
    let usual = setup.device_descriptor.clone();
    setup.device_descriptor = Arc::new(move |adapter| {
        let mut device = usual(adapter);
        device.required_features |= adapter.features() & FEATURE;
        allow_big_frames(&mut device, adapter);
        device
    });
    // the user can still choose with wgpu's variable
    if wgpu::PowerPreference::from_env().is_none() {
        setup.native_adapter_selector = Some(Arc::new(|adapters, surface| {
            let vulkan = adapters.iter().map(|a| a.get_info()).filter(|i| i.backend == wgpu::Backend::Vulkan);
            hwdecode::set_names(vulkan.map(|i| (i.device_pci_bus_id, i.name)).collect());
            let decoder = hwdecode::card();
            adapters
                .iter()
                .filter(|a| surface.is_none_or(|s| a.is_surface_supported(s)))
                .max_by_key(|a| {
                    let info = a.get_info();
                    let vulkan = info.backend == wgpu::Backend::Vulkan;
                    let decodes = vulkan && decoder.is_some_and(|d| d == info.device_pci_bus_id);
                    let kind = match info.device_type {
                        wgpu::DeviceType::DiscreteGpu => 2,
                        wgpu::DeviceType::IntegratedGpu => 1,
                        wgpu::DeviceType::Cpu => -1,
                        _ => 0,
                    };
                    (decodes, kind, vulkan)
                })
                .cloned()
                .ok_or_else(|| "no usable graphics card".into())
        }));
    }
    setup
}

pub struct Direct {
    /// 8-bit images: the luma is copied as it is, the chroma is split.
    split: wgpu::RenderPipeline,
    /// 10-bit images: both are drawn, reduced to 8 bits.
    luma_10: wgpu::RenderPipeline,
    split_10: wgpu::RenderPipeline,
    /// For the images of an NVIDIA decoder.
    cuda: Mutex<cuda::Shared>,
}

impl Direct {
    pub fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("direct"),
            source: wgpu::ShaderSource::Wgsl(include_str!("direct.wgsl").into()),
        });
        let pipeline = |entry_point, planes: usize| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("direct"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(entry_point),
                targets: &vec![Some(wgpu::TextureFormat::R8Unorm.into()); planes],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            split: pipeline("fs_main", 2),
            luma_10: pipeline("fs_luma_10", 1),
            split_10: pipeline("fs_main_10", 2),
            cuda: Mutex::default(),
        }
    }

    /// Copies the images of `picture`, side by side, into the planes `[y, u, v]`.
    pub fn copy(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        [y, u, v]: [&wgpu::Texture; 3],
        picture: &Arc<CardPicture>,
    ) -> Result<(), String> {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("direct") });
        let [y_target, u_target, v_target] = [y, u, v].map(|t| {
            t.create_view(&wgpu::TextureViewDescriptor { mip_level_count: Some(1), ..Default::default() })
        });
        let mut x = 0;
        let mut copied = Vec::new();
        for image in &picture.images {
            let (luma, chroma, ten_bits) = if let Some(decoded) = image.cuda() {
                let decoded = decoded?;
                let mut shared = self.cuda.lock().unwrap_or_else(|e| e.into_inner());
                let ([luma, chroma], reading) = shared.copy(device, queue, &decoded)?;
                copied.push(reading);
                (luma, chroma, decoded.ten_bits)
            } else {
                use wgpu::TextureFormat::{R8Unorm, R16Uint, Rg8Unorm, Rg16Uint};
                let ([luma, chroma], ten_bits) = image.planes()?;
                let formats = if ten_bits { [R16Uint, Rg16Uint] } else { [R8Unorm, Rg8Unorm] };
                (import(device, luma, formats[0])?, import(device, chroma, formats[1])?, ten_bits)
            };
            let width = luma.width();
            if ten_bits {
                draw(device, &mut encoder, &self.luma_10, &luma, x, &[&y_target]);
                draw(device, &mut encoder, &self.split_10, &chroma, x / 2, &[&u_target, &v_target]);
            } else {
                encoder.copy_texture_to_texture(
                    luma.as_image_copy(),
                    wgpu::TexelCopyTextureInfo { origin: wgpu::Origin3d { x, y: 0, z: 0 }, ..y.as_image_copy() },
                    luma.size(),
                );
                draw(device, &mut encoder, &self.split, &chroma, x / 2, &[&u_target, &v_target]);
            }
            x += width;
        }
        queue.submit([encoder.finish()]);
        // the decoder must not write into its images again before the copy is over
        let picture = Arc::clone(picture);
        queue.on_submitted_work_done(move || {
            drop(picture);
            drop(copied);
        });
        Ok(())
    }
}

/// Draws `source` pixel by pixel into `targets`, from column `x`.
fn draw(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::RenderPipeline,
    source: &wgpu::Texture,
    x: u32,
    targets: &[&wgpu::TextureView],
) {
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("direct"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(&source.create_view(&Default::default())),
        }],
    });
    let attachments: Vec<_> = targets
        .iter()
        .map(|view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })
        })
        .collect();
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("direct"),
        color_attachments: &attachments,
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &bind_group, &[]);
    pass.set_viewport(x as f32, 0.0, source.width() as f32, source.height() as f32, 0.0, 1.0);
    pass.draw(0..3, 0..1);
}

/// The plane of a decoded image as a texture (the same memory, no copy).
fn import(device: &wgpu::Device, plane: CardPlane, format: wgpu::TextureFormat) -> Result<wgpu::Texture, String> {
    // with two graphics cards the decoder's one may not be the one that draws: each maker has
    // its own layouts, marked in the top byte of the modifier (0 = plain rows, for everybody)
    let maker = match device.adapter_info().vendor {
        0x8086 => 1,
        0x1002 => 2,
        0x10de => 3,
        _ => 0,
    };
    let layout_maker = plane.modifier >> 56;
    if layout_maker != 0 && layout_maker != maker {
        return Err("decoded by another graphics card".into());
    }
    let size = wgpu::Extent3d { width: plane.width, height: plane.height, depth_or_array_layers: 1 };
    // SAFETY: the descriptor and the layout are those exported by the decoder for this plane;
    // the image is already decoded, and `copy` keeps it alive until the GPU has read it.
    unsafe {
        let texture = {
            let hal = device.as_hal::<Vulkan>().ok_or("not drawing with Vulkan")?;
            hal.texture_from_dmabuf_fd(
                plane.fd,
                &wgpu::hal::TextureDescriptor {
                    label: Some("direct"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUses::RESOURCE | wgpu::TextureUses::COPY_SRC,
                    memory_flags: wgpu::hal::MemoryFlags::empty(),
                    view_formats: Vec::new(),
                },
                plane.modifier,
                plane.pitch,
                plane.offset,
            )
            .map_err(|e| format!("decoded image not usable by the GPU: {e}"))?
        };
        Ok(device.create_texture_from_hal::<Vulkan>(
            texture,
            &wgpu::TextureDescriptor {
                label: Some("direct"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            },
            wgpu::TextureUses::UNINITIALIZED,
        ))
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::media::video::{self, Hardware, Picture, VideoReader};

    /// The planes drawn from frames that stay on the card are the same as through memory.
    /// `GYREX_VIDEO=… cargo test --release same_planes -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn same_planes() {
        video::init().unwrap();
        let path = std::path::PathBuf::from(std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO"));
        let (device, queue) = &without_window();
        let direct = Direct::new(device);
        // one after the other: a card with 4 GB has no room for both with 8K
        let in_memory = VideoReader::open(&path, 1.0, || {}).unwrap();
        let expected: Vec<_> = (0..12).map(|_| in_memory.next_blocking().unwrap()).collect();
        drop(in_memory);
        let on_card = VideoReader::open_for_screen(&path, 1.0, Hardware::Direct, || {}).unwrap();
        assert!(on_card.direct);
        for (n, frame) in expected.iter().enumerate() {
            let Some(Picture::Card(card)) = on_card.next_blocking() else { panic!() };
            assert!((card.time - frame.time).abs() < 1e-6);
            let sizes = [(frame.width, frame.height), (frame.width / 2, frame.height / 2), (frame.width / 2, frame.height / 2)];
            let planes = sizes.map(|(w, h)| {
                device.create_texture(&wgpu::TextureDescriptor {
                    label: None,
                    size: wgpu::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::R8Unorm,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                })
            });
            direct.copy(device, queue, [&planes[0], &planes[1], &planes[2]], &card).unwrap();
            for (k, (plane, expected)) in planes.iter().zip([&frame.y, &frame.u, &frame.v]).enumerate() {
                let (w, h) = sizes[k];
                let row = w.next_multiple_of(256);
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: None,
                    size: (row * h) as u64,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                });
                let mut encoder = device.create_command_encoder(&Default::default());
                let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row as u32), rows_per_image: None };
                encoder.copy_texture_to_buffer(plane.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buffer, layout }, plane.size());
                queue.submit([encoder.finish()]);
                buffer.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
                device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                let data = buffer.slice(..).get_mapped_range().unwrap();
                let (mut different, mut most) = (0usize, 0u8);
                for y in 0..h {
                    for (a, b) in data[y * row..][..w].iter().zip(&expected[y * w..][..w]) {
                        different += usize::from(a != b);
                        most = most.max(a.abs_diff(*b));
                    }
                }
                println!("frame {n} plane {k}: {different} different of {}, at most by {most}", w * h);
                assert!(most <= 1);
            }
        }
    }
}
