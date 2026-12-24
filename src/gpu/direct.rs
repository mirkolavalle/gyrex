//! Takes the frames decoded by the GPU without passing through the computer's memory: the
//! decoder's images are shared as DMA-BUFs, seen as textures, and copied on the GPU into the
//! planes that the shader draws. With the X5 (44 MB per frame) the way through memory could
//! not keep up.

use std::sync::Arc;

use eframe::egui_wgpu::{WgpuSetupCreateNew, wgpu};
use wgpu::hal::api::Vulkan;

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

/// What to ask of the GPU without a window.
#[cfg(test)]
pub fn without_window(adapter: &wgpu::Adapter) -> wgpu::DeviceDescriptor<'static> {
    let mut device = wgpu::DeviceDescriptor::default();
    allow_big_frames(&mut device, adapter);
    device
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
        Self { split: pipeline("fs_main", 2), luma_10: pipeline("fs_luma_10", 1), split_10: pipeline("fs_main_10", 2) }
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
        for image in &picture.images {
            let ([luma, chroma], ten_bits) = image.planes()?;
            let width = luma.width;
            if ten_bits {
                let luma = import(device, luma, wgpu::TextureFormat::R16Uint)?;
                draw(device, &mut encoder, &self.luma_10, &luma, x, &[&y_target]);
                let chroma = import(device, chroma, wgpu::TextureFormat::Rg16Uint)?;
                draw(device, &mut encoder, &self.split_10, &chroma, x / 2, &[&u_target, &v_target]);
            } else {
                let luma = import(device, luma, wgpu::TextureFormat::R8Unorm)?;
                encoder.copy_texture_to_texture(
                    luma.as_image_copy(),
                    wgpu::TexelCopyTextureInfo { origin: wgpu::Origin3d { x, y: 0, z: 0 }, ..y.as_image_copy() },
                    luma.size(),
                );
                let chroma = import(device, chroma, wgpu::TextureFormat::Rg8Unorm)?;
                draw(device, &mut encoder, &self.split, &chroma, x / 2, &[&u_target, &v_target]);
            }
            x += width;
        }
        queue.submit([encoder.finish()]);
        // the decoder must not write into its images again before the copy is over
        let picture = Arc::clone(picture);
        queue.on_submitted_work_done(move || drop(picture));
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
