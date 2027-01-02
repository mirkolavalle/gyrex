//! 360 view: draws the dual fisheye frame reprojected with the WGSL shader,
//! inside an egui rectangle (eframe wgpu callback).

use std::collections::HashMap;

use eframe::egui;
use eframe::egui_wgpu::{self, wgpu};

use crate::color::ColorAdjust;
use crate::export::{Aspect, flat_tpp_f};
use crate::insta360::lenses::Lenses;
use crate::insta360::seam::{SECTORS, Shift};
use crate::insta360::stabilization::{Correction, READOUT_STEPS};
use crate::media::video::{Frame, Picture};
use crate::tr;

use super::direct::{self, Direct};
use super::intake::within_memory;
use super::mips::Mips;
use super::zoom::{ZoomSlider, wheel_zoom};

/// How long the on/off notice of the stitching stays on the view.
const NOTICE_SECONDS: f32 = 2.5;

/// Half-width of the blend on the seam.
const BLEND_DEG: f32 = 4.0;

/// Which 360 view: each one has its own frame textures, parameters and lens geometry
/// on the GPU, so the player and the preview of the import can be on screen together.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    /// The main player.
    Main,
    /// The small preview in the Import window.
    Preview,
    /// The framing preview in the Export window: draws the frame of `Main` (no textures
    /// of its own) with the export's framing.
    Export,
}

/// Limits of the zoom (`View::fov`), degrees.
pub const FOV_MIN: f32 = 20.0;
pub const FOV_MAX: f32 = super::projection::ZOOM_MAX;

/// Value of the shader's `projection` for the equirectangular one (0 or more = flat view).
pub(crate) const EQUIRECTANGULAR: f32 = -1.0;

/// View direction and zoom, in degrees.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    /// Horizontal field of view of the 16:9 rectangle inscribed in the view; beyond
    /// 250 only the position of the zoom (little planet: src/gpu/projection.rs).
    pub fov: f32,
    /// Tints the seam area between the two lenses (J key), for checking.
    pub show_seam: bool,
    /// Dynamic stitching of the seam (K key); off = fixed geometry only.
    pub dynamic_seam: bool,
    /// When the stitching was last switched on or off (to show a notice on the view).
    pub seam_toggled: Option<std::time::Instant>,
}

impl Default for View {
    fn default() -> Self {
        Self { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: 100.0, show_seam: false, dynamic_seam: true, seam_toggled: None }
    }
}

impl View {
    pub fn set(&mut self, yaw: f32, pitch: f32, fov: f32) {
        // yaw in (-180, 180]; one already there stays exactly as it is: the rounding would look
        // like a change made by hand, and free the view from the keyframes
        self.yaw = if yaw > -180.0 && yaw <= 180.0 {
            yaw
        } else {
            let y = (yaw + 180.0).rem_euclid(360.0) - 180.0;
            if y == -180.0 { 180.0 } else { y }
        };
        self.pitch = pitch.clamp(-90.0, 90.0);
        self.fov = fov.clamp(FOV_MIN, FOV_MAX);
    }

    pub fn set_roll(&mut self, roll: f32) {
        self.roll = ((roll * 2.0).round() / 2.0).clamp(-45.0, 45.0);
    }

    /// Width in pixels of the largest 16:9 rectangle that fits in the view.
    fn frame_width(w: f32, h: f32) -> f32 {
        w.min(h * 16.0 / 9.0)
    }

    /// Tangent per pixel, for a view `w` pixels wide and `h` pixels high.
    pub(crate) fn tpp(&self, w: f32, h: f32) -> f32 {
        super::projection::half_width(self.fov) / (Self::frame_width(w, h) / 2.0)
    }

}

/// Tangent per physical pixel of a view in the area `rect`, with or without a shape.
pub(crate) fn tangent_per_pixel(view: &View, rect: egui::Rect, aspect: Option<Aspect>, ppp: f32) -> f32 {
    let shape = shape_rect(rect, aspect);
    match aspect {
        Some(_) => flat_tpp_f(view.fov, shape.width() * ppp, shape.height() * ppp),
        None => view.tpp(rect.width() * ppp, rect.height() * ppp),
    }
}

/// Rectangle of the largest `aspect` shape that fits in `rect`, centred (`rect` itself if free).
pub(crate) fn shape_rect(rect: egui::Rect, aspect: Option<Aspect>) -> egui::Rect {
    let Some(a) = aspect else { return rect };
    let ratio = a.ratio();
    let size = if rect.width() / rect.height() > ratio {
        egui::vec2(rect.height() * ratio, rect.height())
    } else {
        egui::vec2(rect.width(), rect.width() / ratio)
    };
    egui::Rect::from_center_size(rect.center(), size)
}

/// GPU resources, kept in the egui renderer's `callback_resources`.
struct Resources {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    mips: Mips,
    /// `None` if the decoded frames cannot be taken directly.
    direct: Option<Direct>,
    /// The framebuffer is sRGB: the shader must write linear colors.
    srgb: bool,
    /// What belongs to each view (created the first time it is used).
    slots: HashMap<Slot, SlotResources>,
}

/// Resources of one view.
struct SlotResources {
    /// Parameters of the draw (each view has its own: both are drawn in the same frame).
    uniforms: wgpu::Buffer,
    /// Geometry of the two lenses of the open video.
    lenses: Lenses,
    /// Colour adjustments of the open video.
    color: ColorAdjust,
    /// Present once a frame has been uploaded.
    planes: Option<Planes>,
    /// For a view drawing another one's frame: that frame's `generation` and the bind group
    /// pairing its textures with this view's parameters.
    mirror: Option<(u64, wgpu::BindGroup)>,
}

impl Resources {
    /// The resources of a view, created if missing.
    fn slot(&mut self, device: &wgpu::Device, slot: Slot) -> &mut SlotResources {
        self.slots.entry(slot).or_insert_with(|| SlotResources {
            uniforms: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("view360"),
                size: UNIFORMS_SIZE,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            lenses: Lenses::nominal(3840.0, 1920.0),
            color: ColorAdjust::default(),
            planes: None,
            mirror: None,
        })
    }
}

/// Textures of the three Y, U, V planes of the current frame.
struct Planes {
    size: [usize; 2],
    /// Different for every set of textures (to know when a mirror must be rebuilt).
    generation: u64,
    y: wgpu::Texture,
    u: wgpu::Texture,
    v: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    /// The smaller copies are those of the current frame.
    mips_ready: bool,
    full_range: bool,
    bt709: bool,
}

/// 12 plain values + 3×3 matrix (3 columns of 4, for WGSL alignment)
/// + 20 values per lens (5 vec4) + another 3×3 matrix + the seam shifts + the colour adjustments
/// + the rolling shutter.
const N_UNIFORMS: usize = 76 + 2 * SECTORS + 4 + 4 * READOUT_STEPS;
const UNIFORMS_SIZE: u64 = (N_UNIFORMS * 4) as u64;

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            multisampled: false,
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
        },
        count: None,
    }
}

/// Prepares pipeline and buffers; must be called once at startup.
pub fn init(rs: &egui_wgpu::RenderState) {
    let layout = create_layout(&rs.device);
    let pipeline = create_pipeline(&rs.device, &layout, rs.target_format);
    let sampler = create_sampler(&rs.device);
    rs.renderer.write().callback_resources.insert(Resources {
        pipeline,
        layout,
        sampler,
        mips: Mips::new(&rs.device),
        direct: direct::supported(&rs.device).then(|| Direct::new(&rs.device)),
        srgb: rs.target_format.is_srgb(),
        slots: HashMap::new(),
    });
}

/// Layout of the shader's inputs: parameters, Y, U, V planes, sampler.
pub(crate) fn create_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("view360"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(UNIFORMS_SIZE),
                },
                count: None,
            },
            texture_entry(1),
            texture_entry(2),
            texture_entry(3),
            wgpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

/// The 360 pipeline drawing into targets of `format` (the window, or an offscreen image).
pub(crate) fn create_pipeline(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("view360"),
        source: wgpu::ShaderSource::Wgsl(include_str!("view360.wgsl").into()),
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("view360"),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("view360"),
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
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        multiview_mask: None,
        cache: None,
    })
}

pub(crate) fn create_sampler(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("view360"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        ..Default::default()
    })
}

/// Sets the lens geometry of the file being played in a view (from its trailer).
pub fn set_lenses(rs: &egui_wgpu::RenderState, slot: Slot, lenses: Lenses) {
    if let Some(r) = rs.renderer.write().callback_resources.get_mut::<Resources>() {
        r.slot(&rs.device, slot).lenses = lenses;
    }
}

/// Sets the colour adjustments of a view (and of the views drawing its frame).
pub fn set_color(rs: &egui_wgpu::RenderState, slot: Slot, color: ColorAdjust) {
    if let Some(r) = rs.renderer.write().callback_resources.get_mut::<Resources>() {
        r.slot(&rs.device, slot).color = color;
    }
}

/// Frees the GPU memory of a view (e.g. when the preview is closed).
pub fn release(rs: &egui_wgpu::RenderState, slot: Slot) {
    if let Some(r) = rs.renderer.write().callback_resources.get_mut::<Resources>() {
        r.slots.remove(&slot);
    }
}

/// Puts a frame into the textures of a view (recreated only if the resolution changes).
pub fn show_picture(rs: &egui_wgpu::RenderState, slot: Slot, picture: &Picture) -> Result<(), String> {
    let mut renderer = rs.renderer.write();
    let Some(r) = renderer.callback_resources.get_mut::<Resources>() else {
        return Ok(());
    };

    let size = picture.size();
    let needs_planes = r.slot(&rs.device, slot).planes.as_ref().is_none_or(|p| p.size != size);
    if needs_planes {
        let planes = within_memory(&rs.device, || create_planes(rs, r, slot, size)).ok_or_else(|| tr!("error-gpu-memory"))?;
        r.slot(&rs.device, slot).planes = Some(planes);
    }
    let direct = &r.direct;
    let p = r.slots.get_mut(&slot).and_then(|s| s.planes.as_mut()).expect("just created");
    (p.full_range, p.bt709) = match picture {
        Picture::Card(c) => (c.full_range, c.bt709),
        Picture::Memory(f) => (f.full_range, f.bt709),
    };
    p.mips_ready = false;

    let textures = [&p.y, &p.u, &p.v];
    match picture {
        Picture::Card(c) => {
            let direct = direct.as_ref().ok_or("decoded frames cannot be taken directly")?;
            direct.copy(&rs.device, &rs.queue, textures, c)
        }
        Picture::Memory(f) => {
            write_planes(&rs.queue, textures, f);
            Ok(())
        }
    }
}

fn create_planes(rs: &egui_wgpu::RenderState, r: &mut Resources, slot: Slot, size: [usize; 2]) -> Planes {
    let uniforms = r.slot(&rs.device, slot).uniforms.clone();
    let [y, u, v] = create_plane_textures(&rs.device, size);
    let bind_group = bind_planes(&rs.device, &r.layout, &r.sampler, &uniforms, [&y, &u, &v]);
    static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    Planes {
        size,
        generation: GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        y,
        u,
        v,
        bind_group,
        mips_ready: false,
        full_range: true,
        bt709: false,
    }
}

/// Textures for the Y, U, V planes of frames of this size.
pub(crate) fn create_plane_textures(device: &wgpu::Device, [width, height]: [usize; 2]) -> [wgpu::Texture; 3] {
    let create = |name, w: usize, h: usize| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some(name),
            size: wgpu::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
            mip_level_count: super::mips::LEVELS,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
    };
    let (half_width, half_height) = (width.div_ceil(2), height.div_ceil(2));
    [create("Y plane", width, height), create("U plane", half_width, half_height), create("V plane", half_width, half_height)]
}

/// What draws `planes` with `uniforms`.
pub(crate) fn bind_planes(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    uniforms: &wgpu::Buffer,
    planes: [&wgpu::Texture; 3],
) -> wgpu::BindGroup {
    let views = planes.map(|t| t.create_view(&wgpu::TextureViewDescriptor::default()));
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("view360"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: uniforms.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&views[0]) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&views[1]) },
            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&views[2]) },
            wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(sampler) },
        ],
    })
}

/// Uploads the three planes of `f` into textures made by `create_plane_textures`.
pub(crate) fn write_planes(queue: &wgpu::Queue, textures: [&wgpu::Texture; 3], f: &Frame) {
    write_plane(queue, textures[0], &f.y, f.width, f.height);
    write_plane(queue, textures[1], &f.u, f.chroma_width(), f.chroma_height());
    write_plane(queue, textures[2], &f.v, f.chroma_width(), f.chroma_height());
}

fn write_plane(queue: &wgpu::Queue, t: &wgpu::Texture, data: &[u8], w: usize, h: usize) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: t,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(w as u32),
            rows_per_image: Some(h as u32),
        },
        wgpu::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
    );
}

/// Shows the 360 view in all the available space and handles mouse and keyboard.
/// `correction` is the stabilization of the frame, `seam` the shifts of the
/// dynamic stitching (radians, see src/insta360/seam.rs).
/// With an `aspect` the view is drawn only in the largest rectangle of that shape (dark bands
/// around it) and zoomed as the export of that shape (`flat_tpp`); `None` = all the space.
/// `drawing`: the left button is busy drawing on the video, and the view turns with the right one.
/// Returns the response of the whole area (for clicks and drawing); its rect is the whole area.
pub fn show(
    ui: &mut egui::Ui,
    slot: Slot,
    view: &mut View,
    aspect: Option<Aspect>,
    correction: Correction,
    seam_shifts: [Shift; SECTORS],
    drawing: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
    let ppp = ui.ctx().pixels_per_point();
    let shape = shape_rect(rect, aspect);
    // tangent per physical pixel in the drawn rectangle (follows the zoom)
    let tpp_of = |v: &View| tangent_per_pixel(v, rect, aspect, ppp);
    let tpp = tpp_of(view);

    // dragging: look around; with Shift adjusts the roll
    if response.dragged() && !(drawing && response.dragged_by(egui::PointerButton::Primary)) {
        let delta = response.drag_delta() * ppp;
        if ui.input(|i| i.modifiers.shift) {
            view.set_roll(view.roll + delta.x / ppp * 0.2);
        } else {
            let dpp = 2.0 * tpp.atan().to_degrees();
            view.set(view.yaw - delta.x * dpp, view.pitch + delta.y * dpp, view.fov);
        }
    }

    // zoom slider on the right edge: only the main player (drawn at the end, over the video)
    let zoom_slider = (slot == Slot::Main).then(|| ZoomSlider::interact(ui, rect, view)).flatten();

    // mouse wheel: zoom (also over the slider)
    if response.hovered() || zoom_slider.as_ref().is_some_and(|s| s.hovered()) {
        // (with Ctrl egui makes a zoom of the wheel)
        view.set(view.yaw, view.pitch, view.fov * wheel_zoom(ui) / ui.input(|i| i.zoom_delta()));
    }

    // keyboard (as in the web player): only the main player
    ui.input(|i| {
        if slot != Slot::Main {
            return;
        }
        let step = if i.modifiers.shift { 15.0 } else { 5.0 };
        let roll_step = if i.modifiers.shift { 5.0 } else { 1.0 };
        let v = *view;
        use egui::Key;
        if i.key_pressed(Key::A) { view.set(v.yaw - step, v.pitch, v.fov); }
        if i.key_pressed(Key::D) { view.set(v.yaw + step, v.pitch, v.fov); }
        if i.key_pressed(Key::W) { view.set(v.yaw, v.pitch + step, v.fov); }
        if i.key_pressed(Key::S) { view.set(v.yaw, v.pitch - step, v.fov); }
        if i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals) { view.set(v.yaw, v.pitch, v.fov / 1.1); }
        if i.key_pressed(Key::Minus) { view.set(v.yaw, v.pitch, v.fov * 1.1); }
        if i.key_pressed(Key::Q) { view.set_roll(v.roll - roll_step); }
        if i.key_pressed(Key::E) { view.set_roll(v.roll + roll_step); }
        if i.key_pressed(Key::Num0) { *view = View { show_seam: v.show_seam, dynamic_seam: v.dynamic_seam, seam_toggled: v.seam_toggled, ..View::default() }; }
        if i.key_pressed(Key::J) { view.show_seam = !v.show_seam; }
        if i.key_pressed(Key::K) {
            view.dynamic_seam = !v.dynamic_seam;
            view.seam_toggled = Some(std::time::Instant::now());
        }
    });

    let tpp = tpp_of(view);
    let center = shape.center() * ppp;
    let uniforms: [f32; 8] = [
        center.x,
        center.y,
        tpp,
        super::projection::eye(view.fov),
        view.yaw.to_radians(),
        view.pitch.to_radians(),
        view.roll.to_radians(),
        BLEND_DEG.to_radians(),
    ];
    let seam = view.show_seam;
    let seam_shifts = if view.dynamic_seam { seam_shifts } else { [Shift::default(); SECTORS] };
    let draw = Draw { slot, source: slot, uniforms, correction, seam, seam_shifts };
    if aspect.is_some() {
        ui.painter().rect_filled(rect, 0.0, crate::theme::colors().behind_video(8));
    }
    ui.painter().add(egui_wgpu::Callback::new_paint_callback(shape, draw));
    if let Some(s) = &zoom_slider {
        s.paint(ui, view.fov);
    }

    // notice on the view for a few seconds after switching the stitching on or off
    if let Some(t) = view.seam_toggled {
        let elapsed = t.elapsed().as_secs_f32();
        if elapsed < NOTICE_SECONDS {
            let (text, color) = if view.dynamic_seam {
                (tr!("player-seam-on"), egui::Color32::from_rgb(120, 230, 120))
            } else {
                (tr!("player-seam-off"), egui::Color32::from_rgb(255, 170, 90))
            };
            let alpha = (NOTICE_SECONDS - elapsed).min(1.0);
            let font = egui::FontId::proportional(26.0);
            let galley = ui.painter().layout_no_wrap(text, font, color.gamma_multiply(alpha));
            let pos = rect.center_top() + egui::vec2(-galley.size().x / 2.0, 20.0);
            let background = egui::Rect::from_min_size(pos, galley.size()).expand(10.0);
            ui.painter().rect_filled(background, 8.0, egui::Color32::from_black_alpha((170.0 * alpha) as u8));
            ui.painter().galley(pos, galley, color);
            ui.ctx().request_repaint();
        } else {
            view.seam_toggled = None;
        }
    }
    response
}

/// Values of the shader's parameters (`Uniforms` in view360.wgsl).
pub(crate) struct Uniforms {
    /// center x, center y, tangent per pixel, projection (eye distance, or `EQUIRECTANGULAR`), yaw, pitch, roll (radians), blend.
    pub head: [f32; 8],
    pub full_range: bool,
    pub bt709: bool,
    pub srgb: bool,
    pub tint_seam: bool,
    pub correction: Correction,
    pub lenses: Lenses,
    pub seam_shifts: [Shift; SECTORS],
    pub color: ColorAdjust,
}

/// Half-width of the blend on the seam (radians).
pub(crate) fn blend() -> f32 {
    BLEND_DEG.to_radians()
}

/// Size in bytes of the parameters buffer.
pub(crate) const UNIFORMS_BYTES: u64 = UNIFORMS_SIZE;

/// The parameters laid out as the shader expects them.
pub(crate) fn pack_uniforms(u: &Uniforms) -> Vec<u8> {
    let flag = |b: bool| if b { 1.0 } else { 0.0 };
    let mut values = [0.0f32; N_UNIFORMS];
    values[..8].copy_from_slice(&u.head);
    values[8] = flag(u.full_range);
    values[9] = flag(u.bt709);
    values[10] = flag(u.srgb);
    values[11] = flag(u.tint_seam);
    for (c, column) in u.correction.rotation.iter().enumerate() {
        values[12 + c * 4..15 + c * 4].copy_from_slice(column);
    }
    for (i, l) in [&u.lenses.front, &u.lenses.back].into_iter().enumerate() {
        let at = 24 + i * 20;
        values[at..at + 4].copy_from_slice(&[l.center[0], l.center[1], l.focal[0], l.focal[1]]);
        values[at + 4..at + 8].copy_from_slice(&l.distortion.radial);
        values[at + 8..at + 12].copy_from_slice(&l.distortion.tangential);
        values[at + 12..at + 16].copy_from_slice(&l.distortion.prism);
        values[at + 16] = l.xi;
    }
    for (c, column) in u.lenses.back_rotation.to_cols_array_2d().iter().enumerate() {
        values[64 + c * 4..67 + c * 4].copy_from_slice(column);
    }
    for (k, s) in u.seam_shifts.iter().enumerate() {
        values[76 + k] = s.across;
        values[76 + SECTORS + k] = s.along;
    }
    let at = 76 + 2 * SECTORS;
    values[at..at + 4].copy_from_slice(&u.color.uniforms());
    for (k, turned) in u.correction.readout.iter().flatten().enumerate() {
        values[at + 4 + k * 4..at + 7 + k * 4].copy_from_slice(turned);
        values[at + 7 + k * 4] = 1.0;
    }
    values.iter().flat_map(|x| x.to_ne_bytes()).collect()
}

/// Draws the current frame of view `source` into `rect` with the parameters `head` (as in
/// `Uniforms`; center in physical pixels), using the parameters buffer of view `slot`.
/// No mouse or keyboard handling: that is up to the caller.
pub fn show_frame_of(
    ui: &egui::Ui,
    rect: egui::Rect,
    slot: Slot,
    source: Slot,
    head: [f32; 8],
    correction: Correction,
    seam_shifts: [Shift; SECTORS],
) {
    let draw = Draw { slot, source, uniforms: head, correction, seam: false, seam_shifts };
    ui.painter().add(egui_wgpu::Callback::new_paint_callback(rect, draw));
}

/// One draw of the view: carries the parameters of the current frame.
struct Draw {
    slot: Slot,
    /// Whose frame is drawn (`slot` itself, or another view's).
    source: Slot,
    uniforms: [f32; 8],
    correction: Correction,
    seam: bool,
    seam_shifts: [Shift; SECTORS],
}

impl egui_wgpu::CallbackTrait for Draw {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &egui_wgpu::ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(all) = resources.get_mut::<Resources>() else { return Vec::new() };
        // a bent view reads the smaller copies of the frame: made once per frame, when needed
        if self.uniforms[3] > 0.0
            && let Some(p) = all.slots.get_mut(&self.source).and_then(|r| r.planes.as_mut())
            && !p.mips_ready
        {
            all.mips.fill(device, encoder, [&p.y, &p.u, &p.v]);
            p.mips_ready = true;
        }
        // frame, lens geometry and colours come from the source view
        let Some((lenses, color, full_range, bt709, frame)) = all.slots.get(&self.source).map(|r| {
            let p = r.planes.as_ref();
            (
                r.lenses,
                r.color,
                p.is_none_or(|p| p.full_range),
                p.is_some_and(|p| p.bt709),
                p.map(|p| (p.generation, [p.y.clone(), p.u.clone(), p.v.clone()])),
            )
        }) else {
            return Vec::new();
        };
        let srgb = all.srgb;
        let (layout, sampler) = (all.layout.clone(), all.sampler.clone());
        let r = all.slot(device, self.slot);
        if self.source != self.slot {
            // drawing another view's frame: pair its textures with our parameters
            match frame {
                Some((generation, textures)) if r.mirror.as_ref().is_none_or(|(g, _)| *g != generation) => {
                    let views = textures.each_ref().map(|t| t.create_view(&wgpu::TextureViewDescriptor::default()));
                    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("view360"),
                        layout: &layout,
                        entries: &[
                            wgpu::BindGroupEntry { binding: 0, resource: r.uniforms.as_entire_binding() },
                            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&views[0]) },
                            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&views[1]) },
                            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&views[2]) },
                            wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&sampler) },
                        ],
                    });
                    r.mirror = Some((generation, bind_group));
                }
                None => r.mirror = None,
                _ => {}
            }
        }
        let bytes = pack_uniforms(&Uniforms {
            head: self.uniforms,
            full_range,
            bt709,
            srgb,
            tint_seam: self.seam,
            correction: self.correction,
            lenses,
            seam_shifts: self.seam_shifts,
            color,
        });
        queue.write_buffer(&r.uniforms, 0, &bytes);
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        let Some(all) = resources.get::<Resources>() else { return };
        let Some(r) = all.slots.get(&self.slot) else { return };
        let bind_group = if self.source == self.slot {
            r.planes.as_ref().map(|p| &p.bind_group)
        } else {
            r.mirror.as_ref().map(|(_, b)| b)
        };
        let Some(bind_group) = bind_group else { return };
        pass.set_pipeline(&all.pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod test {
    use super::wgpu::naga;
    use super::*;

    /// Setting the view to where it already is changes nothing, not even by rounding.
    #[test]
    fn set_keeps_the_same_view() {
        let mut view = View::default();
        for i in -1799..=1800 {
            let (yaw, pitch, fov) = (i as f32 * 0.1, i as f32 * 0.05, 100.0 + i as f32 * 0.03);
            view.set(yaw, pitch, fov);
            assert_eq!((view.yaw, view.pitch, view.fov), (yaw, pitch, fov));
        }
        for (yaw, expected) in [(-180.0, 180.0), (190.0, -170.0), (-190.0, 170.0), (540.0, 180.0)] {
            view.set(yaw, 0.0, 100.0);
            assert_eq!(view.yaw, expected);
        }
    }

    /// What you see is what comes out: the player's rectangle for a shape covers the same
    /// tangent plane extent (width and height) as the export of that shape.
    #[test]
    fn player_shape_matches_export() {
        let area = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(1500.0, 700.0));
        for a in Aspect::ALL {
            let shape = shape_rect(area, Some(a));
            assert!(area.contains_rect(shape.shrink(0.01)));
            assert!((shape.width() / shape.height() - a.ratio()).abs() < 1e-4);
            assert!((shape.center() - area.center()).length() < 1e-3);
            for fov in [40.0f32, 100.0, 140.0] {
                for ppp in [1.0f32, 1.5] {
                    let player = flat_tpp_f(fov, shape.width() * ppp, shape.height() * ppp);
                    let size = a.pixels(false);
                    let out = crate::export::flat_tpp(fov, size);
                    let (pw, ph) = (player * shape.width() * ppp, player * shape.height() * ppp);
                    let (ow, oh) = (out * size[0] as f32, out * size[1] as f32);
                    assert!((pw - ow).abs() < 1e-3 * ow && (ph - oh).abs() < 1e-3 * oh, "{a:?} fov {fov}");
                }
            }
        }
        // 16:9 in a 16:9 area = the free view
        let wide = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 900.0));
        let v = View::default();
        let free = v.tpp(1600.0, 900.0);
        let shaped = flat_tpp_f(v.fov, 1600.0, 900.0);
        assert!((free - shaped).abs() < 1e-6);
        assert_eq!(shape_rect(wide, None), wide);
    }

    /// The shader must compile and pass validation (otherwise the app would stop at startup).
    #[test]
    fn shader_is_valid() {
        let module = naga::front::wgsl::parse_str(include_str!("view360.wgsl"))
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(include_str!("view360.wgsl"))));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
            .validate(&module)
            .expect("invalid shader");
    }
}
