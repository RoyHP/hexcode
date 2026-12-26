// The About screen (src/about.rs): first the whole of it at its own size, a
// pixel for each of its pixels, then that made as large as the window.
//
// Behind everything is a tunnel with six walls, laid with hexagons in twelve
// lanes. A lane is a channel of the tune and a hexagon along it a row, lit if
// a note is struck there: the tune's own pattern, coming nearer as it plays.
// Where the ring is, it is heard.

struct Look {
    // Where the tunnel goes to, and where in it the eye is.
    end: vec2<f32>,
    eye: vec2<f32>,
    // How it is turned: cosine and sine.
    turn: vec2<f32>,
    // Which of `lights`' rows is at the ring, and how deep the name is.
    row: f32,
    deep: f32,
    // How far the words along the bottom have gone, and how far they are
    // through their wave.
    along: f32,
    wave: f32,
    // Where the light that passes over the name is.
    shine: f32,
    // 1 in a still picture, where the words stand elsewhere.
    still: f32,
    // How loud each lane is.
    loud: array<vec4<f32>, 3>,
    // A byte for each hexagon, twelve to a row: its colour in the highest two
    // bits and how bright it is in the others.
    lights: array<vec4<u32>, 24>,
}

@group(0) @binding(0) var<uniform> look: Look;
// What stands still over the tunnel; under it, from row SIZE.y, the name.
@group(0) @binding(1) var art: texture_2d<f32>;
@group(0) @binding(2) var words: texture_2d<f32>;

const SIZE = vec2<i32>(336, 224);
const NAME = vec4<i32>(23, 40, 289, 46);
// Where the words along the bottom go, and how high they are.
const WORDS = vec2<i32>(199, 18);
const LANES = 12;
const ROWS = 32;
const FOCUS = 97.0;
// From the middle of a wall to the tunnel's; a wall is 1 wide.
const WALL = 0.8660254;
// How long a row is.
const LONG = 0.5;

// Six steps from the dark to the light, of four colours.
const RAMPS = array<vec3<f32>, 24>(
    vec3(0.035, 0.020, 0.085), vec3(0.075, 0.043, 0.190), vec3(0.130, 0.075, 0.330),
    vec3(0.205, 0.122, 0.520), vec3(0.322, 0.200, 0.769), vec3(0.560, 0.450, 1.000),
    vec3(0.035, 0.020, 0.085), vec3(0.055, 0.120, 0.215), vec3(0.075, 0.300, 0.300),
    vec3(0.130, 0.540, 0.370), vec3(0.247, 0.816, 0.498), vec3(0.640, 1.000, 0.790),
    vec3(0.035, 0.020, 0.085), vec3(0.060, 0.105, 0.270), vec3(0.086, 0.227, 0.490),
    vec3(0.120, 0.410, 0.720), vec3(0.247, 0.663, 0.933), vec3(0.650, 0.900, 1.000),
    vec3(0.035, 0.020, 0.085), vec3(0.170, 0.060, 0.215), vec3(0.400, 0.110, 0.330),
    vec3(0.690, 0.200, 0.400), vec3(0.957, 0.376, 0.478), vec3(1.000, 0.760, 0.630),
);

const GRAIN = array<f32, 16>(
    0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0,
);

@vertex
fn whole(@builtin(vertex_index) n: u32) -> @builtin(position) vec4<f32> {
    let at = vec2(f32((n << 1u) & 2u), f32(n & 2u));
    return vec4(at * 2.0 - 1.0, 0.0, 1.0);
}

// A colour of a ramp, 0 to 1 along it: one of its six, or two of them mixed
// pixel by pixel.
fn shade(ramp: u32, much: f32, at: vec2<i32>) -> vec3<f32> {
    var ramps = RAMPS;
    var grain = GRAIN;
    let fine = (grain[(at.y & 3) * 4 + (at.x & 3)] + 0.5) / 16.0;
    let step = clamp(floor(much * 5.0 + fine), 0.0, 5.0);
    return ramps[ramp * 6u + u32(step)];
}

fn light(lane: i32, row: i32) -> vec2<f32> {
    if row < 0 || row >= ROWS {
        return vec2(0.0);
    }
    let n = u32(row * LANES + lane);
    let byte = (look.lights[n / 16u][(n / 4u) % 4u] >> ((n % 4u) * 8u)) & 255u;
    return vec2(f32(byte >> 6u), f32(byte & 63u) / 63.0);
}

fn tunnel(at: vec2<i32>) -> vec3<f32> {
    let off = vec2<f32>(at) + 0.5 - look.end;
    let to = vec2(off.x * look.turn.x - off.y * look.turn.y, off.x * look.turn.y + off.y * look.turn.x);
    // The wall that is met first.
    var far = 1e6;
    var wall = 0;
    var side = vec2(1.0, 0.0);
    for (var n = 0; n < 6; n++) {
        let angle = f32(n) * 1.0471976 + 1.5707963;
        let out = vec2(cos(angle), sin(angle));
        let by = dot(out, to);
        if by > 0.001 {
            let there = FOCUS * (WALL - dot(out, look.eye)) / by;
            if there < far {
                far = there;
                wall = n;
                side = vec2(-out.y, out.x);
            }
        }
    }
    let across = dot(side, to * far / FOCUS + look.eye) + 0.5;
    let lane = (f32(wall) + clamp(across, 0.0, 0.999)) * 2.0;
    let row = (far - 1.0) / LONG + look.row;
    // The hexagon it is in: of the two lanes nearest the one whose is nearer.
    // (Every other lane is half a row further on.)
    var best = 9.0;
    var cell = vec2(0);
    var inside = vec2(0.0);
    let first = i32(floor(lane - 0.5));
    for (var n = first; n <= first + 1; n++) {
        let half = 0.5 * f32(n & 1);
        let near = round(row - 0.5 - half);
        let by = vec2((lane - f32(n) - 0.5) * 0.8660254, row - 0.5 - half - near);
        if dot(by, by) < best {
            best = dot(by, by);
            cell = vec2((n + LANES) % LANES, i32(near));
            inside = abs(by);
        }
    }
    let rim = 0.5 - max(inside.y, inside.x * 0.8660254 + inside.y * 0.5);
    // How much of a row one pixel is there: the lines are never thinner.
    let pixel = far * far / (FOCUS * WALL * LONG);
    let fog = clamp(1.3 - far * 0.11, 0.0, 1.0);
    let line = rim < max(0.055, 0.45 * pixel);
    let lit = light(cell.x, cell.y);
    var ramp = 0u;
    var much = select(0.17, 0.42, line);
    if lit.y > 0.0 && !line {
        ramp = u32(lit.x);
        much = max(much, lit.y * select(0.78, 1.0, rim > 0.2));
    }
    much *= fog;
    // The ring: each lane's part of it is as bright as the lane is loud.
    let ring = abs(far - 1.0) / max(far * far / (FOCUS * WALL), 0.001);
    let n = i32(lane);
    let loud = look.loud[n / 4][n % 4];
    if ring < 1.0 + loud {
        ramp = select(2u, 1u, loud > 0.02);
        much = max(much, 0.45 + 0.55 * loud);
    }
    // Behind the small words it is darker.
    let upper = abs(vec2<f32>(at) - vec2(168.0, 110.0)) - vec2(70.0, 8.0);
    let lower = abs(vec2<f32>(at) - vec2(168.0, 168.0 - 42.0 * look.still)) - vec2(128.0, 3.0);
    let away = min(length(max(upper, vec2(0.0))), length(max(lower, vec2(0.0))));
    return shade(ramp, much * mix(0.45, 1.0, clamp(away / 22.0, 0.0, 1.0)), at);
}

fn in_name(at: vec2<i32>) -> bool {
    let by = at - NAME.xy;
    if any(by < vec2(0)) || any(by >= NAME.zw) {
        return false;
    }
    return textureLoad(art, vec2(by.x, SIZE.y + by.y), 0).x > 0.5;
}

@fragment
fn small(@builtin(position) place: vec4<f32>) -> @location(0) vec4<f32> {
    let at = vec2<i32>(place.xy);
    var colour = tunnel(at);

    // The name, cut out of something thick that goes back into the tunnel.
    let near = vec2<f32>(at) + 0.5;
    if in_name(at) {
        let y = at.y - NAME.y;
        let up = y < NAME.w / 2;
        colour = select(vec3(0.220, 0.722, 0.416), vec3(0.365, 0.960, 0.608), up);
        if !in_name(at - vec2(0, 1)) || !in_name(at - vec2(1, 0)) {
            colour = select(vec3(0.365, 0.960, 0.608), vec3(0.800, 1.000, 0.890), up);
        } else if !in_name(at + vec2(0, 1)) || !in_name(at + vec2(1, 0)) {
            colour = select(vec3(0.120, 0.500, 0.300), vec3(0.220, 0.722, 0.416), up);
        }
        let by = abs(f32(at.x) - f32(y) * 0.577 - look.shine);
        if by < 5.0 || (by > 7.0 && by < 9.0) {
            colour = mix(colour, vec3(1.0), 0.55);
        }
    } else if at.y > NAME.y - 20 && at.y < NAME.y + NAME.w + 20 {
        let layers = i32(look.deep);
        for (var n = 1; n <= layers; n++) {
            let behind = look.end + (near - look.end) * (1.0 + f32(n) * 0.0125);
            if in_name(vec2<i32>(floor(behind))) {
                colour = shade(0u, 0.93 - 0.6 * f32(n) / 14.0, at);
                break;
            }
            // (A dark line round it all, so that it stands off the walls.)
            if n == layers {
                let edge = vec2<i32>(floor(behind));
                if in_name(edge + vec2(1, 0)) || in_name(edge - vec2(1, 0))
                    || in_name(edge + vec2(0, 1)) || in_name(edge - vec2(0, 1)) {
                    colour = vec3(0.035, 0.020, 0.085);
                }
            }
        }
    }

    let over = textureLoad(art, at, 0);
    colour = over.rgb + colour * (1.0 - over.a);

    // The words along the bottom, on their wave.
    if look.still < 0.5 {
        let long = i32(textureDimensions(words).x);
        let wave = i32(round(3.0 * sin(f32(at.x) * 0.045 + look.wave)));
        let row = at.y - WORDS.x - wave;
        if row >= 0 && row < WORDS.y {
            let column = i32(look.along) + at.x - SIZE.x;
            if column >= 0 && textureLoad(words, vec2(column % long, row), 0).x > 0.5 {
                colour = shade(select(1u, 2u, row > 8), 0.98 - 0.018 * f32(row), at);
            }
        }
    }
    return vec4(colour, 1.0);
}

@group(0) @binding(0) var made: texture_2d<f32>;

@fragment
fn large(@builtin(position) place: vec4<f32>) -> @location(0) vec4<f32> {
    // (Each of its pixels as many of the window's, and none of them mixed.)
    let size = textureDimensions(made);
    let by = max(1.0, look_scale.x);
    let at = min(vec2<u32>(place.xy / by), size - 1u);
    return textureLoad(made, at, 0);
}

@group(0) @binding(1) var<uniform> look_scale: vec4<f32>;
