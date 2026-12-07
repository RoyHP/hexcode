// Draws one terminal's cells into its own texture: solid rectangles
// (backgrounds, cursor, underlines) and glyphs from the atlas.

struct Globals {
    size: vec2<f32>,
    _pad: vec2<f32>,
};

// The glyph atlas is the same for every terminal: it is bound apart, and
// changed once for them all when it grows.
struct AtlasSize {
    size: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(1) @binding(0) var<uniform> atlas_size: AtlasSize;
@group(1) @binding(1) var atlas: texture_2d<f32>;
@group(1) @binding(2) var atlas_sampler: sampler;

struct VsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) kind: u32,
};

@vertex
fn vs(
    @builtin(vertex_index) vertex: u32,
    @location(0) pos: vec2<f32>,
    @location(1) size: vec2<f32>,
    @location(2) uv: vec4<f32>,
    @location(3) color: vec4<f32>,
    @location(4) kind: u32,
) -> VsOut {
    let corner = vec2<f32>(f32(vertex & 1u), f32((vertex >> 1u) & 1u));
    let p = pos + corner * size;
    var out: VsOut;
    out.position = vec4<f32>(
        p.x / globals.size.x * 2.0 - 1.0,
        1.0 - p.y / globals.size.y * 2.0,
        0.0,
        1.0,
    );
    out.uv = (uv.xy + corner * uv.zw) / atlas_size.size;
    out.color = color;
    out.kind = kind;
    return out;
}

// kind 0: solid, 1: tinted glyph mask, 2: colour glyph. Output is
// premultiplied alpha.
@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
    if in.kind == 0u {
        return vec4<f32>(in.color.rgb * in.color.a, in.color.a);
    }
    let texel = textureSampleLevel(atlas, atlas_sampler, in.uv, 0.0);
    if in.kind == 1u {
        let a = texel.a * in.color.a;
        return vec4<f32>(in.color.rgb * a, a);
    }
    return texel * in.color.a;
}
