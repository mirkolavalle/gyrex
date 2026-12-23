// Splits the interleaved colour plane of a decoded image into the U and V planes.

@group(0) @binding(0) var uv_plane: texture_2d<f32>;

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
