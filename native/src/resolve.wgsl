struct Params {
    offset_x: u32,
    offset_y: u32,
    scale: u32,
    inv_weight: f32,
}

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var<uniform> params: Params;

@vertex
fn vs(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
    let x = f32((idx & 1u) << 2u) - 1.0;
    let y = f32((idx & 2u) << 1u) - 1.0;
    return vec4<f32>(x, y, 0.0, 1.0);
}

@fragment
fn fs_copy(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<u32>(u32(pos.x) + params.offset_x, u32(pos.y) + params.offset_y);
    return textureLoad(src_tex, p, 0);
}

@fragment
fn fs_down2(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<u32>(u32(pos.x) * 2u + params.offset_x, u32(pos.y) * 2u + params.offset_y);
    let c00 = textureLoad(src_tex, p, 0);
    let c10 = textureLoad(src_tex, p + vec2<u32>(1u, 0u), 0);
    let c01 = textureLoad(src_tex, p + vec2<u32>(0u, 1u), 0);
    let c11 = textureLoad(src_tex, p + vec2<u32>(1u, 1u), 0);
    return (c00 + c10 + c01 + c11) * 0.25;
}

@fragment
fn fs_resolve(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<u32>(u32(pos.x), u32(pos.y));
    return clamp(textureLoad(src_tex, p, 0) * params.inv_weight, vec4<f32>(0.0), vec4<f32>(1.0));
}
