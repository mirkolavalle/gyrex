//! Smaller copies (mipmaps) of the frame planes, for the wide views that shrink the picture a
//! lot (`sample_lens` in view360.wgsl): reading them is much faster than averaging the full
//! size pixels, and does not flicker. Made only for the frames drawn that way.

use eframe::egui_wgpu::wgpu;

/// Full size, 1/2, 1/4, 1/8.
pub const LEVELS: u32 = 4;

/// Draws the smaller copies.
pub struct Mips {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

impl Mips {
    pub fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mips"),
            source: wgpu::ShaderSource::Wgsl(include_str!("mips.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mips"),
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
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::TextureFormat::R8Unorm.into())],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let layout = pipeline.get_bind_group_layout(0);
        Self { pipeline, layout, sampler: super::view360::create_sampler(device) }
    }

    /// Fills the smaller levels of `planes` from their full size one.
    pub fn fill(&self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, planes: [&wgpu::Texture; 3]) {
        for plane in planes {
            let level = |i| {
                plane.create_view(&wgpu::TextureViewDescriptor {
                    base_mip_level: i,
                    mip_level_count: Some(1),
                    ..Default::default()
                })
            };
            for i in 1..plane.mip_level_count() {
                let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("mips"),
                    layout: &self.layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&level(i - 1)) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    ],
                });
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("mips"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &level(i),
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.draw(0..3, 0..1);
            }
        }
    }
}
