//! Offscreen rendering for the export: the same shader as the player draws each frame
//! into an image of the output size (flat view or equirectangular 360), then a second
//! pass converts it to YUV 4:2:0 on the GPU, ready for the encoder.

use eframe::egui_wgpu::wgpu;

use super::intake::Input;
use super::mips::Mips;
use crate::insta360::lenses::Lenses;
use crate::insta360::seam::{SECTORS, Shift};
use crate::insta360::stabilization::Correction;
use crate::gpu::view360;
use crate::tr;

/// How the sphere is laid out in the output.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Projection {
    /// Whole sphere, 2:1 (360 video).
    Equirectangular,
    /// Perspective view with this tangent per pixel (flat video).
    Flat { tpp: f32, eye: f32 },
}

impl Projection {
    /// The flat view with zoom `fov` (degrees) in an image of `size` pixels.
    pub fn flat(fov: f32, size: [u32; 2]) -> Self {
        Self::Flat { tpp: crate::export::flat_tpp(fov, size), eye: super::projection::eye(fov) }
    }
}

/// What to draw for one frame.
pub struct Params {
    pub projection: Projection,
    /// View direction in degrees (flat only; 0 for the 360).
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    /// Stabilization rotation (column-major), identity when off.
    pub correction: Correction,
    /// Dynamic stitching (zero when off).
    pub seam_shifts: [Shift; SECTORS],
    /// Colour adjustments of the video.
    pub color: crate::color::ColorAdjust,
}

/// One output frame in YUV 4:2:0, BT.709, TV range, planes without padding.
pub struct YuvImage {
    pub width: u32,
    pub height: u32,
    pub y: Vec<u8>,
    pub u: Vec<u8>,
    pub v: Vec<u8>,
}

/// One YUV plane: target texture and the buffer it is read back through.
struct Plane {
    texture: wgpu::Texture,
    readback: wgpu::Buffer,
    width: u32,
    height: u32,
    /// Bytes per row in the readback buffer (aligned as wgpu requires).
    padded_row: u32,
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    lenses: Lenses,
    size: [u32; 2],
    view_layout: wgpu::BindGroupLayout,
    view_pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    mips: Mips,
    uniforms: wgpu::Buffer,
    /// For the frames that come from memory, and their size.
    from_memory: Option<([usize; 2], [wgpu::Texture; 3])>,
    /// The frame drawn in RGB (gamma encoded).
    image: wgpu::Texture,
    yuv_bind_group: wgpu::BindGroup,
    luma_pipeline: wgpu::RenderPipeline,
    chroma_pipeline: wgpu::RenderPipeline,
    planes: [Plane; 3],
}

const IMAGE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const PLANE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;

impl Renderer {
    /// Prepares the rendering of `size` (even width and height) output frames of a video
    /// with lens geometry `lenses`.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, size: [u32; 2], lenses: Lenses) -> Self {
        assert!(size[0].is_multiple_of(2) && size[1].is_multiple_of(2), "output size must be even");
        let view_layout = view360::create_layout(device);
        let view_pipeline = view360::create_pipeline(device, &view_layout, IMAGE_FORMAT);
        let sampler = view360::create_sampler(device);
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("export"),
            size: view360::UNIFORMS_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let image = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("export rgb"),
            size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: IMAGE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });

        // second pass: RGB → Y, U, V
        let yuv_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("export yuv"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    multisampled: false,
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                },
                count: None,
            }],
        });
        let yuv_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("export yuv"),
            layout: &yuv_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&image.create_view(&Default::default())),
            }],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("export yuv"),
            source: wgpu::ShaderSource::Wgsl(include_str!("yuv.wgsl").into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("export yuv"),
            bind_group_layouts: &[Some(&yuv_layout)],
            immediate_size: 0,
        });
        let target = Some(wgpu::ColorTargetState { format: PLANE_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL });
        let pipeline = |entry: &str, targets: &[Option<wgpu::ColorTargetState>]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("export yuv"),
                layout: Some(&layout),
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
                    entry_point: Some(entry),
                    targets,
                    compilation_options: Default::default(),
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let luma_pipeline = pipeline("fs_luma", std::slice::from_ref(&target));
        let chroma_pipeline = pipeline("fs_chroma", &[target.clone(), target]);

        let plane = |name, width: u32, height: u32| {
            let padded_row = width.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
            Plane {
                texture: device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(name),
                    size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: PLANE_FORMAT,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                }),
                readback: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(name),
                    size: (padded_row * height) as u64,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                }),
                width,
                height,
                padded_row,
            }
        };
        let (w, h) = (size[0], size[1]);
        let planes = [plane("export Y", w, h), plane("export U", w / 2, h / 2), plane("export V", w / 2, h / 2)];

        Self {
            device: device.clone(),
            queue: queue.clone(),
            lenses,
            size,
            view_layout,
            view_pipeline,
            sampler,
            mips: Mips::new(device),
            uniforms,
            from_memory: None,
            image,
            yuv_bind_group,
            luma_pipeline,
            chroma_pipeline,
            planes,
        }
    }

    /// Takes now the memory for frames of this size that come from memory.
    pub fn expect_frames(&mut self, size: [usize; 2]) {
        if self.from_memory.as_ref().is_none_or(|(s, _)| *s != size) {
            self.from_memory = Some((size, view360::create_plane_textures(&self.device, size)));
        }
    }

    /// Draws `input` as `params` says and returns it in YUV (waits for the GPU).
    pub fn render(&mut self, input: &Input, params: &Params) -> Result<YuvImage, String> {
        // input planes
        let planes = match input {
            Input::Card(frame) => frame.planes(),
            Input::Memory(frame) => {
                self.expect_frames(input.size());
                let planes = self.from_memory.as_ref().expect("just created").1.each_ref();
                view360::write_planes(&self.queue, planes, frame);
                planes
            }
        };
        let bind_group = view360::bind_planes(&self.device, &self.view_layout, &self.sampler, &self.uniforms, planes);
        let (full_range, bt709) = input.colors();

        // parameters
        let (w, h) = (self.size[0] as f32, self.size[1] as f32);
        let (projection, tpp) = match params.projection {
            Projection::Equirectangular => (view360::EQUIRECTANGULAR, std::f32::consts::TAU / w),
            Projection::Flat { tpp, eye } => (eye, tpp),
        };
        let bytes = view360::pack_uniforms(&view360::Uniforms {
            head: [
                w / 2.0,
                h / 2.0,
                tpp,
                projection,
                params.yaw.to_radians(),
                params.pitch.to_radians(),
                params.roll.to_radians(),
                view360::blend(),
            ],
            full_range,
            bt709,
            srgb: false,
            tint_seam: false,
            correction: params.correction,
            lenses: self.lenses,
            seam_shifts: params.seam_shifts,
            color: params.color,
        });
        self.queue.write_buffer(&self.uniforms, 0, &bytes);

        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("export") });
        if projection > 0.0 {
            self.mips.fill(&self.device, &mut encoder, planes);
        }
        let attachment = |view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })
        };
        let pass = |encoder: &mut wgpu::CommandEncoder,
                    targets: &[Option<wgpu::RenderPassColorAttachment>],
                    pipeline: &wgpu::RenderPipeline,
                    bind_group: &wgpu::BindGroup| {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("export"),
                color_attachments: targets,
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bind_group, &[]);
            pass.draw(0..3, 0..1);
        };
        let image_view = self.image.create_view(&Default::default());
        pass(&mut encoder, &[attachment(&image_view)], &self.view_pipeline, &bind_group);
        let plane_views = self.planes.each_ref().map(|p| p.texture.create_view(&Default::default()));
        pass(&mut encoder, &[attachment(&plane_views[0])], &self.luma_pipeline, &self.yuv_bind_group);
        pass(
            &mut encoder,
            &[attachment(&plane_views[1]), attachment(&plane_views[2])],
            &self.chroma_pipeline,
            &self.yuv_bind_group,
        );
        for p in &self.planes {
            encoder.copy_texture_to_buffer(
                p.texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &p.readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(p.padded_row),
                        rows_per_image: Some(p.height),
                    },
                },
                wgpu::Extent3d { width: p.width, height: p.height, depth_or_array_layers: 1 },
            );
        }
        self.queue.submit([encoder.finish()]);

        // read back
        let (sender, receiver) = std::sync::mpsc::channel();
        for (i, p) in self.planes.iter().enumerate() {
            let sender = sender.clone();
            p.readback.map_async(wgpu::MapMode::Read, .., move |r| {
                let _ = sender.send((i, r));
            });
        }
        drop(sender);
        self.device
            .poll(wgpu::PollType::Wait { submission_index: None, timeout: None })
            .map_err(|e| format!("GPU: {e}"))?;
        for (_, r) in receiver.iter() {
            r.map_err(|e| tr!("error-gpu-read", error = e.to_string()))?;
        }
        let mut out = [Vec::new(), Vec::new(), Vec::new()];
        for (p, data) in self.planes.iter().zip(out.iter_mut()) {
            {
                let view = p.readback.get_mapped_range(..).map_err(|e| tr!("error-gpu-read", error = e.to_string()))?;
                data.reserve((p.width * p.height) as usize);
                for row in view.chunks(p.padded_row as usize) {
                    data.extend_from_slice(&row[..p.width as usize]);
                }
            }
            p.readback.unmap();
        }
        let [y, u, v] = out;
        Ok(YuvImage { width: self.size[0], height: self.size[1], y, u, v })
    }
}

#[cfg(test)]
mod test {
    use super::wgpu::naga;

    #[test]
    fn yuv_shader_is_valid() {
        let source = include_str!("yuv.wgsl");
        let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
            .validate(&module)
            .expect("invalid shader");
    }
}
