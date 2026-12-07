// Composites terminal textures as rounded, bordered, glowing quads in 3D.

struct Tile {
    mvp: mat4x4<f32>,
    // Quad size in pixels, and the size of the content rect inside it.
    quad: vec2<f32>,
    content: vec2<f32>,
    border_color: vec4<f32>,
    glow_color: vec4<f32>,
    radius: f32,
    border_width: f32,
    // Glow reach in pixels beyond the content rect.
    glow_radius: f32,
    opacity: f32,
    dim: f32,
    shadow: f32,
    // Fraction of the perimeter the glow still covers (1 = all of it).
    progress: f32,
    // How strongly the border takes the accent colour.
    accent: f32,
    // Buttons: a flat fill instead of the texture, with an icon drawn on
    // it (1 = plus, 2 = cross, 3 = nothing). Icon 0 is an ordinary tile.
    // Icons 4 and 5 are a star with nothing behind it, in the fill's
    // colour: its outline, and filled in. Icons 6 and 7 are the fill alone,
    // fading away towards the bottom of the tile, and towards the top.
    // Icon 8 is the fill with the sign for no connection on it, in the
    // accent colour.
    fill: vec4<f32>,
    // What the border is tinted with where the glow remains: the glow's
    // colour, unless the edge says something else.
    accent_color: vec4<f32>,
    icon: f32,
    // Snow only: how many of the frame's cuts it is drawn clear of, the
    // first so many (none for any other tile).
    cuts: u32,
    // How much of the texture is shown, from its top-left corner: all of
    // it at (1, 1).
    crop: vec2<f32>,
};

// Every tile of a frame, in the order drawn: a run of tiles showing the
// same picture is drawn at once, each instance being one of them.
@group(0) @binding(0) var<storage, read> tiles: array<Tile>;
// The labels the snow passes behind this frame, on whole pixels: left,
// top, right, bottom. A flake is cut at them, a pixel at a time, so that
// nothing of it is drawn on a label and the rest of it is. (As many as
// `CUTS` in scene.rs.)
@group(0) @binding(1) var<uniform> cuts: array<vec4<f32>, 64>;
@group(1) @binding(0) var content_tex: texture_2d<f32>;
@group(1) @binding(1) var content_sampler: sampler;

struct VsOut {
    @builtin(position) position: vec4<f32>,
    // Pixel position relative to the content rect's centre.
    @location(0) local: vec2<f32>,
    // Which tile this is.
    @location(1) @interpolate(flat) index: u32,
};

@vertex
fn vs(@builtin(vertex_index) vertex: u32, @builtin(instance_index) index: u32) -> VsOut {
    let tile = tiles[index];
    let corner = vec2<f32>(f32(vertex & 1u), f32((vertex >> 1u) & 1u));
    let p = (corner - vec2<f32>(0.5)) * tile.quad;
    var out: VsOut;
    out.position = tile.mvp * vec4<f32>(p, 0.0, 1.0);
    out.local = p;
    out.index = index;
    return out;
}

fn rounded_box(p: vec2<f32>, half: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - half + vec2<f32>(r);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// Position along the rectangle's perimeter as 0..1, clockwise from the
// top-left corner, for the point on the edge nearest to `p`. Points out
// beyond a corner take that corner's value; the top-left corner counts as
// the end of the loop, so it is the last part of a retracting glow to go.
fn perimeter(p: vec2<f32>, half: vec2<f32>) -> f32 {
    let size = half * 2.0;
    let over = abs(p) - half;
    let c = clamp(p, -half, half) + half;
    let total = 2.0 * (size.x + size.y);
    var s: f32;
    if over.x > 0.0 && over.y > 0.0 {
        if p.y < 0.0 {
            if p.x < 0.0 { s = total; } else { s = size.x; }
        } else {
            if p.x > 0.0 { s = size.x + size.y; } else { s = 2.0 * size.x + size.y; }
        }
    } else if over.y > over.x {
        if p.y < 0.0 {
            s = c.x;
        } else {
            s = size.x + size.y + (size.x - c.x);
        }
    } else {
        if p.x > 0.0 {
            s = size.x + c.y;
        } else {
            s = 2.0 * size.x + size.y + (size.y - c.y);
        }
    }
    return s / total;
}

fn segment(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / dot(ba, ba), 0.0, 1.0);
    return length(pa - ba * h);
}

// Distance to the edge of a five-pointed star of outer radius `r`, one
// point up (with y up), negative inside. `inner` is how far in the notches
// between the points reach, as a part of `r`.
fn star(at: vec2<f32>, r: f32, inner: f32) -> f32 {
    let k1 = vec2<f32>(0.809016994375, -0.587785252292);
    let k2 = vec2<f32>(-k1.x, k1.y);
    var p = vec2<f32>(abs(at.x), at.y);
    p = p - 2.0 * max(dot(k1, p), 0.0) * k1;
    p = p - 2.0 * max(dot(k2, p), 0.0) * k2;
    p = vec2<f32>(abs(p.x), p.y - r);
    let ba = inner * vec2<f32>(-k1.y, k1.x) - vec2<f32>(0.0, 1.0);
    let h = clamp(dot(p, ba) / dot(ba, ba), 0.0, r);
    return length(p - ba * h) * sign(p.y * ba.x - p.x * ba.y);
}

// Distance to an arc of radius `ra` and half thickness `rb` with round
// ends, centred on the origin and opening upwards (with y up). `sc` is the
// sine and cosine of half the angle it spans.
fn arc(at: vec2<f32>, sc: vec2<f32>, ra: f32, rb: f32) -> f32 {
    let p = vec2<f32>(abs(at.x), at.y);
    if sc.y * p.x > sc.x * p.y {
        return length(p - sc * ra) - rb;
    }
    return abs(length(p) - ra) - rb;
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
    let tile = tiles[in.index];
    let half = tile.content * 0.5;
    let d = rounded_box(in.local, half, tile.radius);
    let aa = max(fwidth(d), 0.0001);
    let inside = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, d);

    let uv = (in.local / tile.content + vec2<f32>(0.5)) * tile.crop;
    var color = textureSample(content_tex, content_sampler, uv);
    if tile.icon > 8.5 {
        // Out into a window of its own: a square with its top-right
        // corner left open, and an arrow going out through the opening.
        // Sizes are parts of `r`, a little under half the tile.
        color = vec4<f32>(tile.fill.rgb * tile.fill.a, tile.fill.a);
        let r = max(min(half.x, half.y) * 0.46, 0.5);
        let p = vec2<f32>(in.local.x, -in.local.y) / r;
        let px = 1.0 / r;
        let w = max(0.11, 0.75 * px);
        let box = min(
            min(
                segment(p, vec2<f32>(-0.95, 0.55), vec2<f32>(-0.95, -0.95)),
                segment(p, vec2<f32>(-0.95, -0.95), vec2<f32>(0.55, -0.95)),
            ),
            min(
                segment(p, vec2<f32>(-0.95, 0.55), vec2<f32>(-0.25, 0.55)),
                segment(p, vec2<f32>(0.55, -0.95), vec2<f32>(0.55, -0.25)),
            ),
        );
        let arrow = min(
            segment(p, vec2<f32>(-0.2, -0.2), vec2<f32>(0.95, 0.95)),
            min(
                segment(p, vec2<f32>(0.95, 0.95), vec2<f32>(0.3, 0.95)),
                segment(p, vec2<f32>(0.95, 0.95), vec2<f32>(0.95, 0.3)),
            ),
        );
        let soft = 0.75 * px;
        let ink = (1.0 - smoothstep(-soft, soft, min(box, arrow) - w)) * 0.92;
        color = mix(color, vec4<f32>(1.0), ink);
    } else if tile.icon > 7.5 {
        // No connection: a dot with two arcs of signal fanning out above
        // it, and a stroke through them from the top left, with the arcs
        // cut back a little way from the stroke on either side. Sizes are
        // parts of `r`, a little over half the tile; `px` is a pixel in
        // those, and no line is thinner than a pixel and a half.
        color = vec4<f32>(tile.fill.rgb * tile.fill.a, tile.fill.a);
        // (A tile of no size is never drawn with this; the floor keeps
        // the sums finite all the same.)
        let r = max(min(half.x, half.y) * 1.12, 0.5);
        let p = vec2<f32>(in.local.x, -in.local.y) / r;
        let px = 1.0 / r;
        let w = max(0.085, 0.75 * px);
        let root = p - vec2<f32>(0.0, -0.42);
        let fan = vec2<f32>(0.76604444, 0.64278761);
        let signal = min(
            length(root) - max(0.13, 1.2 * px),
            min(arc(root, fan, 0.47, w), arc(root, fan, 0.86, w)),
        );
        let stroke = segment(p, vec2<f32>(-0.54, 0.56), vec2<f32>(0.50, -0.48)) - w;
        let clear = stroke - max(0.09, px);
        let soft = 0.75 * px;
        let ink = max(
            (1.0 - smoothstep(-soft, soft, signal)) * smoothstep(-soft, soft, clear),
            1.0 - smoothstep(-soft, soft, stroke),
        );
        color = mix(color, vec4<f32>(tile.accent_color.rgb, 1.0), ink);
    } else if tile.icon > 5.5 {
        // A fill that is whole at one edge and gone at the other.
        var left = 1.0 - uv.y;
        if tile.icon > 6.5 {
            left = uv.y;
        }
        let cover = tile.fill.a * smoothstep(0.0, 1.0, left);
        color = vec4<f32>(tile.fill.rgb * cover, cover);
    } else if tile.icon > 3.5 {
        // A star, a little below centre so that it sits level with text.
        let r = min(half.x, half.y) * 0.62;
        let edge = star(vec2<f32>(in.local.x, r * 0.08 - in.local.y), r, 0.46);
        let line = max(r * 0.15, 1.0);
        var ink = 1.0 - smoothstep(-0.6, 0.6, edge);
        if tile.icon < 4.5 {
            // Only its outline: a line just inside the edge.
            ink = 1.0 - smoothstep(-0.6, 0.6, abs(edge + line * 0.5) - line * 0.5);
        }
        color = vec4<f32>(tile.fill.rgb, 1.0) * (tile.fill.a * ink);
    } else if tile.icon > 0.5 {
        color = vec4<f32>(tile.fill.rgb * tile.fill.a, tile.fill.a);
        // Two crossed strokes; the cross is the plus turned 45 degrees.
        var q = in.local;
        if tile.icon > 1.5 {
            q = vec2<f32>(q.x + q.y, q.y - q.x) * 0.70710678;
        }
        let arm = min(half.x, half.y) * 0.42;
        let thickness = max(min(half.x, half.y) * 0.09, 0.75);
        let stroke = min(
            segment(q, vec2<f32>(-arm, 0.0), vec2<f32>(arm, 0.0)),
            segment(q, vec2<f32>(0.0, -arm), vec2<f32>(0.0, arm)),
        ) - thickness;
        // Icon 3 is a plain fill with nothing drawn on it.
        let drawn = 1.0 - step(2.5, tile.icon);
        let ink = (1.0 - smoothstep(-0.75, 0.75, stroke)) * 0.92 * drawn;
        color = mix(color, vec4<f32>(1.0), ink);
    }
    color = vec4<f32>(color.rgb * (1.0 - tile.dim), color.a);

    // The glow counts down by retracting around the edge: the part of the
    // perimeter before `gone` has already disappeared.
    let soft = 0.02;
    let gone = (1.0 - tile.progress) * (1.0 + soft);
    var remaining = smoothstep(gone - soft, gone, perimeter(in.local, half));
    // Out beyond the top-left corner the loop's end meets its start; blend
    // between the two so the glow has no hard seam there.
    let over = abs(in.local) - half;
    if over.x > 0.0 && over.y > 0.0 && in.local.x < 0.0 && in.local.y < 0.0 {
        let start = smoothstep(gone - soft, gone, 0.0);
        remaining = mix(remaining, start, over.y / (over.x + over.y));
    }

    // Border ring just inside the edge, tinted where the glow remains.
    let tint = tile.accent * remaining;
    let border_rgb = mix(tile.border_color.rgb, tile.accent_color.rgb, tint);
    let border_a = mix(tile.border_color.a, 1.0, tint);
    let ring = (1.0 - smoothstep(-aa * 0.5, aa * 0.5, abs(d + tile.border_width * 0.5) - tile.border_width * 0.5))
        * border_a;
    color = mix(color, vec4<f32>(border_rgb, 1.0), ring);
    var out = color * inside;

    // Outside the rect: a soft drop shadow plus the status glow.
    let outside = 1.0 - inside;
    let dist = max(d, 0.0);
    let shadow_d = rounded_box(in.local - vec2<f32>(0.0, tile.glow_radius * 0.18), half, tile.radius);
    let shadow = tile.shadow * exp(-max(shadow_d, 0.0) / (tile.glow_radius * 0.35)) * 0.55;
    let falloff = exp(-dist / (tile.glow_radius * 0.3));
    let glow = tile.glow_color.a * falloff * remaining;
    let halo_alpha = clamp(shadow * (1.0 - glow) + glow, 0.0, 1.0);
    let halo = vec4<f32>(tile.glow_color.rgb * glow, halo_alpha);
    out = out + halo * outside;

    // A pixel of a flake in one of its cuts is not drawn. (Nothing drawn
    // there leaves what is behind as it was, the colours being
    // premultiplied.)
    var kept = 1.0;
    for (var i = 0u; i < tile.cuts; i++) {
        let cut = cuts[i];
        if all(in.position.xy >= cut.xy) && all(in.position.xy < cut.zw) {
            kept = 0.0;
            break;
        }
    }
    return out * (tile.opacity * kept);
}
