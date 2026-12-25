// Shows a picture of a scene over the whole target.
@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var smoothly: sampler;

struct Corner {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs(@builtin(vertex_index) index: u32) -> Corner {
    let uv = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return Corner(vec4f(uv.x * 2. - 1., 1. - uv.y * 2., 0., 1.), uv);
}

@fragment
fn fs(corner: Corner) -> @location(0) vec4f {
    return textureSample(picture, smoothly, corner.uv);
}
