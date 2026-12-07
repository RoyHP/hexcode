//! A present that lies there is perfectly still, and among the windows it
//! is easy not to see. So it has two things about it that a parcel under
//! a tree might: a faint glow all round it in the colour of its ribbon,
//! and now and then a little wiggle, as if something inside had moved.
//!
//! The glow is part of its picture: a few of its pixels of soft light
//! about its edge, never strong, drawn behind it. It is there for as long
//! as the present lies there, and costs nothing, since the present is
//! drawn anyway. It is only where the present keeps clear of all else:
//! about it, as high as its box, and no higher. The picture stands on the
//! edge the present lies on, so none of it is below that edge either: on
//! a window's top it is all above the window, and no text is under it.
//!
//! The wiggle is every eight to fifteen seconds, the time to each worked
//! out from the present's own seed, as everything about a flight is from
//! the sleigh's: so the same present wiggles at the same moments however
//! often it is looked at. It lasts half a second: the present rocks to
//! one side and the other twice, its top a pixel over each way, the glow
//! brightens for the moment, and a little sparkle twinkles by the bow.
//! Only then are frames asked for: one at each beat of it, and none
//! between wiggles but a wake-up at the next one's start.
//!
//! It does not wiggle in the air, as it opens or as it fades, nor where it
//! cannot be seen; and not while somebody is typing in the session whose
//! window it lies on: a wiggle that comes within `HUSH` of a key typed
//! there is let go by, and not made up later.

use std::time::{Duration, Instant};

use super::super::chance;
use super::{HEIGHT, Present, Stage, WIDTH, art, colour, ribbon};

/// How long from one wiggle's start to the next, and from coming to rest
/// to the first, in seconds: somewhere between these, by chance.
pub const EVERY: (f64, f64) = (8.0, 15.0);
/// How long each beat of a wiggle is held: a frame is drawn at each.
pub const BEAT: Duration = Duration::from_millis(50);
/// The beats of a wiggle, one after another: how far the top of the
/// present leans (in its pixels, to the right), how bright its glow is
/// (`REST` is as it always is), and which picture of the sparkle is
/// shown (none, a speck, a small cross, a larger one). It rocks over and
/// back twice, the second time less, and settles.
const BEATS: [(i8, u8, u8); 10] = [
    (1, 2, 0),
    (1, 3, 1),
    (0, 4, 2),
    (-1, 4, 3),
    (-1, 4, 2),
    (0, 3, 1),
    (1, 3, 2),
    (0, 2, 1),
    (-1, 2, 0),
    (0, 2, 0),
];
/// How long a wiggle lasts: half a second.
pub const LASTS: Duration = Duration::from_millis(50 * BEATS.len() as u64);
/// How long after a key typed into its session a wiggle is let go by.
pub const HUSH: Duration = Duration::from_secs(2);
/// How strong the glow is next to the present at each of its levels,
/// from none (in the air) and as it always is at rest (`REST`), up to
/// the brightest moment of a wiggle. It is a light, not a frame round it:
/// even at its brightest the window's edge shows through.
const GLOWS: [f32; 5] = [0.0, 0.16, 0.19, 0.23, 0.27];
const REST: u8 = 1;
/// How much of what is behind the glow it covers, for its strength: it
/// is mostly light added to what is there.
const COVERS: f32 = 0.35;
/// How far the glow reaches, in the present's pixels: it fades to
/// nothing over that.
const REACH: f32 = 3.0;
/// The most wiggles looked through for the next: far more than one lies
/// for.
const LONGEST: usize = 200;

/// How a present lying there looks at a moment: how far its top leans,
/// how bright its glow is, and which picture of the sparkle is out. One
/// in the air has no glow at all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Pose {
    pub lean: i8,
    pub glow: u8,
    pub sparkle: u8,
}

impl Pose {
    /// One in the air, or opening: as it is drawn, plain.
    pub const BARE: Pose = Pose {
        lean: 0,
        glow: 0,
        sparkle: 0,
    };
    /// One lying still: with its glow.
    pub const STILL: Pose = Pose {
        lean: 0,
        glow: REST,
        sparkle: 0,
    };

    /// So far through a wiggle, from 0 to 1.
    pub fn at(part: f32) -> Pose {
        let beat = (part.clamp(0.0, 1.0) * BEATS.len() as f32) as usize;
        BEATS
            .get(beat)
            .map_or(Pose::STILL, |&(lean, glow, sparkle)| Pose {
                lean,
                glow,
                sparkle,
            })
    }
}

/// What a present keeps of its wiggles: its seed, and for tests one set
/// going now, and the last key typed where it lies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Wiggle {
    seed: u64,
    /// For tests: a wiggle set going then and, for a still, how far
    /// through it it is kept.
    forced: Option<(Instant, Option<f32>)>,
    /// When a key was last typed into the session whose window it lies
    /// on, if it lies on one and one has been.
    typed: Option<Instant>,
    /// For tests of all else a present does: it never wiggles of itself.
    calm: bool,
}

/// How long before the wiggle numbered `nth` (from 0) the one before it
/// started, or, for the first, the present came to rest.
pub fn gap(seed: u64, nth: usize) -> Duration {
    let share = chance(seed, nth as i64, 0x3195);
    Duration::from_secs_f64(EVERY.0 + (EVERY.1 - EVERY.0) * share)
}

/// When the wiggles of a present that came to rest at `since` start, one
/// after another.
fn starts(seed: u64, since: Instant) -> impl Iterator<Item = Instant> {
    (0..LONGEST).scan(since, move |at, nth| {
        *at += gap(seed, nth);
        Some(*at)
    })
}

impl Wiggle {
    /// The wiggles of the present given `serial`, let go or put there when
    /// the clock on the wall said `wall`.
    pub(super) fn new(serial: u64, wall: f64) -> Wiggle {
        Wiggle {
            seed: serial.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ wall.to_bits(),
            forced: None,
            typed: None,
            calm: false,
        }
    }

    /// The wiggle under way at `now` or the next to come, of one that came
    /// to rest at `since` and begins to fade at `fades`: when it starts.
    /// One that would not be over before the fade does not come, nor one
    /// within `HUSH` of a key typed where it lies.
    fn under_way_or_next(&self, since: Instant, now: Instant, fades: Instant) -> Option<Instant> {
        let hushed = |start: Instant| {
            self.typed
                .is_some_and(|typed| typed + HUSH >= start && typed < start + LASTS)
        };
        if self.calm {
            return None;
        }
        starts(self.seed, since)
            .take_while(|start| *start + LASTS <= fades)
            .find(|start| *start + LASTS > now && !hushed(*start))
    }

    /// How it looks at `now`, lying there since `since`, beginning to fade
    /// at `fades`.
    pub(super) fn pose(&self, since: Instant, now: Instant, fades: Instant) -> Pose {
        match self.forced {
            Some((_, Some(part))) => return Pose::at(part),
            Some((at, None)) if now >= at && now < at + LASTS => {
                return Pose::at(part_of(now - at));
            }
            _ => {}
        }
        match self.under_way_or_next(since, now, fades) {
            Some(start) if start <= now => Pose::at(part_of(now - start)),
            _ => Pose::STILL,
        }
    }

    /// When it is next to be drawn for its wiggles: the next beat of one
    /// under way, or the start of the next. Never, for one kept still.
    pub(super) fn due(&self, since: Instant, now: Instant, fades: Instant) -> Option<Instant> {
        let next_beat = |start: Instant| {
            let beats = (now - start).as_nanos() / BEAT.as_nanos() + 1;
            start + BEAT * beats as u32
        };
        match self.forced {
            Some((_, Some(_))) => return None,
            Some((at, None)) if now < at + LASTS => {
                return Some(if now < at { at } else { next_beat(at) });
            }
            _ => {}
        }
        let start = self.under_way_or_next(since, now, fades)?;
        Some(if start > now { start } else { next_beat(start) })
    }

    /// What is said of its wiggles in the line about it: the next one's
    /// time, or that one is under way or kept still.
    pub(super) fn describe(&self, since: Instant, now: Instant, fades: Instant) -> String {
        match self.forced {
            Some((_, Some(part))) => return format!(" wiggle held at {part:.2}"),
            Some((at, None)) if now >= at && now < at + LASTS => {
                return " wiggling".to_owned();
            }
            _ => {}
        }
        match self.under_way_or_next(since, now, fades) {
            _ if self.calm => String::new(),
            Some(start) if start <= now => " wiggling".to_owned(),
            Some(start) => format!(" wiggles in {:.1}s", (start - now).as_secs_f32()),
            None => " wiggles no more".to_owned(),
        }
    }
}

/// How far through a wiggle it is, so long after it started.
fn part_of(after: Duration) -> f32 {
    after.as_secs_f32() / LASTS.as_secs_f32()
}

impl Present {
    /// A key was last typed at `at` into `session` (the focused one): a
    /// present on that session's window lets a wiggle go by that would
    /// come within `HUSH` of it.
    pub fn heard(&mut self, session: Option<u64>, at: Option<Instant>) {
        for gift in &mut self.gifts {
            gift.wiggle.typed = match gift.home {
                super::Home::Window(on) if Some(on) == session => at,
                _ => None,
            };
        }
    }

    /// For tests of all else they do: those there are never wiggle of
    /// themselves, and ask for no frame for it.
    #[cfg(test)]
    pub fn calm(&mut self) {
        for gift in &mut self.gifts {
            gift.wiggle.calm = true;
        }
    }

    /// For tests: each one lying there wiggles now, or with `held` is
    /// kept that far through a wiggle, for a picture. Returns whether any
    /// lies there.
    pub fn wiggle(&mut self, now: Instant, held: Option<f32>) -> bool {
        let mut any = false;
        for gift in &mut self.gifts {
            if matches!(gift.stage, Stage::Resting { .. }) {
                gift.wiggle.forced = Some((now, held.map(|part| part.clamp(0.0, 1.0))));
                any = true;
            }
        }
        any
    }
}

impl super::Look {
    /// Its picture as it is drawn now: in its pose.
    pub fn picture(&self) -> Vec<u8> {
        picture(self.design, self.pose)
    }
}

/// How far each row of a present's own picture (its room's, from the
/// top) is moved over as it leans: the top half of it by a pixel, the
/// bottom half not at all, so that it rocks on its foot.
fn leaning(lean: i8, row: usize) -> isize {
    let from_foot = (art::BOX_HEIGHT - 1 - row) as isize;
    isize::from(lean) * from_foot / (art::BOX_HEIGHT / 2) as isize
}

/// A present as a picture, `WIDTH` by `HEIGHT` RGBA pixels (premultiplied,
/// as every picture here is drawn), in a pose: leaning, with its glow
/// about it and its sparkle out, as that says.
pub fn picture(design: usize, pose: Pose) -> Vec<u8> {
    let design = design % super::DESIGNS;
    let mut rgba = vec![0u8; WIDTH * HEIGHT * 4];
    let mut solid = [false; WIDTH * HEIGHT];
    for (y, row) in art::PRESENTS[design].iter().enumerate() {
        for (x, c) in row.chars().enumerate() {
            let Some([r, g, b]) = colour(c) else {
                continue;
            };
            let x = (x + art::INSET.0) as isize + leaning(pose.lean, y);
            let y = y + art::INSET.1;
            let Ok(x) = usize::try_from(x) else {
                continue;
            };
            if x < WIDTH {
                rgba[(y * WIDTH + x) * 4..][..4].copy_from_slice(&[r, g, b, 0xff]);
                solid[y * WIDTH + x] = true;
            }
        }
    }
    let strength = GLOWS[usize::from(pose.glow).min(GLOWS.len() - 1)];
    if strength > 0.0 {
        let light = ribbon(design);
        let lit: Vec<(usize, usize)> = (0..WIDTH * HEIGHT)
            .filter(|at| solid[*at])
            .map(|at| (at % WIDTH, at / WIDTH))
            .collect();
        // (Not above its box: what is there is not kept clear for it.)
        for y in art::INSET.1..HEIGHT {
            for x in 0..WIDTH {
                if solid[y * WIDTH + x] {
                    continue;
                }
                let near = lit
                    .iter()
                    .map(|(lx, ly)| {
                        let (dx, dy) = (*lx as f32 - x as f32, *ly as f32 - y as f32);
                        dx * dx + dy * dy
                    })
                    .fold(f32::MAX, f32::min)
                    .sqrt();
                let fall = (1.0 - (near - 1.0) / REACH).clamp(0.0, 1.0);
                let alpha = strength * fall * fall;
                if alpha > 0.004 {
                    put(&mut rgba, x, y, light, alpha);
                    // (Mostly added to what is behind, as light is, and
                    // little laid over it: on the snow it is only a
                    // little brighter, not stained.)
                    let cover = &mut rgba[(y * WIDTH + x) * 4 + 3];
                    *cover = (f32::from(*cover) * COVERS).round() as u8;
                }
            }
        }
    }
    if pose.sparkle > 0 {
        sparkle(&mut rgba, design, pose.sparkle);
    }
    rgba
}

/// Put a colour at a pixel, so strongly (premultiplied).
fn put(rgba: &mut [u8], x: usize, y: usize, [r, g, b]: [u8; 3], alpha: f32) {
    let part = |value: u8| (f32::from(value) * alpha).round() as u8;
    rgba[(y * WIDTH + x) * 4..][..4].copy_from_slice(&[
        part(r),
        part(g),
        part(b),
        (255.0 * alpha).round() as u8,
    ]);
}

/// Where the sparkle's middle is in a present's picture: beside its bow,
/// to the right, clear of it however it leans, and no higher than its box
/// (as high as it keeps clear of all else).
pub fn sparkle_at(design: usize) -> (usize, usize) {
    let rows = &art::PRESENTS[design % super::DESIGNS];
    let solid = |y: usize| rows[y].bytes().rposition(|c| c != b'.');
    // (Its arms reach the box's first three rows, where the bow is.)
    let right = (0..3).filter_map(solid).max().unwrap_or(art::BOX_WIDTH / 2);
    ((art::INSET.0 + right + 4).min(WIDTH - 3), art::INSET.1 + 1)
}

/// The sparkle by the bow, in one of its three pictures: a speck, a small
/// cross, and a larger one with a bright middle.
fn sparkle(rgba: &mut [u8], design: usize, which: u8) {
    let (x, y) = sparkle_at(design);
    let light = ribbon(design).map(|part| part.saturating_add((255 - part) / 2));
    let white = [0xff; 3];
    match which {
        1 => put(rgba, x, y, light, 0.8),
        2 => {
            put(rgba, x, y, white, 1.0);
            for (ax, ay) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
                put(rgba, ax, ay, light, 0.55);
            }
        }
        _ => {
            put(rgba, x, y, white, 1.0);
            for (ax, ay) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
                put(rgba, ax, ay, light, 0.9);
            }
            for (ax, ay) in [(x - 2, y), (x + 2, y)] {
                put(rgba, ax, ay, light, 0.4);
            }
        }
    }
}

#[cfg(test)]
mod tests;
