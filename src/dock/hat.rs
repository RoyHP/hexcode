//! A Santa hat on the app's icon, drawn over the icon itself at whatever
//! size it is: smooth, in the manner of the icon, not in pixels like the
//! pet's. A red hat with a white fur brim, its tip flopped over with a
//! bobble on it, sat tilted on the top-left corner of the icon's plate
//! and casting a soft shadow on it.
//!
//! Everything is worked out from the icon given and nothing else. The hat
//! is drawn as if the icon were 1024 pixels square, and made larger or
//! smaller with it.

/// A picture: its size, and its RGBA (not premultiplied, as a PNG has it).
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub(super) type Point = (f32, f32);

impl Picture {
    /// Its pixels premultiplied, from 0 to 1.
    pub(super) fn premultiplied(&self) -> Vec<[f32; 4]> {
        (self.rgba.as_chunks::<4>().0.iter())
            .map(|&[r, g, b, a]| {
                let alpha = f32::from(a) / 255.0;
                let part = |value: u8| f32::from(value) / 255.0 * alpha;
                [part(r), part(g), part(b), alpha]
            })
            .collect()
    }

    /// A picture of such pixels.
    pub(super) fn of(width: u32, height: u32, pixels: &[[f32; 4]]) -> Self {
        let rgba = pixels
            .iter()
            .flat_map(|pixel| {
                let alpha = pixel[3];
                let colour = |at: usize| {
                    let value = if alpha > 0.0 { pixel[at] / alpha } else { 0.0 };
                    (value.clamp(0.0, 1.0) * 255.0).round() as u8
                };
                [
                    colour(0),
                    colour(1),
                    colour(2),
                    (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
                ]
            })
            .collect();
        Self {
            width,
            height,
            rgba,
        }
    }
}

/// Where the hat sits on an icon 1024 pixels square: the middle of its
/// brim, how far it is turned (against the clock: it leans out over the
/// corner), and how large it is.
const BRIM_AT: Point = (270.0, 258.0);
const TURN: f32 = -0.36;
const SIZE: f32 = 0.8;
/// The shadow it casts on the plate: how far down and to the right, how
/// soft, and how dark.
const SHADOW_BY: Point = (10.0, 16.0);
const SHADOW_SOFT: f32 = 16.0;
const SHADOW: f32 = 0.42;

/// The hat's colours: the red lit and in shade, the fur, and the fur in
/// shade.
const RED: [f32; 3] = [0.89, 0.19, 0.21];
const RED_SHADE: [f32; 3] = [0.56, 0.08, 0.12];
const FUR: [f32; 3] = [0.97, 0.96, 0.94];
const FUR_SHADE: [f32; 3] = [0.76, 0.79, 0.85];

/// How many rows each row of pixels is cut into to find how much of a
/// pixel a shape covers.
const ROWS: usize = 5;

/// How much of each pixel of a part of the picture a shape covers, from
/// 0 to 1.
pub(super) struct Mask {
    left: i32,
    top: i32,
    width: usize,
    height: usize,
    cover: Vec<f32>,
}

impl Mask {
    /// One for the part of a picture so large that an outline is in, and no
    /// more.
    pub(super) fn about(outline: &[Point], width: u32, height: u32) -> Self {
        let least = |of: fn(&Point) -> f32| outline.iter().map(of).fold(f32::MAX, f32::min);
        let most = |of: fn(&Point) -> f32| outline.iter().map(of).fold(f32::MIN, f32::max);
        let within = |at: f32, size: u32| at.clamp(0.0, size as f32) as i32;
        let (left, top) = (
            within(least(|p| p.0), width),
            within(least(|p| p.1), height),
        );
        let right = within(most(|p| p.0).ceil(), width);
        let foot = within(most(|p| p.1).ceil(), height);
        let (width, height) = ((right - left).max(0) as usize, (foot - top).max(0) as usize);
        Self {
            left,
            top,
            width,
            height,
            cover: vec![0.0; width * height],
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.cover.is_empty()
    }

    /// Each pixel of the picture it covers at all, and how much of it.
    pub(super) fn each(&self, mut then: impl FnMut(usize, usize, f32)) {
        for (at, cover) in self.cover.iter().enumerate().filter(|(_, c)| **c > 0.0) {
            let (x, y) = (at % self.width, at / self.width);
            then(x + self.left as usize, y + self.top as usize, *cover);
        }
    }

    pub(super) fn new(width: u32, height: u32) -> Self {
        Self {
            left: 0,
            top: 0,
            width: width as usize,
            height: height as usize,
            cover: vec![0.0; (width * height) as usize],
        }
    }

    fn at(&self, x: usize, y: usize) -> f32 {
        self.cover[y * self.width + x]
    }

    /// Add a shape (an outline of points, closed), where it covers more
    /// than what is there.
    pub(super) fn add(&mut self, outline: &[Point]) {
        let (mut top, mut bottom) = (f32::MAX, f32::MIN);
        for (_, y) in outline {
            top = top.min(*y);
            bottom = bottom.max(*y);
        }
        let first = (top.floor() as i32).max(self.top);
        let last = (bottom.ceil() as i32).min(self.top + self.height as i32);
        let mut row = vec![0.0f32; self.width];
        let mut crossings = Vec::new();
        for y in first..last {
            row.iter_mut().for_each(|cover| *cover = 0.0);
            for part in 0..ROWS {
                let at = y as f32 + (part as f32 + 0.5) / ROWS as f32;
                crossings.clear();
                for (index, a) in outline.iter().enumerate() {
                    let b = outline[(index + 1) % outline.len()];
                    if (a.1 <= at) != (b.1 <= at) {
                        crossings.push(a.0 + (at - a.1) * (b.0 - a.0) / (b.1 - a.1));
                    }
                }
                crossings.sort_by(f32::total_cmp);
                for [enter, leave] in crossings.as_chunks::<2>().0 {
                    let from = (enter - self.left as f32).max(0.0);
                    let to = (leave - self.left as f32).min(self.width as f32);
                    let mut x = from.floor() as usize;
                    while (x as f32) < to {
                        let inside = (to.min(x as f32 + 1.0) - from.max(x as f32)).max(0.0);
                        row[x] += inside / ROWS as f32;
                        x += 1;
                    }
                }
            }
            let line = (y - self.top) as usize * self.width;
            for (x, cover) in row.iter().enumerate() {
                let here = &mut self.cover[line + x];
                *here = here.max(cover.min(1.0));
            }
        }
    }

    /// Cover, as well, all that another mask covers.
    fn union(&mut self, other: &Mask) {
        for (here, there) in self.cover.iter_mut().zip(&other.cover) {
            *here = here.max(*there);
        }
    }

    /// The mask blurred, `soft` pixels or so each way: three passes of
    /// an average across and three down, which come close to a gaussian.
    pub(super) fn blurred(&self, soft: f32) -> Mask {
        let reach = (soft / 1.7).round().max(1.0) as usize;
        let mut cover = self.cover.clone();
        let (width, height) = (self.width, self.height);
        let pass = |cover: &mut Vec<f32>, across: bool| {
            let (lines, long) = if across {
                (height, width)
            } else {
                (width, height)
            };
            let index = |line: usize, at: usize| {
                if across {
                    line * width + at
                } else {
                    at * width + line
                }
            };
            let mut line_of = vec![0.0f32; long];
            for line in 0..lines {
                for (at, value) in line_of.iter_mut().enumerate() {
                    *value = cover[index(line, at)];
                }
                let mut sum = 0.0;
                let span = (2 * reach + 1) as f32;
                // A running sum over the window, nothing beyond the edges.
                sum += line_of.iter().take(reach).sum::<f32>();
                for at in 0..long {
                    if at + reach < long {
                        sum += line_of[at + reach];
                    }
                    if at > reach {
                        sum -= line_of[at - reach - 1];
                    }
                    cover[index(line, at)] = sum / span;
                }
            }
        };
        for _ in 0..3 {
            pass(&mut cover, true);
            pass(&mut cover, false);
        }
        Mask { cover, ..*self }
    }
}

/// The points of a curve from `a` to `d` drawn towards `b` and `c`, not
/// counting `a`.
pub(super) fn curve(
    a: Point,
    b: Point,
    c: Point,
    d: Point,
    steps: usize,
) -> impl Iterator<Item = Point> {
    (1..=steps).map(move |step| {
        let t = step as f32 / steps as f32;
        let u = 1.0 - t;
        let mix = |p: f32, q: f32, r: f32, s: f32| {
            u * u * u * p + 3.0 * u * u * t * q + 3.0 * u * t * t * r + t * t * t * s
        };
        (mix(a.0, b.0, c.0, d.0), mix(a.1, b.1, c.1, d.1))
    })
}

fn circle(center: Point, radius: f32) -> Vec<Point> {
    let steps = 96;
    (0..steps)
        .map(|step| {
            let angle = std::f32::consts::TAU * step as f32 / steps as f32;
            (
                center.0 + radius * angle.cos(),
                center.1 + radius * angle.sin(),
            )
        })
        .collect()
}

/// The hat's parts, in its own space: its brim's middle at the origin, up
/// being less, as if on an icon 1024 pixels square. The red of it first,
/// from the brim up to the top and over to the tip, and back.
fn red() -> Vec<Point> {
    let base_left = (-170.0, -6.0);
    let top = (-6.0, -286.0);
    let tip = (236.0, -172.0);
    let under = (196.0, -160.0);
    let fold = (104.0, -206.0);
    let base_right = (168.0, -6.0);
    let mut outline = vec![base_left];
    outline.extend(curve(base_left, (-150.0, -150.0), (-92.0, -290.0), top, 40));
    outline.extend(curve(top, (84.0, -306.0), (210.0, -262.0), tip, 40));
    outline.extend(curve(tip, (226.0, -160.0), (210.0, -156.0), under, 8));
    outline.extend(curve(under, (166.0, -188.0), (130.0, -214.0), fold, 20));
    outline.extend(curve(fold, (124.0, -140.0), (162.0, -70.0), base_right, 30));
    outline
}

/// Where the brim runs: its middle line bows down a little at the ends,
/// as round a head.
fn brim_line(x: f32) -> f32 {
    0.0005 * x * x
}

const BRIM_HALF: f32 = 196.0;
const BRIM_THICK: f32 = 46.0;
const BOBBLE: (Point, f32) = ((228.0, -164.0), 50.0);

/// The brim, and the tufts that make its edges and the bobble's soft.
fn brim() -> Vec<Vec<Point>> {
    let mut shapes = Vec::new();
    let steps = 60;
    let mut band = Vec::new();
    for step in 0..=steps {
        let x = -BRIM_HALF + 2.0 * BRIM_HALF * step as f32 / steps as f32;
        band.push((x, brim_line(x) - BRIM_THICK));
    }
    for step in 0..=steps {
        let x = BRIM_HALF - 2.0 * BRIM_HALF * step as f32 / steps as f32;
        band.push((x, brim_line(x) + BRIM_THICK));
    }
    shapes.push(band);
    // Round ends, and tufts along the top and the bottom, every other one
    // a little further out.
    for end in [-BRIM_HALF, BRIM_HALF] {
        shapes.push(circle((end, brim_line(end)), BRIM_THICK));
    }
    let tufts = 17;
    for tuft in 0..=tufts {
        let x = -BRIM_HALF + 2.0 * BRIM_HALF * tuft as f32 / tufts as f32;
        let out = if tuft % 2 == 0 { 4.0 } else { 1.0 };
        for side in [-1.0, 1.0] {
            let y = brim_line(x) + side * (BRIM_THICK - 12.0 + out);
            shapes.push(circle((x, y), 13.0));
        }
    }
    shapes
}

fn bobble() -> Vec<Vec<Point>> {
    let ((x, y), radius) = BOBBLE;
    let mut shapes = vec![circle((x, y), radius - 6.0)];
    let tufts = 14;
    for tuft in 0..tufts {
        let angle = std::f32::consts::TAU * tuft as f32 / tufts as f32;
        let out = if tuft % 2 == 0 {
            radius - 12.0
        } else {
            radius - 15.0
        };
        shapes.push(circle((x + out * angle.cos(), y + out * angle.sin()), 12.0));
    }
    shapes
}

/// From the hat's own space to the picture's, at `scale` (the icon's
/// size against 1024), and back.
struct Place {
    scale: f32,
}

impl Place {
    fn there(&self, (x, y): Point) -> Point {
        let (sin, cos) = TURN.sin_cos();
        let (x, y) = (x * SIZE, y * SIZE);
        (
            (BRIM_AT.0 + x * cos - y * sin) * self.scale,
            (BRIM_AT.1 + x * sin + y * cos) * self.scale,
        )
    }

    fn back(&self, (x, y): Point) -> Point {
        let (sin, cos) = TURN.sin_cos();
        let (x, y) = (x / self.scale - BRIM_AT.0, y / self.scale - BRIM_AT.1);
        ((x * cos + y * sin) / SIZE, (-x * sin + y * cos) / SIZE)
    }

    fn all(&self, outline: &[Point]) -> Vec<Point> {
        outline.iter().map(|point| self.there(*point)).collect()
    }
}

pub(super) fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|at| a[at] + (b[at] - a[at]) * t)
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The colour of the hat at a point in its own space, for the red, the
/// brim and the bobble.
fn red_at((x, y): Point) -> [f32; 3] {
    // Lit from the upper left: darker to the right, under the fold, and
    // just over the brim, which it goes in under.
    let across = smooth(-170.0, 230.0, x + 0.35 * y);
    let folded = smooth(-150.0, -230.0, y) * smooth(80.0, 200.0, x) * 0.35;
    let tucked = smooth(-70.0, -20.0, y) * 0.35;
    mix(RED, RED_SHADE, (across * 0.85 + folded + tucked).min(1.0))
}

fn brim_at((x, y): Point) -> [f32; 3] {
    let down = smooth(-BRIM_THICK, BRIM_THICK + 10.0, y - brim_line(x));
    let side = smooth(80.0, BRIM_HALF + 40.0, x) * 0.3;
    mix(FUR, FUR_SHADE, down * 0.8 + side)
}

fn bobble_at((x, y): Point) -> [f32; 3] {
    let ((cx, cy), radius) = BOBBLE;
    let (dx, dy) = ((x - cx) / radius, (y - cy) / radius);
    // Lit from the upper left.
    let away = ((dx + 0.35).powi(2) + (dy + 0.35).powi(2)).sqrt();
    mix(FUR, FUR_SHADE, smooth(0.35, 1.25, away))
}

/// The icon with the hat on: the same size, the hat and its shadow drawn
/// over it and the rest of it as it was.
pub fn wear(icon: &Picture) -> Picture {
    let (width, height) = (icon.width, icon.height);
    let place = Place {
        scale: width.min(height) as f32 / 1024.0,
    };
    let mask = |shapes: &[Vec<Point>]| {
        let mut mask = Mask::new(width, height);
        for shape in shapes {
            mask.add(&place.all(shape));
        }
        mask
    };
    let red = mask(&[red()]);
    let brim = mask(&brim());
    let bobble = mask(&bobble());
    let mut whole = mask(&[]);
    for part in [&red, &brim, &bobble] {
        whole.union(part);
    }
    let shadow = whole.blurred(SHADOW_SOFT * place.scale);
    let by = (
        (SHADOW_BY.0 * place.scale).round() as isize,
        (SHADOW_BY.1 * place.scale).round() as isize,
    );

    // Worked out premultiplied, from 0 to 1.
    let mut pixels = icon.premultiplied();
    let over = |pixel: &mut [f32; 4], colour: [f32; 3], cover: f32| {
        for (value, colour) in pixel.iter_mut().zip(colour) {
            *value = colour * cover + *value * (1.0 - cover);
        }
        pixel[3] = cover + pixel[3] * (1.0 - cover);
    };
    for y in 0..height as usize {
        for x in 0..width as usize {
            let index = y * width as usize + x;
            let pixel = &mut pixels[index];
            // The shadow falls on the plate, and only as much as there is
            // of the plate there.
            let (sx, sy) = (x as isize - by.0, y as isize - by.1);
            if sx >= 0 && sy >= 0 && (sx as usize) < shadow.width && (sy as usize) < shadow.height {
                let dark = shadow.at(sx as usize, sy as usize) * SHADOW * pixel[3];
                for value in &mut pixel[..3] {
                    *value *= 1.0 - dark;
                }
            }
            let (red, brim, bobble) = (red.at(x, y), brim.at(x, y), bobble.at(x, y));
            if red + brim + bobble == 0.0 {
                continue;
            }
            let here = place.back((x as f32 + 0.5, y as f32 + 0.5));
            if red > 0.0 {
                over(pixel, red_at(here), red);
            }
            if bobble > 0.0 {
                over(pixel, bobble_at(here), bobble);
            }
            if brim > 0.0 {
                over(pixel, brim_at(here), brim);
            }
        }
    }
    Picture::of(width, height, &pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for the icon: a dark plate, rounded, with a margin
    /// round it that is see-through.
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

    #[test]
    fn a_shape_covers_what_it_should_and_its_edges_in_part() {
        let mut mask = Mask::new(20, 20);
        mask.add(&[(2.0, 2.0), (12.0, 2.0), (12.0, 12.0), (2.0, 12.0)]);
        assert_eq!(mask.at(5, 5), 1.0);
        assert_eq!(mask.at(15, 5), 0.0);
        assert_eq!(mask.at(1, 5), 0.0);
        let mut half = Mask::new(20, 20);
        half.add(&[(2.5, 2.0), (12.0, 2.0), (12.0, 12.0), (2.5, 12.0)]);
        assert!((half.at(2, 5) - 0.5).abs() < 1e-5);
        // Blurred, it spreads and keeps about as much in all.
        let mut away = Mask::new(40, 40);
        away.add(&[(12.0, 12.0), (22.0, 12.0), (22.0, 22.0), (12.0, 22.0)]);
        let soft = away.blurred(3.0);
        assert!(soft.at(23, 17) > 0.0 && soft.at(17, 13) < 1.0);
        let (was, now): (f32, f32) = (away.cover.iter().sum(), soft.cover.iter().sum());
        assert!((was - now).abs() / was < 0.05, "{was} {now}");
    }

    #[test]
    fn the_hat_is_put_on_the_icon_at_its_size_and_leaves_most_of_it_as_it_was() {
        for size in [64, 128, 512] {
            let icon = plate(size);
            let worn = wear(&icon);
            assert_eq!((worn.width, worn.height), (size, size));
            assert_eq!(worn.rgba.len(), icon.rgba.len());
            assert_ne!(worn, icon);
            let pixels = (size * size) as usize;
            let same = worn
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .zip(icon.rgba.as_chunks::<4>().0)
                .filter(|(a, b)| a == b)
                .count();
            // Some of it is under the hat or its shadow, but most is not.
            assert!(same > pixels * 7 / 10, "{size}: {same} of {pixels}");
            assert!(same < pixels * 97 / 100, "{size}: {same} of {pixels}");
            // The hat is red and white, at the top left; the bottom right
            // quarter is untouched.
            let at = |x: u32, y: u32| {
                let index = ((y * size + x) * 4) as usize;
                &worn.rgba[index..index + 4]
            };
            let reds = (0..size / 2)
                .flat_map(|y| (0..size / 2).map(move |x| (x, y)))
                .filter(|(x, y)| {
                    let p = at(*x, *y);
                    p[0] > 150 && p[1] < 90 && p[3] == 255
                })
                .count();
            assert!(reds > pixels / 50, "{size}: {reds}");
            for y in size / 2..size {
                for x in size / 2..size {
                    let index = ((y * size + x) * 4) as usize;
                    assert_eq!(&worn.rgba[index..index + 4], &icon.rgba[index..index + 4]);
                }
            }
        }
    }

    #[test]
    fn the_hat_is_the_same_hat_at_every_size() {
        // Made smaller, the picture of a large icon is near enough the
        // picture of a small one: the hat is where it is for the size.
        let (large, small) = (wear(&plate(512)), wear(&plate(128)));
        let mut far = 0u64;
        for y in 0..128 {
            for x in 0..128 {
                let mut sum = [0u32; 4];
                for dy in 0..4 {
                    for dx in 0..4 {
                        let index = (((y * 4 + dy) * 512 + x * 4 + dx) * 4) as usize;
                        for (at, sum) in sum.iter_mut().enumerate() {
                            *sum += u32::from(large.rgba[index + at]);
                        }
                    }
                }
                let index = ((y * 128 + x) * 4) as usize;
                far += (0..4)
                    .map(|at| (sum[at] / 16).abs_diff(u32::from(small.rgba[index + at])) as u64)
                    .sum::<u64>();
            }
        }
        let per_pixel = far as f64 / (128.0 * 128.0);
        assert!(per_pixel < 6.0, "{per_pixel}");
    }
}
