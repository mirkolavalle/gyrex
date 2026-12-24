// 360 view from dual fisheye.
// Conventions (identical to ffmpeg v360): x right, y up, z forward (axis of the front lens);
// the view rotates by roll, then pitch (> 0 looks up), then yaw (> 0 looks right).

// One lens (src/insta360/lenses.rs).
struct Lens {
    place: vec4f,       // in texture coordinates: center (u, v), focal length (x, y)
    radial: vec4f,      // k1, k2, k3, k4
    tangential: vec4f,  // p1, p2, then how much each grows with r²
    prism: vec4f,       // shift along x with r² and r⁴, then along y with r² and r⁴
    xi: f32,            // Mei's ξ; 0 = equidistant model
}

struct Uniforms {
    center: vec2f,    // view center in framebuffer pixels (y pointing down)
    tpp: f32,         // tangent per pixel (equirectangular: radians per pixel)
    // flat view: distance of the eye behind the centre of the sphere (0 = perspective, 1 =
    // stereographic, src/gpu/projection.rs); < 0 = equirectangular (360 export)
    projection: f32,
    yaw: f32,         // radians, >0 looks right
    pitch: f32,       // radians, >0 looks up
    roll: f32,        // radians
    blend: f32,       // half-width of the blend on the seam, radians
    full_range: f32,  // 1 = YUV 0..255 (X2), 0 = 16..235
    bt709: f32,       // 1 = BT.709 matrix, 0 = BT.601 (X2)
    srgb: f32,        // 1 = the framebuffer is sRGB (must be written in linear)
    seam: f32,        // 1 = tint the seam area between the lenses red (for checking)
    // rotation from the view to the camera frame (stabilization; identity when off)
    correction: mat3x3f,
    lens_front: Lens,
    lens_back: Lens,
    // rotation of the back lens relative to the front one
    back_rotation: mat3x3f,
    // dynamic stitching: shift of the back image relative to the front one (radians) in
    // 64 sectors around the front lens axis, 4 per vec4 (src/insta360/seam.rs); zero when off.
    // First 16: across the seam (polar angle), then 16: along it (azimuth).
    seam_shift: array<vec4f, 32>,
    // colour adjustments (src/color.rs), -1..1: saturation, contrast, shadows; 0 = as in the file
    color: vec4f,
    // rolling shutter: how the camera is turned (rotation vector, radians) when each part of the
    // image is read, from the top row to the bottom one, relative to `correction`
    // (src/insta360/stabilization.rs); the w of the first is 0 when off
    readout: array<vec4f, 9>,
}

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var tex_y: texture_2d<f32>;
@group(0) @binding(2) var tex_u: texture_2d<f32>;
@group(0) @binding(3) var tex_v: texture_2d<f32>;
@group(0) @binding(4) var samp: sampler;

const PI: f32 = 3.14159265358979;
const SECTORS: f32 = 64.0;
// how far from the seam the warp of the dynamic stitching extends (15°)
const WARP: f32 = 0.2618;

// A single triangle covering the whole view.
@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
}

// Coordinates in the frame of the front lens (right half) or back lens (left half).
// Factory calibration: Mei's unified model with distortion; without it (ξ = 0) equidistant
// model, distance from the center proportional to the angle from the lens axis.
fn lens_uv(d: vec3f, front: bool) -> vec2f {
    var dd = d;
    var l = u.lens_front;
    if !front {
        // the back lens looks towards -z (x and z mirrored), with a small rotation of its own
        dd = u.back_rotation * vec3f(-d.x, d.y, -d.z);
        l = u.lens_back;
    }
    let p = l.place;
    if l.xi <= 0.0 {
        let theta = acos(clamp(dd.z, -1.0, 1.0));
        let phi = atan2(dd.y, dd.x);
        return vec2f(p.x + p.z * theta * cos(phi), p.y - p.w * theta * sin(phi));
    }
    // beyond cos θ = −1/ξ the projection folds back: not visible (the blend weight is 0 there)
    if 1.0 + l.xi * dd.z <= 0.0 {
        return vec2f(-1.0, -1.0);
    }
    // lens frame of OpenCV: y down
    let q = vec2f(dd.x, -dd.y) / (dd.z + l.xi);
    let r2 = dot(q, q);
    let k = l.radial;
    let radial = 1.0 + r2 * (k.x + r2 * (k.y + r2 * (k.z + r2 * k.w)));
    let t = l.tangential.xy + r2 * l.tangential.zw;
    let qd = vec2f(
        q.x * radial + 2.0 * t.x * q.x * q.y + t.y * (r2 + 2.0 * q.x * q.x),
        q.y * radial + t.x * (r2 + 2.0 * q.y * q.y) + 2.0 * t.y * q.x * q.y,
    ) + r2 * (l.prism.xz + r2 * l.prism.yw);
    return p.xy + p.zw * qd;
}

// `lens_uv` following the rolling shutter: the rows of the image are read one after the other
// while the camera moves, so where a direction is seen depends on when its row is read.
fn lens_uv_moving(d: vec3f, front: bool) -> vec2f {
    var uv = lens_uv(d, front);
    if u.readout[0].w < 0.5 {
        return uv;
    }
    // the row where it ends up is not the one it started from: the second round settles it
    for (var round = 0; round < 2; round++) {
        let x = clamp(uv.y, 0.0, 1.0) * 8.0;
        let i = min(u32(x), 7u);
        let r = mix(u.readout[i].xyz, u.readout[i + 1u].xyz, x - f32(i));
        // small rotation, to the second order
        let c = cross(r, d);
        uv = lens_uv(d + c + 0.5 * cross(r, c), front);
    }
    return uv;
}

// Reads Y, U, V and converts to RGB (values as in the file, i.e. with sRGB gamma).
// `lod`: which smaller copy of the frame to read (src/gpu/mips.rs), 0 = full size.
fn sample_yuv(uv: vec2f, lod: f32) -> vec3f {
    // the colour planes are already half as big
    let color_lod = max(lod - 1.0, 0.0);
    var y = textureSampleLevel(tex_y, samp, uv, lod).r;
    var cb = textureSampleLevel(tex_u, samp, uv, color_lod).r - 128.0 / 255.0;
    var cr = textureSampleLevel(tex_v, samp, uv, color_lod).r - 128.0 / 255.0;
    if u.full_range < 0.5 {
        y = (y - 16.0 / 255.0) * (255.0 / 219.0);
        cb = cb * (255.0 / 224.0);
        cr = cr * (255.0 / 224.0);
    }
    var rgb: vec3f;
    if u.bt709 > 0.5 {
        rgb = vec3f(y + 1.5748 * cr, y - 0.187324 * cb - 0.468124 * cr, y + 1.8556 * cb);
    } else {
        rgb = vec3f(y + 1.402 * cr, y - 0.344136 * cb - 0.714136 * cr, y + 1.772 * cb);
    }
    return clamp(rgb, vec3f(0.0), vec3f(1.0));
}

fn seam_value(i: u32) -> f32 {
    return u.seam_shift[i / 4u][i % 4u];
}

// Seam shift (across, along) at azimuth `psi`, linearly interpolated between sectors (circular).
fn seam_shift_at(psi: f32) -> vec2f {
    let x = fract(psi / (2.0 * PI) + 1.0) * SECTORS;
    let i0 = u32(floor(x)) % 64u;
    let i1 = (i0 + 1u) % 64u;
    let across = mix(seam_value(i0), seam_value(i1), fract(x));
    let along = mix(seam_value(64u + i0), seam_value(64u + i1), fract(x));
    return vec2f(across, along);
}

// Direction from the polar angle from +z (`a`) and the azimuth around z (`psi`).
fn from_angles(a: f32, psi: f32) -> vec3f {
    return vec3f(sin(a) * cos(psi), sin(a) * sin(psi), cos(a));
}

// Colour adjustments, on gamma encoded values. The curves always rise: no inverted tones.
fn adjust(c: vec3f) -> vec3f {
    if all(u.color.xyz == vec3f(0.0)) {
        return c;
    }
    let weights = vec3f(0.2126, 0.7152, 0.0722);
    // shadows: moves the luma of the dark parts only, keeping their hue
    let l = dot(c, weights);
    let dark = 1.0 - l;
    var o = c * (1.0 + 0.9 * u.color.z * dark * dark * dark);
    // contrast: S curve through black, middle grey and white
    o = clamp(o, vec3f(0.0), vec3f(1.0));
    o = o + 0.9 * u.color.y * o * (1.0 - o) * (2.0 * o - 1.0);
    // saturation: distance from the grey of the same luma
    o = mix(vec3f(dot(o, weights)), o, 1.0 + u.color.x);
    return clamp(o, vec3f(0.0), vec3f(1.0));
}

fn srgb_to_linear(c: vec3f) -> vec3f {
    return select(pow((c + 0.055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(0.04045));
}

// Direction seen by a pixel, in the camera frame.
fn view_ray(pos: vec2f) -> vec3f {
    var d: vec3f;
    if u.projection < 0.0 {
        // equirectangular (whole sphere centred on `center`, `tpp` radians per pixel):
        // longitude across, latitude down
        let lon = (pos.x - u.center.x) * u.tpp;
        let lat = (u.center.y - pos.y) * u.tpp;
        d = vec3f(cos(lat) * sin(lon), sin(lat), cos(lat) * cos(lon));
    } else {
        let q = vec2f(pos.x - u.center.x, u.center.y - pos.y);
        if u.projection > 0.0 {
            // from the eye through the plane to the far side of the sphere
            let s = q * u.tpp / (1.0 + u.projection);
            let s2 = dot(s, s);
            let inside = max(1.0 + s2 * (1.0 - u.projection * u.projection), 0.0);
            let t = (u.projection + sqrt(inside)) / (1.0 + s2);
            d = normalize(vec3f(s * t, t - u.projection));
        } else {
            d = normalize(vec3f(q * u.tpp, 1.0));
        }
    }

    // roll, then pitch, then yaw
    let cr = cos(u.roll);
    let sr = sin(u.roll);
    d = vec3f(d.x * cr + d.y * sr, -d.x * sr + d.y * cr, d.z);
    let cp = cos(u.pitch);
    let sp = sin(u.pitch);
    d = vec3f(d.x, d.y * cp + d.z * sp, -d.y * sp + d.z * cp);
    let cy = cos(u.yaw);
    let sy = sin(u.yaw);
    d = vec3f(d.x * cy + d.z * sy, d.y, -d.x * sy + d.z * cy);
    // stabilization: from the "virtual" view to the moving camera
    return u.correction * d;
}

// Colour of a lens in direction `d`. `dx`, `dy`: directions of the next pixels, to average
// the area of the image that falls in this pixel (wide views shrink it a lot: without the
// average the details flicker).
fn sample_lens(d: vec3f, dx: vec3f, dy: vec3f, front: bool) -> vec3f {
    let uv = lens_uv_moving(d, front);
    if u.projection <= 0.0 {
        return sample_yuv(uv, 0.0);
    }
    let size = vec2f(textureDimensions(tex_y));
    let still = lens_uv(d, front);
    let ux = lens_uv(dx, front) - still;
    let uy = lens_uv(dy, front) - still;
    // four reads, each covering half of the pixel's side
    let lod = max(log2(max(length(ux * size), length(uy * size))) - 1.0, 0.0);
    return 0.25 * (sample_yuv(uv + 0.25 * (ux + uy), lod) + sample_yuv(uv + 0.25 * (ux - uy), lod)
        + sample_yuv(uv - 0.25 * (ux + uy), lod) + sample_yuv(uv - 0.25 * (ux - uy), lod));
}

@fragment
fn fs_main(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let d = view_ray(pos.xy);
    let dx = view_ray(pos.xy + vec2f(1.0, 0.0));
    let dy = view_ray(pos.xy + vec2f(0.0, 1.0));

    // weight of the front lens, blended around 90° from the +z axis
    let a = acos(clamp(d.z, -1.0, 1.0));
    let quarter = PI * 0.5;
    let wf = 1.0 - smoothstep(quarter - u.blend, quarter + u.blend + 1e-5, a);

    // dynamic stitching: near the seam each lens is warped by half the measured shift,
    // so that the two images meet halfway (fades out within WARP of the seam)
    var df = d;
    var db = d;
    let near = 1.0 - smoothstep(0.0, WARP, abs(a - quarter));
    if near > 0.0 {
        let psi = atan2(d.y, d.x);
        let half_shift = 0.5 * near * seam_shift_at(psi);
        df = from_angles(a - half_shift.x, psi - half_shift.y);
        db = from_angles(a + half_shift.x, psi + half_shift.y);
    }

    // textureSampleLevel does not require uniform control flow: we can read only what is needed
    var c: vec3f;
    if wf >= 1.0 {
        c = sample_lens(df, dx + df - d, dy + df - d, true);
    } else if wf <= 0.0 {
        c = sample_lens(db, dx + db - d, dy + db - d, false);
    } else {
        c = mix(sample_lens(db, dx + db - d, dy + db - d, false), sample_lens(df, dx + df - d, dy + df - d, true), wf);
    }
    c = adjust(c);
    if u.seam > 0.5 && wf > 0.0 && wf < 1.0 {
        c = mix(c, vec3f(1.0, 0.0, 0.0), 0.45);
    }
    if u.srgb > 0.5 {
        c = srgb_to_linear(c);
    }
    return vec4f(c, 1.0);
}
