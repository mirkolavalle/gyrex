//! Reads on the graphics card the two strips of the frame that the dynamic stitching compares, so
//! that only they (2.4 MB), and not the whole frame, come to the computer's memory.

use eframe::egui_wgpu::wgpu;

use crate::insta360::seam::{POINTS_PER_SECTOR, SECTORS, SeamProbe};
use crate::media::stuck;
use crate::tr;

/// One row for each sector of each lens.
const SIZE: wgpu::Extent3d =
    wgpu::Extent3d { width: POINTS_PER_SECTOR as u32, height: 2 * SECTORS as u32, depth_or_array_layers: 1 };
/// Bytes per row in the buffer (aligned as wgpu requires).
const PADDED_ROW: u32 = (SIZE.width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);

pub struct SeamStrips {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    places: wgpu::TextureView,
    values: wgpu::Texture,
    readback: wgpu::Buffer,
}

impl SeamStrips {
    /// For the frames that `probe` measures.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, probe: &SeamProbe) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("seam strips"),
            source: wgpu::ShaderSource::Wgsl(include_str!("seam_strips.wgsl").into()),
        });
        let entry = |binding, sample_type| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                multisampled: false,
                sample_type,
                view_dimension: wgpu::TextureViewDimension::D2,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("seam strips"),
            entries: &[
                entry(0, wgpu::TextureSampleType::Float { filterable: false }),
                entry(1, wgpu::TextureSampleType::Sint),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("seam strips"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("seam strips"),
            layout: Some(&pipeline_layout),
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
                targets: &[Some(wgpu::TextureFormat::Rgba8Unorm.into())],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let texture = |format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("seam strips"),
                size: SIZE,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let places =
            texture(wgpu::TextureFormat::Rg16Sint, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST);
        let first_pixels = probe.places().iter().flat_map(|p| [p.x.floor() as i16, p.y.floor() as i16]);
        let bytes: Vec<u8> = first_pixels.flat_map(i16::to_ne_bytes).collect();
        queue.write_texture(
            places.as_image_copy(),
            &bytes,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(SIZE.width * 4), rows_per_image: None },
            SIZE,
        );
        let values =
            texture(wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("seam strips"),
            size: u64::from(PADDED_ROW * SIZE.height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Self {
            device: device.clone(),
            queue: queue.clone(),
            pipeline,
            layout,
            places: places.create_view(&Default::default()),
            values,
            readback,
        }
    }

    /// The pixels that `SeamProbe::measure_strips` wants, from the luma plane of a frame (waits
    /// for the card).
    pub fn read(&self, luma: &wgpu::Texture) -> Result<Vec<[u8; 4]>, String> {
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("seam strips"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&luma.create_view(&Default::default())),
                },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&self.places) },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("seam strips") });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("seam strips"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.values.create_view(&Default::default()),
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
        encoder.copy_texture_to_buffer(
            self.values.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(PADDED_ROW), rows_per_image: None },
            },
            SIZE,
        );
        let submitted = self.queue.submit([encoder.finish()]);

        let (sender, receiver) = std::sync::mpsc::channel();
        self.readback.map_async(wgpu::MapMode::Read, .., move |r| {
            let _ = sender.send(r);
        });
        self.device
            .poll(wgpu::PollType::Wait { submission_index: Some(submitted), timeout: Some(stuck::LIMIT) })
            .map_err(|e| format!("GPU: {e}"))?;
        let failed = |e: String| tr!("error-gpu-read", error = e);
        receiver.recv().map_err(|e| failed(e.to_string()))?.map_err(|e| failed(e.to_string()))?;
        let mut out = Vec::with_capacity((SIZE.width * SIZE.height) as usize);
        {
            let view = self.readback.get_mapped_range(..).map_err(|e| failed(e.to_string()))?;
            for row in view.chunks(PADDED_ROW as usize) {
                let points = row[..SIZE.width as usize * 4].chunks_exact(4);
                out.extend(points.map(|p| [p[0], p[1], p[2], p[3]]));
            }
        }
        self.readback.unmap();
        Ok(out)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::gpu::direct::{self, Direct};
    use crate::gpu::view360;
    use crate::insta360::lenses::Lenses;
    use crate::insta360::seam::Shift;
    use crate::insta360::trailer::Trailer;
    use crate::media::video::{self, Hardware, Picture, VideoReader};
    use std::time::Instant;
    use wgpu::naga;

    #[test]
    fn shader_is_valid() {
        let source = include_str!("seam_strips.wgsl");
        let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
            .validate(&module)
            .expect("invalid shader");
    }

    /// The shifts measured on the strips read by the card are those measured on the whole frame in
    /// memory; then the same with the frames that never leave the card.
    /// `GYREX_VIDEO=… GYREX_CARD=… cargo test --release same_shifts -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn same_shifts() {
        const FRAMES: usize = 12;
        video::init().unwrap();
        let path = std::path::PathBuf::from(std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO"));
        let from: f64 = std::env::var("GYREX_FROM").map_or(1.0, |s| s.parse().unwrap());
        let (device, queue) = &direct::without_window();

        let reader = VideoReader::open(&path, from, || {}).unwrap();
        let trailer = Trailer::read(&path).unwrap();
        let mut tools = None;
        let mut expected = Vec::new();
        for _ in 0..FRAMES {
            let f = reader.next_blocking().unwrap();
            let (probe, strips, planes) = tools.get_or_insert_with(|| {
                let probe = SeamProbe::new(Lenses::from_trailer(trailer.as_ref(), f.width as f32, f.height as f32), f.width, f.height);
                let strips = SeamStrips::new(device, queue, &probe);
                (probe, strips, view360::create_plane_textures(device, [f.width, f.height]))
            });
            let [y, u, v] = &*planes;
            view360::write_planes(queue, [y, u, v], &f);
            let start = Instant::now();
            let whole = probe.measure(&f.y, 1).into_sectors().unwrap();
            let on_cpu = start.elapsed();
            let start = Instant::now();
            let values = strips.read(y).unwrap();
            let reading = start.elapsed();
            let start = Instant::now();
            let on_strips = probe.measure_strips(&values, 1).into_sectors().unwrap();
            let [a, b, c] = [on_cpu, reading, start.elapsed()].map(|t| t.as_secs_f64() * 1000.0);
            print!("{:.2} s: whole frame {a:.1} ms, strips {b:.1} + {c:.1} ms; ", f.time);
            compare(&whole, &on_strips);
            assert!(whole == on_strips, "the strips are not those of the frame");
            expected.push((f.time, whole));
        }
        drop(reader);

        let reader = VideoReader::open_for_screen(&path, from, Hardware::Direct, || {}).unwrap();
        if !reader.direct {
            return println!("this card does not decode the video: the frames pass through memory");
        }
        let (probe, strips, [y, u, v]) = tools.as_ref().unwrap();
        let direct = Direct::new(device);
        for (time, whole) in &expected {
            let Some(Picture::Card(card)) = reader.next_blocking() else { panic!() };
            assert!((card.time - time).abs() < 1e-6);
            let start = Instant::now();
            direct.copy(device, queue, [y, u, v], &card).unwrap();
            let values = strips.read(y).unwrap();
            print!("{time:.2} s, left on the card: {:.1} ms; ", start.elapsed().as_secs_f64() * 1000.0);
            compare(whole, &probe.measure_strips(&values, 1).into_sectors().unwrap());
        }
    }

    /// Prints how much the shifts differ.
    fn compare(a: &[Option<Shift>; SECTORS], b: &[Option<Shift>; SECTORS]) {
        let both = || a.iter().zip(b).filter_map(|(a, b)| Some(((*a)?, (*b)?)));
        let only_one = a.iter().zip(b).filter(|(a, b)| a.is_some() != b.is_some()).count();
        let mut d: Vec<f32> =
            both().map(|(a, b)| (a.across - b.across).abs().max((a.along - b.along).abs()).to_degrees()).collect();
        d.sort_by(f32::total_cmp);
        let most = d.last().copied().unwrap_or(0.0);
        let median = d.get(d.len() / 2).copied().unwrap_or(0.0);
        println!("{} sectors, difference: median {median:.5}°, at most {most:.5}°; in only one: {only_one}", d.len());
    }
}
