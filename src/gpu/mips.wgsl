// Halves a plane: each pixel is the average of a 2×2 block (one filtered read between them).

@group(0) @binding(0) var plane: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;

struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

// A single triangle covering the whole target.
@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> Vertex {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return Vertex(vec4f(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0), p);
}

@fragment
fn fs_main(v: Vertex) -> @location(0) vec4f {
    return textureSampleLevel(plane, samp, v.uv, 0.0);
}
