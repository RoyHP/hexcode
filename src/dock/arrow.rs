//! Cupid's arrow through the app's icon, for Valentine's: in at the lower
//! left, where its feathers are left outside, and out at the upper right,
//! where its head is a heart. What is between is behind the plate. As the
//! winter's hat, it is smooth, in the manner of the icon, worked out from the
//! icon given and nothing else, and drawn as if that were 1024 pixels
//! square; and it covers neither the prompt nor its cursor.

use super::hat::{Mask, Picture, Point, curve, mix};

/// The middle of the arrow, how far it is turned (against the clock), and
/// how far it goes from its middle to either end.
const MIDDLE: Point = (500.0, 520.0);
const TURN: f32 = -0.62;
const LONG: f32 = 486.0;
/// How far from the middle it goes in, and comes out.
const IN: f32 = -318.0;
const OUT: f32 = 300.0;
/// Half how thick the shaft is.
const THICK: f32 = 17.0;
/// How large its head is.
const HEAD: f32 = 1.3;
/// The shadow it casts on the plate: how far down and to the right, how
/// soft, and how dark.
const SHADOW_BY: Point = (8.0, 14.0);
const SHADOW_SOFT: f32 = 14.0;
const SHADOW: f32 = 0.45;
/// How dark the holes are that it goes through.
const HOLE: f32 = 0.92;

const RED: [f32; 3] = rgb(0xe4, 0x35, 0x48);
const RED_LOW: [f32; 3] = rgb(0xc4, 0x22, 0x3c);
const RED_DEEP: [f32; 3] = rgb(0x9a, 0x16, 0x30);
const RED_LIT: [f32; 3] = rgb(0xff, 0x7d, 0x86);
const WOOD: [f32; 3] = rgb(0xe8, 0xb4, 0x62);
const WOOD_LIT: [f32; 3] = rgb(0xff, 0xdc, 0x9a);
const WOOD_SHADE: [f32; 3] = rgb(0xa8, 0x6c, 0x2c);
const DARK: [f32; 3] = rgb(0x05, 0x04, 0x0c);

const fn rgb(r: u8, g: u8, b: u8) -> [f32; 3] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
}

/// One shape of it, on an icon 1024 pixels square: its outline, its colour
/// at the top and at the foot, and from which row to which that changes.
struct Part {
    outline: Vec<Point>,
    colours: [[f32; 3]; 2],
    rows: (f32, f32),
}

impl Part {
    fn plain(outline: Vec<Point>, colour: [f32; 3]) -> Self {
        Self {
            outline,
            colours: [colour; 2],
            rows: (0.0, 1.0),
        }
    }

    fn colour(&self, y: f32) -> [f32; 3] {
        let (from, to) = self.rows;
        mix(self.colours[0], self.colours[1], (y - from) / (to - from))
    }
}

/// Points about a middle, turned and made larger.
fn placed(points: impl IntoIterator<Item = Point>, at: Point, turn: f32, size: f32) -> Vec<Point> {
    let (sin, cos) = turn.sin_cos();
    points
        .into_iter()
        .map(|(x, y)| {
            (
                at.0 + (x * cos - y * sin) * size,
                at.1 + (x * sin + y * cos) * size,
            )
        })
        .collect()
}

/// Points along the arrow, from its middle on, and across it.
fn along(points: impl IntoIterator<Item = Point>) -> Vec<Point> {
    placed(points, MIDDLE, TURN, 1.0)
}

/// A heart about its middle, its point below.
fn heart() -> Vec<Point> {
    let top = (0.0, -28.0);
    let foot = (0.0, 86.0);
    let mut outline = vec![top];
    outline.extend(curve(
        top,
        (-14.0, -70.0),
        (-78.0, -72.0),
        (-84.0, -20.0),
        40,
    ));
    outline.extend(curve(
        (-84.0, -20.0),
        (-88.0, 24.0),
        (-30.0, 52.0),
        foot,
        40,
    ));
    outline.extend(curve(foot, (30.0, 52.0), (88.0, 24.0), (84.0, -20.0), 40));
    outline.extend(curve((84.0, -20.0), (78.0, -72.0), (14.0, -70.0), top, 40));
    outline
}

/// The holes in the plate where it goes in and comes out.
fn holes() -> [Vec<Point>; 2] {
    [IN, OUT].map(|at| {
        let round = (0..40).map(|step| {
            let angle = std::f32::consts::TAU * step as f32 / 40.0;
            (at + THICK * angle.cos(), 36.0 * angle.sin())
        });
        along(round)
    })
}

/// The arrow, as much of it as is outside the plate, from the back to the
/// front.
fn arrow() -> Vec<Part> {
    let mut parts = Vec::new();
    // The shaft, lit from above.
    for (from, to) in [(-LONG, IN), (OUT, LONG - 40.0)] {
        for (top, foot, colour) in [
            (-THICK, THICK, WOOD_SHADE),
            (-THICK, 5.0, WOOD),
            (-13.0, -5.0, WOOD_LIT),
        ] {
            let corners = [(from, top), (to, top), (to, foot), (from, foot)];
            parts.push(Part::plain(along(corners), colour));
        }
    }
    // Three feathers to either side, the middle ones a shade darker.
    for feather in 0..3 {
        let x = -LONG + 6.0 + feather as f32 * 52.0;
        let shade = if feather % 2 == 0 { 1.0 } else { 0.86 };
        for (side, colour) in [(-1.0, RED_LIT), (1.0, RED)] {
            let corners = [
                (x + 62.0, side * 12.0),
                (x + 26.0, side * 86.0),
                (x - 30.0, side * 86.0),
                (x + 6.0, side * 12.0),
            ];
            parts.push(Part::plain(along(corners), colour.map(|part| part * shade)));
        }
    }
    // The head: a heart, its point first; its edge is lit.
    let (sin, cos) = TURN.sin_cos();
    let at = (MIDDLE.0 + (LONG - 6.0) * cos, MIDDLE.1 + (LONG - 6.0) * sin);
    let turn = TURN - std::f32::consts::FRAC_PI_2;
    let inner = heart().into_iter().map(|(x, y)| (x * 0.94, y * 0.94 + 1.0));
    let row = |down: f32| at.1 + down * HEAD;
    parts.push(Part {
        outline: placed(heart(), at, turn, HEAD),
        colours: [RED_LIT, RED_DEEP],
        rows: (row(-95.0), row(80.0)),
    });
    parts.push(Part {
        outline: placed(inner, at, turn, HEAD),
        colours: [RED, RED_LOW],
        rows: (row(-60.0), row(80.0)),
    });
    parts
}

/// The icon with the arrow through it: the same size, the arrow, its
/// shadow and the two holes drawn over it and the rest of it as it was.
pub fn wear(icon: &Picture) -> Picture {
    let (width, height) = (icon.width, icon.height);
    let scale = width.min(height) as f32 / 1024.0;
    let mask = |outline: &[Point]| {
        let there: Vec<Point> = outline
            .iter()
            .map(|(x, y)| (x * scale, y * scale))
            .collect();
        let mut mask = Mask::about(&there, width, height);
        mask.add(&there);
        mask
    };
    let parts = arrow();
    let masks: Vec<Mask> = parts.iter().map(|part| mask(&part.outline)).collect();
    let mut whole = Mask::new(width, height);
    for (part, mask) in parts.iter().zip(&masks) {
        if !mask.is_empty() {
            let outline = part.outline.iter().map(|(x, y)| (x * scale, y * scale));
            whole.add(&outline.collect::<Vec<_>>());
        }
    }
    let shadow = whole.blurred(SHADOW_SOFT * scale);
    let by = (
        (SHADOW_BY.0 * scale).round() as isize,
        (SHADOW_BY.1 * scale).round() as isize,
    );

    // Worked out premultiplied, from 0 to 1.
    let mut pixels = icon.premultiplied();
    let over = |pixel: &mut [f32; 4], colour: [f32; 3], cover: f32| {
        for (value, colour) in pixel.iter_mut().zip(colour) {
            *value = colour * cover + *value * (1.0 - cover);
        }
        pixel[3] = cover + pixel[3] * (1.0 - cover);
    };
    let wide = width as usize;
    // (A hole is only in the plate.)
    for hole in holes() {
        mask(&hole).each(|x, y, cover| {
            let pixel = &mut pixels[y * wide + x];
            let there = pixel[3];
            over(pixel, DARK, cover * HOLE * there);
        });
    }
    let plate: Vec<f32> = icon.premultiplied().iter().map(|pixel| pixel[3]).collect();
    shadow.each(|x, y, dark| {
        let (x, y) = (x as isize + by.0, y as isize + by.1);
        if (0..width as isize).contains(&x) && (0..height as isize).contains(&y) {
            let at = y as usize * wide + x as usize;
            let dark = dark * SHADOW * plate[at];
            for value in &mut pixels[at][..3] {
                *value *= 1.0 - dark;
            }
        }
    });
    for (part, mask) in parts.iter().zip(&masks) {
        mask.each(|x, y, cover| {
            let colour = part.colour((y as f32 + 0.5) / scale);
            over(&mut pixels[y * wide + x], colour, cover);
        });
    }
    Picture::of(width, height, &pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for the icon: a dark plate with a margin round it that
    /// is see-through.
    fn plate(size: u32) -> Picture {
        let scale = size as f32 / 1024.0;
        let mut rgba = Vec::new();
        for y in 0..size {
            for x in 0..size {
                let (px, py) = (x as f32 / scale, y as f32 / scale);
                let inside = (100.0..924.0).contains(&px) && (100.0..924.0).contains(&py);
                rgba.extend(if inside {
                    [24, 26, 33, 255]
                } else {
                    [0, 0, 0, 0]
                });
            }
        }
        Picture {
            width: size,
            height: size,
            rgba,
        }
    }

    fn at(picture: &Picture, x: f32, y: f32) -> [u8; 4] {
        let scale = picture.width as f32 / 1024.0;
        let (x, y) = ((x * scale) as usize, (y * scale) as usize);
        let at = (y * picture.width as usize + x) * 4;
        picture.rgba[at..at + 4].try_into().unwrap()
    }

    fn red([r, g, b, a]: [u8; 4]) -> bool {
        a > 200 && r > 140 && r > 2 * g && r > 2 * b
    }

    #[test]
    fn it_goes_in_at_the_lower_left_and_comes_out_at_the_upper_right() {
        for size in [1024, 512, 256] {
            let worn = wear(&plate(size));
            assert_eq!((worn.width, worn.height), (size, size));
            // The heart at the upper right, the feathers at the lower
            // left, some of each beyond the plate.
            let head = (500.0 + 480.0 * TURN.cos(), 520.0 + 480.0 * TURN.sin());
            assert!(red(at(&worn, head.0, head.1)), "{size}");
            let feather = along([(-430.0, 50.0)])[0];
            assert!(red(at(&worn, feather.0, feather.1)), "{size}");
            assert!(red(at(&worn, 940.0, 212.0)), "{size}");
            // Between, the plate is as it was.
            for along_it in [-200.0, 0.0, 180.0] {
                let (x, y) = along([(along_it, 0.0)])[0];
                assert_eq!(at(&worn, x, y), [24, 26, 33, 255], "{size}");
            }
        }
    }

    #[test]
    fn all_of_it_is_in_the_picture_and_the_corners_are_as_they_were() {
        for part in arrow() {
            for (x, y) in part.outline {
                assert!((2.0..1022.0).contains(&x) && (2.0..1022.0).contains(&y));
            }
        }
        let worn = wear(&plate(256));
        for (x, y) in [(5.0, 5.0), (1015.0, 1015.0), (5.0, 1015.0), (1015.0, 5.0)] {
            assert_eq!(at(&worn, x, y), [0; 4]);
        }
        assert_eq!(at(&worn, 150.0, 150.0), [24, 26, 33, 255]);
    }

    #[test]
    fn it_covers_neither_the_prompt_nor_the_cursor() {
        // Where they are on the icon (packaging/icon.svg).
        let kept = [(339.0, 347.0, 549.0, 677.0), (578.0, 620.0, 706.0, 677.0)];
        let before = plate(1024);
        let worn = wear(&before);
        for (left, top, right, foot) in kept {
            let (mut x, mut y) = (left, top);
            while y < foot {
                assert_eq!(at(&worn, x, y), at(&before, x, y), "{x},{y}");
                x += 3.0;
                if x >= right {
                    (x, y) = (left, y + 3.0);
                }
            }
        }
    }
}
