//! The string lights' pictures: one span of wire between two fixing
//! points, with its bulbs hanging from it, each as bright as it is asked
//! to be, from out to fully lit with a glow around it. The bulbs are
//! drawn as rows of characters in the manner of the sleigh's; the wire,
//! which sags, is worked out.
//!
//! Every span is drawn alike: there are as many bulbs on one as there are
//! colours, so the colours come round in the same places on each. Only
//! how bright each of its five bulbs is makes one span's picture another
//! span's.

/// How many art pixels apart the fixing points are, and how high a span's
/// picture is: room for the wire's sag, the lowest bulb and its glow.
pub const SPAN: usize = 60;
pub const HEIGHT: usize = 14;
/// The row the wire is fixed at, and how far it sags in the middle.
const FIXED: f32 = 1.0;
const SAG: f32 = 5.0;
/// Where the bulbs hang along a span, in art pixels from its first fixing
/// point: one of each colour, the same distance apart all along the
/// strand.
pub const BULBS: [usize; COLOURS] = [6, 18, 30, 42, 54];
/// The bulbs' colours, in the order they come along the strand: a warm
/// red, green, gold, blue and a soft pink, the reds and golds of the
/// sleigh's own.
pub const COLOURS: usize = 5;
const GLASS: [[u8; 3]; COLOURS] = [
    [0xe2, 0x4a, 0x48],
    [0x5f, 0xd1, 0x8a],
    [0xf3, 0xcb, 0x6b],
    [0x6a, 0xa6, 0xf8],
    [0xee, 0x86, 0xa8],
];

/// The wire, the fixing points and the bulbs' caps: dark, and only just
/// lighter than what is behind them.
const WIRE: [u8; 4] = [0x3a, 0x42, 0x3e, 0xff];
const NAIL: [u8; 4] = [0x66, 0x6c, 0x74, 0xff];
const CAP: [u8; 4] = [0x55, 0x5c, 0x58, 0xff];
const CAP_LIGHT: [u8; 4] = [0x7a, 0x80, 0x7c, 0xff];
/// How much of its colour an unlit bulb's glass keeps, over the dark.
const UNLIT: f32 = 0.34;
const DARK: [u8; 3] = [0x0b, 0x0c, 0x10];

/// A bulb as it hangs from the wire, its stem on the row under the wire,
/// with the glow it has when it is lit: from the third column left of
/// its stem to the third right. `c` is the cap (`C` lit by the bulb's own
/// light), `g` the glass, `L` its shine when lit, `o` the glow and `q`
/// the edge of the glow.
const BULB: [&str; 7] = [
    "..c..",   //
    "qocCcoq", //
    "qoLggoq", //
    "qogggoq", //
    "qoogooq", //
    ".qoooq.", //
    "..qqq..", //
];
/// How bright a bulb is at each of its levels: out, and four steps lit.
pub const BRIGHTNESS: [f32; 5] = [0.0, 0.42, 0.62, 0.82, 1.0];
/// How strong the glow is at its middle and at its edge, fully lit.
const GLOW: (f32, f32) = (0.26, 0.1);

/// The row the wire is on at a column of a span (from 0 to `SPAN`).
pub fn wire(column: usize) -> usize {
    let along = column as f32 / SPAN as f32;
    (FIXED + SAG * 4.0 * along * (1.0 - along)).round() as usize
}

/// The row a bulb's stem is on, at the column it hangs from.
pub fn stem(column: usize) -> usize {
    wire(column) + 1
}

/// A colour with so much of it seen over the dark.
fn faded(colour: [u8; 3], kept: f32) -> [u8; 4] {
    let mix =
        |at: usize| f32::from(DARK[at]) + (f32::from(colour[at]) - f32::from(DARK[at])) * kept;
    [mix(0) as u8, mix(1) as u8, mix(2) as u8, 0xff]
}

/// A picture of art pixels, each `pixel` screen pixels square.
struct Canvas {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

impl Canvas {
    fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            rgba: vec![0; width * height * 4],
        }
    }

    fn put(&mut self, x: usize, y: usize, colour: [u8; 4]) {
        if x < self.width && y < self.height {
            let at = (y * self.width + x) * 4;
            self.rgba[at..at + 4].copy_from_slice(&colour);
        }
    }

    fn empty(&self, x: usize, y: usize) -> bool {
        x < self.width && y < self.height && self.rgba[(y * self.width + x) * 4 + 3] == 0
    }

    /// The picture with each art pixel made `pixel` pixels square.
    fn enlarged(&self, pixel: u32) -> (u32, u32, Vec<u8>) {
        let pixel = pixel.max(1) as usize;
        let (width, height) = (self.width * pixel, self.height * pixel);
        let mut rgba = Vec::with_capacity(width * height * 4);
        for y in 0..height {
            for x in 0..width {
                let at = ((y / pixel) * self.width + x / pixel) * 4;
                rgba.extend_from_slice(&self.rgba[at..at + 4]);
            }
        }
        (width as u32, height as u32, rgba)
    }
}

/// One span as a picture, each art pixel `pixel` pixels square: the wire
/// from one fixing point to the next (both drawn, so that spans side by
/// side meet on one), and a bulb of each colour hanging from it, as bright
/// as `levels` says (0 out, up to 4). Returns its width, its height and
/// its RGBA.
pub fn span(pixel: u32, levels: [u8; COLOURS]) -> (u32, u32, Vec<u8>) {
    let mut canvas = Canvas::new(SPAN + 1, HEIGHT);
    // The wire, with no gap where it steps down a row.
    for column in 0..=SPAN {
        let (here, next) = (wire(column), wire((column + 1).min(SPAN)));
        for row in here.min(next)..=here.max(next) {
            // (A step is drawn in the column nearer the middle.)
            let at = if row == here { column } else { column + 1 };
            canvas.put(at, row, WIRE);
        }
    }
    for column in [0, SPAN] {
        canvas.put(column, 0, NAIL);
        canvas.put(column, 1, NAIL);
    }
    for (colour, column) in BULBS.iter().enumerate() {
        let glass = GLASS[colour];
        let bright = BRIGHTNESS[usize::from(levels[colour].min(4))];
        let lit = UNLIT + (1.0 - UNLIT) * bright;
        let shine = glass.map(|value| value.saturating_add(0x50));
        // The glow is the glass's colour, seen through: premultiplied, as
        // every picture here is drawn.
        let glow = |strength: f32| {
            let strength = strength * bright;
            let part = |at: usize| (f32::from(glass[at]) * strength) as u8;
            [part(0), part(1), part(2), (255.0 * strength) as u8]
        };
        for (row, line) in BULB.iter().enumerate() {
            // (The stem's row is narrower than the rest: it is in the
            // middle all the same.)
            let left = column - line.len() / 2;
            for (across, cell) in line.bytes().enumerate() {
                let (x, y) = (left + across, stem(*column) + row);
                let paint = match cell {
                    b'c' => CAP,
                    b'C' => CAP_LIGHT,
                    b'g' => faded(glass, lit),
                    b'L' if bright > 0.0 => faded(shine, lit),
                    b'L' => faded(glass, lit),
                    // The glow is behind the wire where it meets it.
                    b'o' | b'q' if bright > 0.0 && canvas.empty(x, y) => {
                        glow(if cell == b'o' { GLOW.0 } else { GLOW.1 })
                    }
                    _ => continue,
                };
                canvas.put(x, y, paint);
            }
        }
    }
    canvas.enlarged(pixel)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(picture: &(u32, u32, Vec<u8>), x: usize, y: usize) -> [u8; 4] {
        let at = (y * picture.0 as usize + x) * 4;
        picture.2[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn a_span_hangs_from_both_its_fixing_points_and_sags_between() {
        assert_eq!((wire(0), wire(SPAN)), (1, 1));
        assert_eq!(wire(SPAN / 2), 6);
        // Lower towards the middle, and the same from either end.
        for column in 0..SPAN / 2 {
            assert!(wire(column) <= wire(column + 1));
            assert_eq!(wire(column), wire(SPAN - column));
        }
        let picture = span(1, [0; COLOURS]);
        assert_eq!((picture.0, picture.1), (SPAN as u32 + 1, HEIGHT as u32));
        // The wire has no gaps: each column has some of it, and a column
        // follows on from the one before.
        for column in 0..=SPAN {
            assert!(
                (0..HEIGHT)
                    .any(|row| at(&picture, column, row) == WIRE
                        || at(&picture, column, row) == NAIL)
            );
        }
        // The fixing points are at both ends.
        assert_eq!(at(&picture, 0, 0), NAIL);
        assert_eq!(at(&picture, SPAN, 0), NAIL);
    }

    #[test]
    fn every_bulb_hangs_under_the_wire_and_its_glow_stays_in_the_picture() {
        let out = span(1, [0; COLOURS]);
        let lit = span(1, [4; COLOURS]);
        let light = |rgba: [u8; 4]| rgba[..3].iter().map(|v| u32::from(*v)).sum::<u32>();
        for (colour, column) in BULBS.iter().enumerate() {
            // Its cap is on the row under the wire, its glass under that.
            assert_eq!(at(&out, *column, stem(*column)), CAP);
            assert_eq!(
                at(&out, *column, stem(*column) + 2),
                faded(GLASS[colour], UNLIT)
            );
            // Lit, the glass is brighter, and it glows; out, it does not.
            assert!(
                light(at(&lit, *column, stem(*column) + 2))
                    > light(at(&out, *column, stem(*column) + 2))
            );
            assert!(at(&lit, column + 2, stem(*column) + 2)[3] > 0);
            assert_eq!(at(&out, column + 2, stem(*column) + 2)[3], 0);
            // All of its glow is in the picture.
            assert!(stem(*column) + BULB.len() <= HEIGHT, "{column}");
            assert!(*column >= 3 && column + 3 <= SPAN);
        }
        // Each level is brighter than the one before.
        let glass = |level: u8| {
            let picture = span(1, [level; COLOURS]);
            light(at(&picture, BULBS[0], stem(BULBS[0]) + 3))
        };
        for level in 0..4 {
            assert!(glass(level + 1) > glass(level), "{level}");
        }
        // The wire, the fixing points and the caps are the same however
        // bright the bulbs are.
        for column in 0..=SPAN {
            assert_eq!(
                at(&out, column, wire(column)),
                at(&lit, column, wire(column))
            );
        }
    }

    #[test]
    fn a_picture_is_its_art_pixels_made_larger() {
        let small = span(1, [4, 3, 2, 1, 0]);
        let large = span(3, [4, 3, 2, 1, 0]);
        assert_eq!((large.0, large.1), (small.0 * 3, small.1 * 3));
        for (x, y) in [(0, 0), (6, 3), (30, 8), (SPAN, 1)] {
            for (dx, dy) in [(0, 0), (2, 2), (1, 0)] {
                assert_eq!(at(&large, x * 3 + dx, y * 3 + dy), at(&small, x, y));
            }
        }
    }
}
