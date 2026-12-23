// RGB image (gamma encoded, 0..1) → YUV 4:2:0 planes for the video encoder:
// BT.709 matrix, "TV" range (Y 16..235, U/V 16..240), the usual one for HD and 4K video.

@group(0) @binding(0) var rgb: texture_2d<f32>;

// A single triangle covering the whole target.
@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
}

fn luma(c: vec3f) -> f32 {
    return dot(c, vec3f(0.2126, 0.7152, 0.0722));
}

// Y plane, same size as the image.
@fragment
fn fs_luma(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let c = textureLoad(rgb, vec2i(pos.xy), 0).rgb;
    return vec4f((16.0 + 219.0 * luma(c)) / 255.0, 0.0, 0.0, 1.0);
}

struct Chroma {
    @location(0) u: vec4f,
    @location(1) v: vec4f,
}

// U and V planes, half as wide and high: each value is the average of a 2×2 block.
@fragment
fn fs_chroma(@builtin(position) pos: vec4f) -> Chroma {
    let p = vec2i(pos.xy) * 2;
    let last = vec2i(textureDimensions(rgb)) - 1;
    var c = vec3f(0.0);
    for (var dy = 0; dy < 2; dy++) {
        for (var dx = 0; dx < 2; dx++) {
            c += textureLoad(rgb, min(p + vec2i(dx, dy), last), 0).rgb;
        }
    }
    c *= 0.25;
    let y = luma(c);
    let cb = (c.b - y) / 1.8556;
    let cr = (c.r - y) / 1.5748;
    var out: Chroma;
    out.u = vec4f((128.0 + 224.0 * cb) / 255.0, 0.0, 0.0, 1.0);
    out.v = vec4f((128.0 + 224.0 * cr) / 255.0, 0.0, 0.0, 1.0);
    return out;
}
