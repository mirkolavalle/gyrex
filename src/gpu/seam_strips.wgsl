// Reads the frame at the points where the dynamic stitching compares the two lenses
// (src/insta360/seam.rs): one pixel of the target for each point.

@group(0) @binding(0) var luma: texture_2d<f32>;
// the first of the four pixels around each point; negative = outside the image of its lens
@group(0) @binding(1) var places: texture_2d<i32>;

// A single triangle covering the whole target.
@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
}

// The four pixels, as they are: the processor blends them, so that the result is exactly the one
// that it gets from the whole frame, on any card.
@fragment
fn fs_main(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let p = textureLoad(places, vec2i(pos.xy), 0).xy;
    if p.x < 0 {
        return vec4f(0.0);
    }
    return vec4f(
        textureLoad(luma, p, 0).r,
        textureLoad(luma, p + vec2i(1, 0), 0).r,
        textureLoad(luma, p + vec2i(0, 1), 0).r,
        textureLoad(luma, p + vec2i(1, 1), 0).r,
    );
}
