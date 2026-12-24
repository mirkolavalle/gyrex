// Splits the interleaved colour plane of a decoded image into the U and V planes, and brings the
// 10-bit images to the 8 bits of the planes.

@group(0) @binding(0) var uv_plane: texture_2d<f32>;
// luma or colour plane of a 10-bit image: the value is in the high bits of 16
@group(0) @binding(0) var plane_10: texture_2d<u32>;

struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

struct Planes {
    @location(0) u: vec4f,
    @location(1) v: vec4f,
}

// A single triangle covering the whole viewport.
@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> Vertex {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return Vertex(vec4f(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0), p);
}

@fragment
fn fs_main(v: Vertex) -> Planes {
    let c = textureLoad(uv_plane, vec2i(v.uv * vec2f(textureDimensions(uv_plane))), 0);
    return Planes(vec4f(c.r), vec4f(c.g));
}

// 10-bit value to 0..1 on the 8-bit scale (four 10-bit steps are one 8-bit step).
fn to_8_bits(v: vec2u) -> vec2f {
    return vec2f(v >> vec2u(6u)) / 1020.0;
}

@fragment
fn fs_luma_10(v: Vertex) -> @location(0) vec4f {
    let c = textureLoad(plane_10, vec2i(v.uv * vec2f(textureDimensions(plane_10))), 0);
    return vec4f(to_8_bits(c.rg).x);
}

@fragment
fn fs_main_10(v: Vertex) -> Planes {
    let c = to_8_bits(textureLoad(plane_10, vec2i(v.uv * vec2f(textureDimensions(plane_10))), 0).rg);
    return Planes(vec4f(c.x), vec4f(c.y));
}
