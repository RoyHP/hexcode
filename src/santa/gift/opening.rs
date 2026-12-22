//! What happens when a present is opened, from the click to the gift's
//! going. Everything here is worked out from the plan (the present's seed,
//! which wrapping it has and which gift it holds, and what that seed
//! chooses of the rest) and the time since the click, and, once the gift
//! has been clicked away, the time since that: nothing else is kept.
//!
//! It is drawn as one picture, the canvas, with the present standing where
//! it stood and as large as it was; and the gift's name on a small tag of
//! its own under the gift. The gift, and all that bursts out with it, is
//! drawn larger than the box it was in: three points to a pixel, where the
//! present has two. So the canvas is made of units that go into both, a
//! point each (`WIDTH`), and what is said below of places and sizes is in
//! the gift's pixels where it does not say otherwise. In turn:
//!
//! - It rocks, or hops, or its lid rattles, as it did now and then as it
//!   lay there but more, with its glow swelling (0 to 0.7 s).
//! - Its bow comes undone, the two loops flying off either way, and the
//!   lid pops off and tumbles away; light streams up out of the box (0.7 s).
//! - A burst: confetti, sparkles, stars, a ring of light, streamers,
//!   hearts or snow (from 0.75 s, for a second or so).
//! - The gift rises out of the box, overshoots and settles, or shoots up
//!   and bounces down, or turns as it rises (0.8 to 1.75 s); from then on
//!   a click on it sends it away.
//! - The box falls away in specks (1.7 to 2.2 s), the name comes up under
//!   the gift and the pet says something about it (2.2 s), and a glint
//!   runs over it.
//! - It turns once, or hops, or shines (2.6 to 3 s), and then waits: it
//!   bobs a pixel up and down, a glint runs over it every so often and a
//!   twinkle shows beside it, until the opening has been on show 4.5 s and
//!   the gift seven more.
//! - Then, or at once if it is clicked, it goes: it twinkles away, floats
//!   up as it fades, or goes in a puff (0.8 s).
//!
//! The gift may cover whatever is under it for those seconds. Where there
//! is too little room above a present for its gift (one on the top edge
//! of a window, under the title bar), the gift comes down over the box and
//! its window rather than out of sight.

use std::time::Duration;

use super::{GIFTS, Gift, OUTLINE, art};
use crate::santa::chance;
use crate::santa::present::{self, Pose as Lying, Shown};

/// How many units of the canvas a pixel of the present is across, and one
/// of the gift.
pub const PRESENTS: usize = 2;
pub const GIFTS_OWN: usize = 3;
/// How large the canvas is, in the gift's pixels, and in its units.
const WIDE: usize = 72;
const HIGH: usize = 64;
pub const WIDTH: usize = WIDE * GIFTS_OWN;
pub const HEIGHT: usize = HIGH * GIFTS_OWN;
/// The row the present stands on (its picture's last is the one above),
/// and the column down its middle.
const FOOT: i32 = 50;
const MIDDLE: i32 = WIDE as i32 / 2;
/// Where the present's own picture stands in it: its top-left corner, in
/// units.
pub const PRESENT_AT: (i32, i32) = (
    MIDDLE * GIFTS_OWN as i32 - (present::WIDTH * PRESENTS) as i32 / 2,
    FOOT * GIFTS_OWN as i32 - (present::HEIGHT * PRESENTS) as i32,
);

/// When each part begins, in milliseconds after the click.
const POP: u64 = 700;
const BURSTS: u64 = 750;
const RISES: u64 = 800;
/// From now the gift is out, and a click on it sends it away.
const OUT: u64 = 1750;
const BOX_GOES: (u64, u64) = (1700, 2200);
const NAMED: u64 = 2200;
const FLOURISH: (u64, u64) = (2600, 3000);
/// From now it waits, going round the same small round of things.
const SETTLED: u64 = 3000;
const ROUND: u64 = 2400;
/// Within each round: a glint, and a twinkle beside it.
const GLINT_IN_ROUND: (u64, u64) = (300, 600);
const TWINKLE_IN_ROUND: (u64, u64) = (1500, 1700);
/// How long the glint takes to cross it, and how often it moves on.
const GLINT_MS: u64 = 300;
const GLINT_STEP: u64 = 33;
const OPENING_MS: u64 = 4500;
const STAY_MS: u64 = 7000;
const GOING_MS: u64 = 800;

/// How long the opening is: the present is opening for so long.
pub const OPENING: Duration = Duration::from_millis(OPENING_MS);
/// How long after the click the gift goes by itself: the opening and the
/// seven seconds it is on show after it; and how long its going takes.
#[cfg(test)]
pub const SHOWN: Duration = Duration::from_millis(OPENING_MS + STAY_MS);
#[cfg(test)]
pub const GOES: Duration = Duration::from_millis(GOING_MS);
/// How long after the click a click on the gift sends it away.
pub const CLICKABLE: Duration = Duration::from_millis(OUT);
/// How long after the click its name comes up, when the pet speaks of it.
pub const NAMED_AT: Duration = Duration::from_millis(NAMED);

/// The bursts a present opens with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Burst {
    Confetti,
    Sparkles,
    Stars,
    Ring,
    Streamers,
    Hearts,
    Snow,
}

impl Burst {
    pub const ALL: [Burst; 7] = [
        Burst::Confetti,
        Burst::Sparkles,
        Burst::Stars,
        Burst::Ring,
        Burst::Streamers,
        Burst::Hearts,
        Burst::Snow,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Burst::Confetti => "confetti",
            Burst::Sparkles => "sparkles",
            Burst::Stars => "stars",
            Burst::Ring => "ring",
            Burst::Streamers => "streamers",
            Burst::Hearts => "hearts",
            Burst::Snow => "snow",
        }
    }

    pub fn named(text: &str) -> Option<Burst> {
        Burst::ALL.into_iter().find(|burst| burst.name() == text)
    }

    /// How likely each is, out of all: hearts mostly come out with
    /// something to hug.
    fn weight(self, cuddly: bool) -> f64 {
        match self {
            Burst::Confetti => 3.0,
            Burst::Hearts if cuddly => 4.0,
            Burst::Hearts => 0.5,
            _ => 2.0,
        }
    }
}

/// How the present shakes before it opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shake {
    Wobble,
    Hops,
    Rattle,
}

/// How the gift comes out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rise {
    /// Up, past where it stops, and back, with a little bounce.
    Overshoot,
    /// High, and down again with two bounces.
    Bounce,
    /// Up, turning round twice.
    Turning,
}

/// What it does once it is out and named.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Flourish {
    Turn,
    Hop,
    Shine,
}

/// How it goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Going {
    Twinkle,
    FloatUp,
    Puff,
}

/// Everything about one opening that does not change while it goes on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub seed: u64,
    /// Which present it was, from 0.
    pub design: usize,
    /// Which gift, in `GIFTS`.
    pub gift: usize,
    pub burst: Burst,
    shake: Shake,
    rise: Rise,
    flourish: Flourish,
    going: Going,
    /// Which way the lid flies.
    lid_right: bool,
}

/// One number from 0 to 1 for one thing about an opening.
fn draw(seed: u64, which: i64, salt: u64) -> f64 {
    chance(seed, which, salt)
}

fn one_of<T: Copy>(seed: u64, salt: u64, of: &[T]) -> T {
    of[((draw(seed, 0, salt) * of.len() as f64) as usize).min(of.len() - 1)]
}

impl Plan {
    /// The opening of a present of that design holding that gift, all
    /// else chosen by the seed; the burst too, unless one is given.
    pub fn new(seed: u64, design: usize, gift: usize, burst: Option<Burst>) -> Plan {
        let gift = gift % GIFTS.len();
        let cuddly = GIFTS[gift].cuddly;
        let burst = burst.unwrap_or_else(|| {
            let total: f64 = Burst::ALL.iter().map(|b| b.weight(cuddly)).sum();
            let mut left = draw(seed, 0, 0xb5) * total;
            Burst::ALL
                .into_iter()
                .find(|burst| {
                    left -= burst.weight(cuddly);
                    left < 0.0
                })
                .unwrap_or(Burst::Confetti)
        });
        Plan {
            seed,
            design: design % present::DESIGNS,
            gift,
            burst,
            shake: one_of(seed, 0xa1, &[Shake::Wobble, Shake::Hops, Shake::Rattle]),
            rise: one_of(seed, 0xa2, &[Rise::Overshoot, Rise::Bounce, Rise::Turning]),
            flourish: one_of(
                seed,
                0xa3,
                &[Flourish::Turn, Flourish::Hop, Flourish::Shine],
            ),
            going: one_of(seed, 0xa4, &[Going::Twinkle, Going::FloatUp, Going::Puff]),
            lid_right: draw(seed, 0, 0xa5) < 0.5,
        }
    }

    fn gift(&self) -> &'static Gift {
        &GIFTS[self.gift]
    }

    /// For diagnostics: the choices it was made with.
    pub fn describe(&self) -> String {
        format!(
            "gift={} burst={} shake={:?} rise={:?} then={:?} going={:?}",
            self.gift().name.replace(' ', "-"),
            self.burst.name(),
            self.shake,
            self.rise,
            self.flourish,
            self.going,
        )
        .to_lowercase()
    }
}

/// How much room there is about the present in the window, in the gift's
/// pixels from the middle of its foot: up to the window's top, and to
/// either side. The gift is kept within it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    pub up: i32,
    pub left: i32,
    pub right: i32,
}

impl Default for Room {
    fn default() -> Self {
        Room {
            up: 1000,
            left: 1000,
            right: 1000,
        }
    }
}

/// What part of it is under way at a moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Shaking,
    Opening,
    Rising,
    Out,
    Waiting,
    Going,
}

impl Part {
    pub fn name(self) -> &'static str {
        match self {
            Part::Shaking => "shaking",
            Part::Opening => "opening",
            Part::Rising => "rising",
            Part::Out => "out",
            Part::Waiting => "waiting",
            Part::Going => "going",
        }
    }
}

/// When the gift starts to go, in milliseconds after the click: when it
/// was clicked away (`sent` is how long ago that was, at `since`), or
/// after its time on show.
fn going_from(since: u64, sent: Option<u64>) -> u64 {
    match sent {
        Some(ago) => since.saturating_sub(ago).max(OUT),
        None => OPENING_MS + STAY_MS,
    }
}

/// What part is under way so long after the click; none once it is over.
pub fn part(since: Duration, sent: Option<Duration>) -> Option<Part> {
    let (since, sent) = (ms(since), sent.map(ms));
    let going = going_from(since, sent);
    Some(match since {
        t if t >= going + GOING_MS => return None,
        t if t >= going => Part::Going,
        t if t < POP => Part::Shaking,
        t if t < RISES => Part::Opening,
        t if t < OUT => Part::Rising,
        t if t < SETTLED => Part::Out,
        _ => Part::Waiting,
    })
}

fn ms(time: Duration) -> u64 {
    time.as_millis().min(u128::from(u64::MAX)) as u64
}

/// What the canvas shows at a moment, as a number, so that it is drawn
/// again only when that changes: while things move, every 30th of a
/// second; while the gift waits, only when it bobs, glints or twinkles.
/// None once it is over.
pub fn moment(since: Duration, sent: Option<Duration>) -> Option<u64> {
    let step = |t: u64| t / 33;
    Some(match part(since, sent)? {
        Part::Waiting => {
            let t = ms(since) - SETTLED;
            let (round, within) = (t / ROUND, t % ROUND);
            let bob = within / (ROUND / 4);
            let glint = in_span(within, GLINT_IN_ROUND).map_or(0, |at| 1 + at / GLINT_STEP);
            let twinkle = in_span(within, TWINKLE_IN_ROUND).map_or(0, |at| {
                1 + at * 6 / (TWINKLE_IN_ROUND.1 - TWINKLE_IN_ROUND.0)
            });
            (1 << 62) | round << 20 | bob << 16 | glint << 8 | twinkle
        }
        Part::Going => (1 << 61) | step(ms(since)) << 30 | step(sent.map_or(0, ms)),
        _ => step(ms(since)),
    })
}

/// How far into a span a moment is, if it is in it.
fn in_span(t: u64, (from, to): (u64, u64)) -> Option<u64> {
    (from..to).contains(&t).then(|| t - from)
}

/// What it asks of the window at a moment: frames at once while things
/// move; while the gift waits, one at the next moment it changes (the
/// time after the click); nothing once it is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wants {
    Frames,
    At(Duration),
    Nothing,
}

pub fn wants(since: Duration, sent: Option<Duration>) -> Wants {
    let Some(now) = moment(since, sent) else {
        return Wants::Nothing;
    };
    if part(since, sent) != Some(Part::Waiting) {
        return Wants::Frames;
    }
    // (The first millisecond that shows something else: the stay ends at
    // the latest.)
    let from = ms(since);
    let end = going_from(from, None);
    let next = (from + 1..end).find(|at| moment(Duration::from_millis(*at), None) != Some(now));
    Wants::At(Duration::from_millis(next.unwrap_or(end)))
}

/// One picture of an opening: the canvas, `WIDTH` by `HEIGHT` RGBA; where
/// the tag with the gift's name goes, if it is shown (the middle of its
/// top edge, in the gift's pixels from the canvas's corner); and where the
/// gift is, if a click on it now sends it away (its first column and row,
/// and those after its last, in the same).
pub struct Frame {
    pub rgba: Vec<u8>,
    pub tag: Option<(f32, f32)>,
    pub gift: Option<(i32, i32, i32, i32)>,
}

struct Canvas {
    rgba: Vec<u8>,
    /// The row, in units, from which down nothing is put: for the gift,
    /// while it is still in the box.
    clip: i32,
}

impl Canvas {
    fn new() -> Canvas {
        Canvas {
            rgba: vec![0; WIDTH * HEIGHT * 4],
            clip: HEIGHT as i32,
        }
    }

    /// Fill a square of units, `side` across.
    fn fill(&mut self, (x, y): (i32, i32), side: usize, rgba: [u8; 4]) {
        let side = side as i32;
        let (from, to) = (x.max(0), (x + side).min(WIDTH as i32));
        for row in y.max(0)..(y + side).min(self.clip) {
            for column in from..to {
                let at = (row as usize * WIDTH + column as usize) * 4;
                self.rgba[at..at + 4].copy_from_slice(&rgba);
            }
        }
    }

    /// Put a pixel of the gift's size.
    fn put(&mut self, x: i32, y: i32, [r, g, b]: [u8; 3]) {
        let side = GIFTS_OWN as i32;
        self.fill((x * side, y * side), GIFTS_OWN, [r, g, b, 0xff]);
    }

    /// Put a pixel of the present's, by its place in the present's picture
    /// as that stood.
    fn put_presents(&mut self, x: i32, y: i32, rgba: [u8; 4]) {
        let side = PRESENTS as i32;
        let at = (PRESENT_AT.0 + x * side, PRESENT_AT.1 + y * side);
        self.fill(at, PRESENTS, rgba);
    }
}

const WHITE: [u8; 3] = [0xff, 0xff, 0xff];
const GOLD: [u8; 3] = [0xf3, 0xcb, 0x6b];
const PALE: [u8; 3] = [0xc3, 0xcb, 0xe0];
const CONFETTI: [[u8; 3]; 7] = [
    [0xd9, 0x3b, 0x3f],
    [0xf3, 0xcb, 0x6b],
    [0x5f, 0xd1, 0x8a],
    [0x6a, 0xa6, 0xf8],
    [0xee, 0x6f, 0x8c],
    [0xa9, 0x8b, 0xe0],
    [0x45, 0xd0, 0xc8],
];

/// A present's picture, cut up: the rows its lid is in (the first, and the
/// first of the box under it), and the colour of its ribbon.
struct Wrapped {
    pixels: Vec<Option<[u8; 3]>>,
    lid: (usize, usize),
    ribbon: [u8; 3],
}

impl Wrapped {
    fn of(design: usize) -> Wrapped {
        let rgba = present::picture(design, Shown::Whole);
        let pixels: Vec<Option<[u8; 3]>> = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|px| (px[3] != 0).then_some([px[0], px[1], px[2]]))
            .collect();
        Wrapped {
            pixels,
            lid: present::lid(design),
            ribbon: present::ribbon(design),
        }
    }

    fn at(&self, x: usize, y: usize) -> Option<[u8; 3]> {
        self.pixels[y * present::WIDTH + x]
    }

    /// Draw the rows from `from` to `to` of it with their corner at a place
    /// (in the present's pixels, from where its picture stood), upside down
    /// with `flip`, and turned over with `mirror`; every pixel but those
    /// `gone` takes away.
    #[allow(clippy::too_many_arguments)]
    fn draw(
        &self,
        canvas: &mut Canvas,
        (from, to): (usize, usize),
        columns: (usize, usize),
        corner: (i32, i32),
        flip: bool,
        mirror: bool,
        gone: impl Fn(i32, i32) -> bool,
    ) {
        for y in from..to {
            for x in columns.0..columns.1 {
                let Some(rgb) = self.at(x, y) else {
                    continue;
                };
                let row = if flip { from + to - 1 - y } else { y } as i32 - from as i32;
                let column = if mirror {
                    columns.0 + columns.1 - 1 - x
                } else {
                    x
                } as i32;
                let at = (corner.0 + column, corner.1 + row);
                if !gone(at.0, at.1) {
                    let [r, g, b] = rgb;
                    canvas.put_presents(at.0, at.1, [r, g, b, 0xff]);
                }
            }
        }
    }
}

/// Whether a pixel of a thing that is going is gone yet, `part` of the
/// way: each goes at a moment of its own, so that it falls away in specks.
fn specked(seed: u64, x: i32, y: i32, part: f64) -> bool {
    part > 0.0 && draw(seed, i64::from(x) * 131 + i64::from(y), 0xd15) < part
}

fn ease_out(p: f64) -> f64 {
    1.0 - (1.0 - p).powi(2)
}

/// Up past its end and back: about a tenth further than it goes.
fn overshoot(p: f64) -> f64 {
    let (c1, c3) = (1.70158, 2.70158);
    1.0 + c3 * (p - 1.0).powi(3) + c1 * (p - 1.0).powi(2)
}

/// How far up the gift is as it waits, so far into a round: up two
/// pixels and down again, a pixel at a time.
fn bobbed(within: u64) -> i32 {
    [0, 1, 2, 1][(within / (ROUND / 4)) as usize % 4]
}

/// How the present is as it shakes: as it lies there at first, and then
/// making more of its moves, with its glow swelling all the while.
fn shaken(shake: Shake, t: u64) -> Lying {
    let hop = |(from, to): (u64, u64), high: f64| {
        in_span(t, (from, to)).map_or(0, |at| {
            let p = at as f64 / (to - from) as f64;
            (high * 4.0 * p * (1.0 - p)).round() as u8
        })
    };
    // (Slower and slower, over so long.)
    let swings = |over: f64, times: f64| ((t as f64 / over).sqrt() * times) as usize;
    let lands = |at: u64| u8::from(in_span(t, (at, at + 50)).is_some());
    let glow = 1 + (t * 5 / POP).min(4) as u8;
    let lying = Lying {
        glow,
        ..Lying::STILL
    };
    match shake {
        Shake::Wobble if t < 640 => Lying {
            lean: [0, 1, 2, 1, 0, -1, -2, -1][swings(640.0, 24.0) % 8],
            ..lying
        },
        Shake::Hops => Lying {
            hop: hop((0, 280), 4.0) + hop((330, 660), 6.0),
            squash: lands(280) + lands(660),
            ..lying
        },
        Shake::Rattle if t < 380 => {
            let over = [0, 1, 0, -1][swings(380.0, 14.0) % 4];
            Lying {
                lid: (over, u8::from(t >= 120)),
                ..lying
            }
        }
        Shake::Rattle => Lying {
            hop: hop((400, 680), 5.0),
            lid: (0, u8::from((420..660).contains(&t))),
            ..lying
        },
        _ => lying,
    }
}

/// Paint a small twinkle: a dot, a cross, a larger cross with a white
/// middle.
fn twinkle(canvas: &mut Canvas, (x, y): (i32, i32), size: i32, arm: [u8; 3]) {
    let middle = if size >= 2 { WHITE } else { arm };
    canvas.put(x, y, middle);
    for reach in 1..=size {
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            canvas.put(x + dx * reach, y + dy * reach, arm);
        }
    }
}

/// The size a twinkle has so far through its life of six steps.
fn twinkled(p: f64) -> Option<i32> {
    (0.0..1.0)
        .contains(&p)
        .then(|| [0, 1, 2, 2, 1, 0][(p * 6.0) as usize])
}

const STAR: [&str; 5] = ["..y..", ".yyy.", "yywyy", ".yyy.", ".y.y."];
const HEART: [&str; 4] = ["rr.rr", "rwrrr", ".rrr.", "..r.."];
const PUFF: [[&str; 9]; 3] = [
    [
        "...........",
        "...........",
        "....ccc....",
        "...cwwwc...",
        "..cwwwwwc..",
        "...cwwwc...",
        "....ccc....",
        "...........",
        "...........",
    ],
    [
        "...cc..cc..",
        "..cwwccwwc.",
        ".cwwwwwwwwc",
        "cwwwwwwwwwc",
        ".cwwwwwwwc.",
        "cwwwwwwwwwc",
        ".cwwwccwwc.",
        "..cc...cc..",
        "...........",
    ],
    [
        "..c....c...",
        ".c..w.....c",
        "...........",
        "c.........c",
        ".....w.....",
        "c..........",
        ".c.....w.c.",
        "...c..c....",
        "...........",
    ],
];

/// Paint a little picture of characters: 'w' white, 'c' pale, 'y' gold,
/// 'r' the given colour; centred on a point, upside down if `flip`.
fn stamp(canvas: &mut Canvas, rows: &[&str], (x, y): (i32, i32), tint: [u8; 3], flip: bool) {
    let (wide, high) = (rows[0].len() as i32, rows.len() as i32);
    for (row, line) in rows.iter().enumerate() {
        let row = if flip {
            high - 1 - row as i32
        } else {
            row as i32
        };
        for (column, key) in line.chars().enumerate() {
            let rgb = match key {
                'w' => WHITE,
                'c' => PALE,
                'y' => GOLD,
                'r' => tint,
                _ => continue,
            };
            canvas.put(x - wide / 2 + column as i32, y - high / 2 + row, rgb);
        }
    }
}

/// The burst, `t` milliseconds after it began, from a point.
fn burst(canvas: &mut Canvas, plan: &Plan, ribbon: [u8; 3], t: u64, (x0, y0): (i32, i32)) {
    let seed = plan.seed;
    let secs = t as f64 / 1000.0;
    let r = |i: usize, salt: u64| draw(seed, i as i64, salt);
    match plan.burst {
        Burst::Confetti => {
            for i in 0..30 {
                let life = 1.1 + 0.6 * r(i, 1);
                if secs >= life {
                    continue;
                }
                let angle = -std::f64::consts::FRAC_PI_2 + (r(i, 2) - 0.5) * 2.4;
                let speed = 45.0 + 55.0 * r(i, 3);
                let (vx, vy) = (angle.cos() * speed, angle.sin() * speed);
                let (x, y) = dragged((vx, vy), 2.2, 70.0, secs);
                let x = x + (secs * 9.0 + r(i, 4) * 6.0).sin() * 1.5;
                let rgb = if i % 5 == 0 {
                    ribbon
                } else {
                    CONFETTI[i % CONFETTI.len()]
                };
                let at = (x0 + x.round() as i32, y0 + y.round() as i32);
                match ((secs * 10.0 + r(i, 5) * 3.0) as usize) % 3 {
                    0 => {
                        canvas.put(at.0, at.1, rgb);
                        canvas.put(at.0 + 1, at.1, rgb);
                    }
                    1 => {
                        canvas.put(at.0, at.1, rgb);
                        canvas.put(at.0, at.1 + 1, rgb);
                    }
                    _ => canvas.put(at.0, at.1, rgb),
                }
            }
        }
        Burst::Sparkles => {
            for i in 0..14 {
                let start = 0.04 * i as f64 + 0.1 * r(i, 1);
                let angle = std::f64::consts::TAU * (i as f64 / 14.0 + 0.05 * r(i, 2));
                let reach = 9.0 + 15.0 * r(i, 3);
                let at = (
                    x0 + (angle.cos() * reach).round() as i32,
                    y0 - 4 + (angle.sin() * reach * 0.8).round() as i32,
                );
                let p = (secs - start) / 0.42;
                if let Some(size) = twinkled(p) {
                    let arm = if i % 3 == 0 { ribbon } else { GOLD };
                    twinkle(canvas, at, size, arm);
                }
            }
        }
        Burst::Stars => {
            for i in 0..7 {
                let life = 0.9 + 0.2 * r(i, 1);
                if secs >= life {
                    continue;
                }
                let angle =
                    std::f64::consts::PI * (1.0 + (i as f64 + 0.5) / 7.0) + (r(i, 2) - 0.5) * 0.3;
                let reach = (15.0 + 9.0 * r(i, 3)) * (1.0 - (-4.0 * secs).exp());
                let at = (
                    x0 + (angle.cos() * reach).round() as i32,
                    y0 - 3 + (angle.sin() * reach).round() as i32 + (secs * secs * 6.0) as i32,
                );
                if secs > life - 0.2 {
                    twinkle(canvas, at, i32::from(secs < life - 0.1), GOLD);
                } else {
                    let flip = ((secs * 9.0) as usize + i).is_multiple_of(2);
                    stamp(canvas, &STAR, at, ribbon, flip);
                }
            }
        }
        Burst::Ring => {
            for (lag, rgb) in [(0.0, ribbon), (0.12, WHITE)] {
                let p = (secs - lag) / 0.7;
                if !(0.0..1.0).contains(&p) {
                    continue;
                }
                let reach = 2.0 + 22.0 * ease_out(p);
                let steps = (reach * 7.0) as usize + 8;
                for step in 0..steps {
                    let angle = std::f64::consts::TAU * step as f64 / steps as f64;
                    let at = (
                        x0 + (angle.cos() * reach).round() as i32,
                        y0 - 3 + (angle.sin() * reach * 0.75).round() as i32,
                    );
                    if !specked(seed ^ 0x7, at.0, at.1, p * p) {
                        canvas.put(at.0, at.1, rgb);
                    }
                }
            }
            // And rays, out along the diagonals and the sides.
            let p = secs / 0.6;
            if (0.0..1.0).contains(&p) {
                for ray in 0..8 {
                    let angle = std::f64::consts::TAU * ray as f64 / 8.0;
                    for along in 0..2 {
                        let reach = 6.0 + 18.0 * ease_out(p) + along as f64;
                        canvas.put(
                            x0 + (angle.cos() * reach).round() as i32,
                            y0 - 3 + (angle.sin() * reach * 0.75).round() as i32,
                            GOLD,
                        );
                    }
                }
            }
        }
        Burst::Streamers => {
            // Curled paper ribbons thrown up either way, twisting as they
            // go and drifting down, each shorter from its end at the last.
            for i in 0..8 {
                let life = 1.5;
                let side = if i % 2 == 0 { 1.0 } else { -1.0 };
                let vx = side * (10.0 + 26.0 * r(i, 1));
                let vy = -(60.0 + 35.0 * r(i, 2));
                let colours = [CONFETTI[i % CONFETTI.len()], WHITE];
                let long = if secs > life - 0.4 {
                    ((life - secs) / 0.4 * 24.0) as usize
                } else {
                    24
                };
                for k in 0..long {
                    let then = secs - 0.02 * k as f64;
                    if then < 0.0 {
                        break;
                    }
                    let (x, y) = dragged((vx, vy), 2.0, 45.0, then);
                    let curl = (then * 11.0 + i as f64).sin() * 2.5;
                    let at = (x0 + (x + curl).round() as i32, y0 + y.round() as i32);
                    let rgb = colours[usize::from((k / 3) % 4 == 3)];
                    canvas.put(at.0, at.1, rgb);
                    // (Where it faces this way it is two pixels wide.)
                    if (then * 11.0 + i as f64).cos() > 0.0 {
                        canvas.put(at.0 + 1, at.1, rgb);
                    }
                }
            }
        }
        Burst::Hearts => {
            for i in 0..6 {
                let start = 0.08 * i as f64;
                let p = (secs - start) / 1.3;
                if !(0.0..1.0).contains(&p) {
                    continue;
                }
                let along = secs - start;
                let x = (r(i, 1) - 0.5) * 22.0 + (along * 5.0 + i as f64).sin() * 2.0;
                let y = -4.0 - along * 22.0;
                let at = (x0 + x.round() as i32, y0 + y.round() as i32);
                if p > 0.8 {
                    twinkle(canvas, at, 0, [0xee, 0x6f, 0x8c]);
                } else {
                    let tint = if i % 2 == 0 {
                        [0xee, 0x6f, 0x8c]
                    } else {
                        [0xd9, 0x3b, 0x3f]
                    };
                    stamp(canvas, &HEART, at, tint, false);
                }
            }
        }
        Burst::Snow => {
            for i in 0..18 {
                let life = 1.4 + 0.4 * r(i, 1);
                if secs >= life {
                    continue;
                }
                let angle = std::f64::consts::TAU * r(i, 2);
                let speed = 30.0 + 30.0 * r(i, 3);
                let (vx, vy) = (angle.cos() * speed, angle.sin() * speed - 25.0);
                let (x, y) = dragged((vx, vy), 3.0, 14.0, secs);
                let sway = (secs * 4.0 + i as f64).sin() * 1.5;
                let at = (x0 + (x + sway).round() as i32, y0 - 3 + y.round() as i32);
                if i % 3 == 0 && secs < life - 0.3 {
                    twinkle(canvas, at, 1, PALE);
                    canvas.put(at.0, at.1, WHITE);
                } else {
                    canvas.put(at.0, at.1, WHITE);
                }
            }
        }
    }
}

/// How far something thrown at a speed has gone after so long, slowed by
/// the air (`drag`) and pulled down (`fall`), in pixels.
fn dragged((vx, vy): (f64, f64), drag: f64, fall: f64, secs: f64) -> (f64, f64) {
    let held = (1.0 - (-drag * secs).exp()) / drag;
    (vx * held, vy * held + fall / drag * (secs - held))
}

/// Where the gift is and how it is drawn at a moment.
struct Pose {
    /// Its first column, and the row after its last.
    x: i32,
    bottom: i32,
    /// How wide it is drawn, from 1 (as it is) through 0 to -1 (turned
    /// round, its back as its front turned over).
    turn: f64,
    /// Whether it is still in the box, of which it is seen from the rim up.
    inside: bool,
    /// How much of it is gone.
    gone: f64,
    /// Where a glint is crossing it, if one is.
    glint: Option<i32>,
}

fn draw_gift(canvas: &mut Canvas, gift: &Gift, pose: &Pose, seed: u64) {
    let (wide, high) = gift.size();
    let (wide, high) = (wide as i32, high as i32);
    let drawn = ((f64::from(wide) * pose.turn.abs()).round() as i32).max(1);
    let left = pose.x + (wide - drawn) / 2;
    let top = pose.bottom - high;
    for row in 0..high {
        let y = top + row;
        let line = gift.rows[row as usize].as_bytes();
        for column in 0..drawn {
            let mut from = ((f64::from(column) + 0.5) * f64::from(wide) / f64::from(drawn)) as i32;
            if pose.turn < 0.0 {
                from = wide - 1 - from;
            }
            let Some(mut rgb) = super::colour(char::from(line[from.clamp(0, wide - 1) as usize]))
            else {
                continue;
            };
            let x = left + column;
            if specked(seed ^ 0x9, x - left, row, pose.gone) {
                continue;
            }
            if let Some(band) = pose.glint
                && rgb != OUTLINE
            {
                let at = column + row - band;
                if (0..2).contains(&at) {
                    rgb = WHITE;
                } else if at == 2 || at == -1 {
                    rgb = rgb.map(|c| ((u16::from(c) + 255) / 2) as u8);
                }
            }
            canvas.put(x, y, rgb);
        }
    }
}

/// Where the gift's bottom row (the row after its last) is when it is
/// out, its first column, and the rim of the box it came out of.
fn gift_home(plan: &Plan, room: Room, rim: i32) -> (i32, i32) {
    let (wide, high) = plan.gift().size();
    let (wide, high) = (wide as i32, high as i32);
    let highest = FOOT - room.up + 1;
    // (Room is kept for its bob, too.)
    let bottom = (rim - 2).max(highest + high + 2);
    let mut x = MIDDLE - wide / 2;
    let (least, most) = (MIDDLE - room.left + 1, MIDDLE + room.right - 1 - wide);
    if least <= most {
        x = x.clamp(least, most);
    }
    (x, bottom)
}

/// The gift's pose so long after the click (`t`), or none: it is not out
/// yet, or it is gone.
fn gift_pose(plan: &Plan, room: Room, rim: i32, t: u64, going: u64) -> Option<Pose> {
    if t < RISES || t >= going + GOING_MS {
        return None;
    }
    let (_, high) = plan.gift().size();
    let high = high as i32;
    let (x, home) = gift_home(plan, room, rim);
    let start = rim + high;
    let between = |p: f64| start + (f64::from(home - start) * p).round() as i32;
    let mut pose = Pose {
        x,
        bottom: home,
        turn: 1.0,
        inside: t < BOX_GOES.0,
        gone: 0.0,
        glint: None,
    };
    let span = |from: u64, to: u64| in_span(t, (from, to)).map(|at| at as f64 / (to - from) as f64);
    match plan.rise {
        Rise::Overshoot => {
            if let Some(p) = span(RISES, 1500) {
                pose.bottom = between(overshoot(p));
            } else if let Some(p) = span(1500, OUT) {
                pose.bottom = home - (std::f64::consts::PI * p).sin().round() as i32;
            }
        }
        Rise::Bounce => {
            let high = f64::from(home - start) - 8.0;
            if let Some(p) = span(RISES, 1080) {
                pose.bottom = start + (high * ease_out(p)).round() as i32;
            } else if let Some(p) = span(1080, 1420) {
                pose.bottom = home - (8.0 * (1.0 - p * p)).round() as i32;
            } else if let Some(p) = span(1420, 1600) {
                pose.bottom = home - (2.5 * 4.0 * p * (1.0 - p)).round() as i32;
            } else if let Some(p) = span(1600, OUT) {
                pose.bottom = home - (1.0 * 4.0 * p * (1.0 - p)).round() as i32;
            }
        }
        Rise::Turning => {
            if let Some(p) = span(RISES, 1650) {
                pose.bottom = between(ease_out(p));
                pose.turn = (std::f64::consts::TAU * 2.0 * p).cos();
            }
        }
    }
    if let Some(p) = span(FLOURISH.0, FLOURISH.1) {
        match plan.flourish {
            Flourish::Turn => pose.turn = (std::f64::consts::TAU * p).cos(),
            Flourish::Hop => pose.bottom -= (4.0 * 4.0 * p * (1.0 - p)).round() as i32,
            Flourish::Shine => {}
        }
    }
    // A glint as it is named, one more with the shine, and then one each
    // round while it waits.
    let glint_at =
        |from: u64| in_span(t, (from, from + GLINT_MS)).map(|at| at as f64 / GLINT_MS as f64);
    let mut glint = glint_at(NAMED);
    if plan.flourish == Flourish::Shine {
        glint = glint.or_else(|| glint_at(FLOURISH.0 + 100));
    }
    if t >= SETTLED {
        let within = (t - SETTLED) % ROUND;
        pose.bottom -= bobbed(within);
        glint = glint.or_else(|| {
            in_span(within, GLINT_IN_ROUND)
                .map(|at| (at - at % GLINT_STEP) as f64 / GLINT_MS as f64)
        });
    }
    if let Some(p) = glint {
        let (wide, _) = plan.gift().size();
        let across = wide as f64 + f64::from(high) + 4.0;
        pose.glint = Some((p * across).round() as i32 - high - 2);
    }
    if t >= going {
        let p = (t - going) as f64 / GOING_MS as f64;
        match plan.going {
            Going::Twinkle => pose.gone = p,
            Going::FloatUp => {
                pose.gone = p;
                pose.bottom -= (12.0 * p * p).round() as i32;
            }
            Going::Puff => pose.gone = (p / 0.35).min(1.0),
        }
    }
    Some(pose)
}

/// The opening so long after the click (`since`), and once the gift has
/// been clicked away, so long after that (`sent`), in a window with so
/// much room about the present. None once it is over.
pub fn frame(plan: &Plan, room: Room, since: Duration, sent: Option<Duration>) -> Option<Frame> {
    part(since, sent)?;
    let (t, sent) = (ms(since), sent.map(ms));
    let going = going_from(t, sent);
    let mut canvas = Canvas::new();
    let wrapped = Wrapped::of(plan.design);
    let (wide, high) = (present::WIDTH, present::HEIGHT);
    let (top, under) = wrapped.lid;
    // The box's rim, in units, and the gift's pixel it is in.
    let opens = PRESENT_AT.1 + (under * PRESENTS) as i32 - PRESENTS as i32;
    let rim = opens / GIFTS_OWN as i32;
    let gift = plan.gift();
    let pose = gift_pose(plan, room, rim, t, going);

    // The gift is behind the box while it comes out of it, and in front
    // of all the rest once it is out.
    let out = t >= BOX_GOES.0;
    if let Some(pose) = pose.as_ref().filter(|pose| pose.inside) {
        canvas.clip = opens + PRESENTS as i32;
        draw_gift(&mut canvas, gift, pose, plan.seed);
        canvas.clip = HEIGHT as i32;
    }
    if t < POP {
        let lying = present::posed(plan.design, shaken(plan.shake, t));
        for (at, px) in lying.as_chunks::<4>().0.iter().enumerate() {
            if *px != [0; 4] {
                canvas.put_presents((at % wide) as i32, (at / wide) as i32, *px);
            }
        }
    } else if t < BOX_GOES.1 {
        // The box, open: its rim dark inside, falling away in specks at
        // the end.
        let part =
            in_span(t, BOX_GOES).map_or(0.0, |at| at as f64 / (BOX_GOES.1 - BOX_GOES.0) as f64);
        let gone = |x: i32, y: i32| specked(plan.seed ^ 0x3, x, y, part);
        wrapped.draw(
            &mut canvas,
            (under, high),
            (0, wide),
            (0, under as i32),
            false,
            false,
            gone,
        );
        let solid: Vec<usize> = (0..wide)
            .filter(|x| wrapped.at(*x, under).is_some())
            .collect();
        for (nth, x) in solid.iter().enumerate() {
            let end = nth == 0 || nth + 1 == solid.len();
            let [r, g, b] = match wrapped.at(*x, under) {
                Some(rgb) if !end => rgb.map(|c| c / 3),
                _ => OUTLINE,
            };
            let at = (*x as i32, under as i32 - 1);
            if !gone(at.0, at.1) {
                canvas.put_presents(at.0, at.1, [r, g, b, 0xff]);
            }
        }
    }
    // Light streams up out of the open box.
    if let Some(at) = in_span(t, (POP, POP + 450)) {
        let p = at as f64 / 450.0;
        let long = (16.0 * (std::f64::consts::PI * p).sin()).round() as i32;
        for (dx, rgb) in [(-5, GOLD), (-2, GOLD), (0, WHITE), (2, GOLD), (5, GOLD)] {
            let long = long * (6 - i32::abs(dx)) / 6;
            for up in 1..=long.max(i32::from(long > 0)) {
                if (up + dx) % 3 != 0 || dx == 0 {
                    canvas.put(MIDDLE + dx, rim - up, rgb);
                }
            }
        }
    }
    // The lid, and the two loops of the bow, flying off. (In the present's
    // own pixels, which are smaller than the gift's.)
    if let Some(at) = in_span(t, (POP, POP + 1000)) {
        let secs = at as f64 / 1000.0;
        let side = if plan.lid_right { 1.0 } else { -1.0 };
        let (x, y) = dragged((side * 40.0, -95.0), 0.3, 210.0, secs);
        let flip = (at / 110) % 2 == 1;
        let fading = (secs - 0.7).max(0.0) / 0.3;
        let gone = |x: i32, y: i32| specked(plan.seed ^ 0x5, x, y, fading);
        let lid = (x.round() as i32, top as i32 + y.round() as i32);
        wrapped.draw(&mut canvas, (top, under), (0, wide), lid, flip, false, gone);
        // (One with no edge of its own along its foot, cut from the rest of
        // a round present, is given one.)
        let foot: Vec<usize> = (0..wide)
            .filter(|x| wrapped.at(*x, under - 1).is_some())
            .collect();
        let edged = (foot.iter()).all(|x| wrapped.at(*x, under - 1) == Some(OUTLINE));
        if !edged {
            let row = if flip {
                lid.1 - 1
            } else {
                lid.1 + (under - top) as i32
            };
            for x in foot {
                let at = (lid.0 + x as i32, row);
                if !gone(at.0, at.1) {
                    let [r, g, b] = OUTLINE;
                    canvas.put_presents(at.0, at.1, [r, g, b, 0xff]);
                }
            }
        }
        if secs < 0.6 {
            let half = wide / 2;
            for (columns, way) in [((0, half), -1.0), ((half, wide), 1.0)] {
                let (x, y) = dragged((way * 36.0 + side * 6.0, -55.0), 0.6, 190.0, secs);
                let mirror = (at / 150) % 2 == 1;
                let gone =
                    |x: i32, y: i32| specked(plan.seed ^ 0x6, x, y, (secs - 0.4).max(0.0) / 0.2);
                wrapped.draw(
                    &mut canvas,
                    (0, top),
                    columns,
                    (way as i32 + x.round() as i32, y.round() as i32),
                    false,
                    mirror,
                    gone,
                );
            }
        }
    }
    if t >= BURSTS {
        burst(&mut canvas, plan, wrapped.ribbon, t - BURSTS, (MIDDLE, rim));
    }
    if let Some(pose) = pose.as_ref().filter(|_| out) {
        draw_gift(&mut canvas, gift, pose, plan.seed);
    }
    let (gift_wide, gift_high) = gift.size();
    let (gift_wide, gift_high) = (gift_wide as i32, gift_high as i32);
    // With the shine, twinkles at its corners one after another.
    if plan.flourish == Flourish::Shine
        && t < going
        && let Some(pose) = &pose
        && let Some(at) = in_span(t, FLOURISH)
    {
        let corners = [
            (pose.x - 1, pose.bottom - gift_high),
            (pose.x + gift_wide, pose.bottom - gift_high + 1),
            (pose.x + gift_wide, pose.bottom - 2),
            (pose.x - 1, pose.bottom - 3),
        ];
        for (index, corner) in corners.into_iter().enumerate() {
            let p = (at as f64 - index as f64 * 70.0) / 200.0;
            if let Some(size) = twinkled(p) {
                twinkle(
                    &mut canvas,
                    corner,
                    size,
                    if index % 2 == 0 { GOLD } else { WHITE },
                );
            }
        }
    }
    // Beside it while it waits, now and then, a twinkle.
    if t >= SETTLED
        && t < going
        && let Some(pose) = &pose
    {
        let round = (t - SETTLED) / ROUND;
        let within = (t - SETTLED) % ROUND;
        if let Some(at) = in_span(within, TWINKLE_IN_ROUND)
            && let Some(size) =
                twinkled(at as f64 / (TWINKLE_IN_ROUND.1 - TWINKLE_IN_ROUND.0) as f64)
        {
            let corner = (draw(plan.seed, round as i64, 0x7a) * 4.0) as i32;
            let (x, y) = match corner {
                0 => (pose.x - 2, pose.bottom - gift_high - 1),
                1 => (pose.x + gift_wide + 1, pose.bottom - gift_high + 2),
                2 => (pose.x - 2, pose.bottom - 3),
                _ => (pose.x + gift_wide + 1, pose.bottom - gift_high / 2),
            };
            twinkle(&mut canvas, (x, y), size, GOLD);
        }
    }
    // And twinkles as it goes, or a puff.
    if t >= going {
        let p = (t - going) as f64 / GOING_MS as f64;
        let middle = pose.as_ref().map_or((MIDDLE, rim - 8), |pose| {
            (pose.x + gift_wide / 2, pose.bottom - gift_high / 2)
        });
        match plan.going {
            Going::Puff => {
                let frame = ((p - 0.15) / 0.85 * 3.0).floor();
                if (0.0..3.0).contains(&frame) {
                    stamp(&mut canvas, &PUFF[frame as usize], middle, WHITE, false);
                }
            }
            _ => {
                for i in 0..6 {
                    let start = 0.1 * i as f64;
                    if let Some(size) = twinkled((p - start) / 0.45) {
                        let at = (
                            middle.0
                                + ((draw(plan.seed, i, 0x8a) - 0.5) * f64::from(gift_wide)) as i32,
                            middle.1
                                + ((draw(plan.seed, i, 0x8b) - 0.5) * f64::from(gift_high)) as i32,
                        );
                        twinkle(&mut canvas, at, size, if i % 2 == 0 { GOLD } else { WHITE });
                    }
                }
            }
        }
    }
    let shown = pose.as_ref().filter(|_| t >= NAMED && t < going);
    let tag = shown.map(|pose| {
        let pops =
            in_span(t, (NAMED, NAMED + 150)).map_or(0.0, |at| 2.0 * (1.0 - at as f64 / 150.0));
        (
            (pose.x + gift_wide / 2) as f32,
            (pose.bottom + 1) as f32 + pops as f32,
        )
    });
    let clickable = pose.as_ref().filter(|_| t >= OUT && t < going).map(|pose| {
        (
            pose.x,
            pose.bottom - gift_high,
            pose.x + gift_wide,
            pose.bottom,
        )
    });
    Some(Frame {
        rgba: canvas.rgba,
        tag,
        gift: clickable,
    })
}

/// The longest name written on one line of a tag; a longer one with a
/// space in it is written on two, broken where the longer line is
/// shortest.
const ONE_LINE: usize = 10;

/// The lines of a gift's name on its tag, in capitals.
fn tag_lines(gift: usize) -> Vec<String> {
    let name = GIFTS[gift % GIFTS.len()].name.to_uppercase();
    if name.chars().count() <= ONE_LINE {
        return vec![name];
    }
    let spaces = name.match_indices(' ').map(|(at, _)| at);
    let best = spaces.min_by_key(|at| (*at).max(name.len() - at - 1));
    match best {
        Some(at) => vec![name[..at].to_owned(), name[at + 1..].to_owned()],
        None => vec![name],
    }
}

/// How large the tag with a gift's name is, in its own pixels.
pub fn tag_size(gift: usize) -> (usize, usize) {
    let lines = tag_lines(gift);
    let longest = lines
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(1);
    (longest * 4 - 1 + 4, 3 + lines.len() * 6)
}

/// "NEW" beside the tag of a gift opened for the first time: how large
/// it is in the tag's pixels.
const BADGE: (usize, usize) = (15, 9);

/// How far along the glint across "NEW" is at a moment: 0 for none, and
/// then a step at a time. It glints when the gift does as it is named,
/// and each round while it waits, so it is drawn again only when the
/// opening's picture is (see `moment`).
pub fn badge_glint(since: Duration, sent: Option<Duration>) -> u64 {
    let Some(part) = part(since, sent) else {
        return 0;
    };
    let t = ms(since);
    let named = in_span(t, (NAMED, NAMED + GLINT_MS));
    let waiting = (part == Part::Waiting)
        .then(|| in_span((t - SETTLED) % ROUND, GLINT_IN_ROUND))
        .flatten();
    match (part, named.or(waiting)) {
        (Part::Going, _) | (_, None) => 0,
        (_, Some(at)) => 1 + at / GLINT_STEP,
    }
}

/// The tag with a gift's name on it, as drawn.
pub struct Tag {
    pub wide: usize,
    pub high: usize,
    /// How wide the plate with the name is: the tag's middle is its
    /// middle, and "NEW" is beside it on its right.
    pub plate: usize,
    pub rgba: Vec<u8>,
}

/// The tag with a gift's name on it: the name in capitals, on one line or
/// two, each in the middle, white on a dark plate with a gold edge and
/// round corners, as RGBA. For one opened for the first time (`new`, how
/// far its glint is along: see `badge_glint`), "NEW" in a red flag at the
/// plate's top right, over its edge.
pub fn tag(gift: usize, new: Option<u64>) -> Tag {
    let (plate, high) = tag_size(gift);
    let wide = plate + new.map_or(0, |_| BADGE.0 - 1);
    let mut rgba = vec![0u8; wide * high * 4];
    let mut put = |x: usize, y: usize, [r, g, b]: [u8; 3]| {
        rgba[(y * wide + x) * 4..][..4].copy_from_slice(&[r, g, b, 0xff]);
    };
    let letter =
        |put: &mut dyn FnMut(usize, usize, [u8; 3]), ch: char, (x0, y0): (usize, usize)| {
            if let Some((_, rows)) = art::LETTERS.iter().find(|(key, _)| *key == ch) {
                for (y, row) in rows.iter().enumerate() {
                    for (x, key) in row.chars().enumerate() {
                        if key == 'w' {
                            put(x0 + x, y0 + y, WHITE);
                        }
                    }
                }
            }
        };
    for y in 0..high {
        for x in 0..plate {
            let edge_x = x == 0 || x == plate - 1;
            let edge_y = y == 0 || y == high - 1;
            if edge_x && edge_y {
                continue;
            }
            let back = [0x1b, 0x17, 0x26];
            put(x, y, if edge_x || edge_y { GOLD } else { back });
        }
    }
    for (line, text) in tag_lines(gift).iter().enumerate() {
        let indent = (plate - (text.chars().count() * 4 - 1)) / 2;
        for (index, ch) in text.chars().enumerate() {
            letter(&mut put, ch, (indent + index * 4, 2 + line * 6));
        }
    }
    if let Some(glint) = new {
        let left = plate - 1;
        let (w, h) = BADGE;
        let red = [0xd8, 0x3a, 0x3a];
        // A band of light across it, from its lower left up to its upper
        // right, a step at a time.
        let band = (glint > 0).then(|| (glint - 1) as usize * (w + h) / 9);
        for y in 0..h {
            for x in 0..w {
                let edge_x = x == 0 || x == w - 1;
                let edge_y = y == 0 || y == h - 1;
                if edge_x && edge_y {
                    continue;
                }
                let lit = band.is_some_and(|band| (x + (h - 1 - y)).abs_diff(band) <= 1);
                let rgb = match (edge_x || edge_y, lit) {
                    (true, false) => GOLD,
                    (true, true) => WHITE,
                    (false, false) => red,
                    (false, true) => [0xff, 0x9a, 0x8a],
                };
                put(left + x, y, rgb);
            }
        }
        for (index, ch) in "NEW".chars().enumerate() {
            letter(&mut put, ch, (left + 2 + index * 4, 2));
        }
    }
    Tag {
        wide,
        high,
        plate,
        rgba,
    }
}

#[cfg(test)]
mod pictures;

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    fn lit(frame: &Frame) -> usize {
        frame
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[3] != 0)
            .count()
    }

    #[test]
    fn it_opens_for_four_and_a_half_seconds_then_shows_the_gift_seven_more_and_goes() {
        assert_eq!(part(at(0), None), Some(Part::Shaking));
        assert_eq!(part(at(750), None), Some(Part::Opening));
        assert_eq!(part(at(1000), None), Some(Part::Rising));
        assert_eq!(part(at(2000), None), Some(Part::Out));
        assert_eq!(part(at(4499), None), Some(Part::Waiting));
        assert_eq!(part(at(11_499), None), Some(Part::Waiting));
        assert_eq!(part(at(11_500), None), Some(Part::Going));
        assert_eq!(part(at(12_299), None), Some(Part::Going));
        assert_eq!(part(at(12_300), None), None);
        assert_eq!(OPENING + Duration::from_secs(7), SHOWN);
        // Clicked away at five seconds, it goes then.
        assert_eq!(part(at(5000), Some(at(0))), Some(Part::Going));
        assert_eq!(part(at(5799), Some(at(799))), Some(Part::Going));
        assert_eq!(part(at(5800), Some(at(800))), None);
        let plan = Plan::new(1, 0, 0, None);
        assert!(frame(&plan, Room::default(), at(12_300), None).is_none());
        assert!(frame(&plan, Room::default(), at(5800), Some(at(800))).is_none());
    }

    #[test]
    fn the_same_seed_opens_the_same_way_and_ten_seeds_open_ten_ways() {
        let room = Room::default();
        let plan = Plan::new(42, 3, 7, None);
        for ms in (0..12_000).step_by(250) {
            let a = frame(&plan, room, at(ms), None).unwrap();
            let b = frame(&Plan::new(42, 3, 7, None), room, at(ms), None).unwrap();
            assert_eq!(a.rgba, b.rgba);
            assert_eq!((a.tag, a.gift), (b.tag, b.gift));
        }
        let plans: Vec<Plan> = (0..10).map(|seed| Plan::new(seed, 0, 0, None)).collect();
        let ways: std::collections::HashSet<String> = plans.iter().map(Plan::describe).collect();
        assert!(ways.len() >= 8, "{ways:?}");
        let bursts: std::collections::HashSet<&str> = (0..40)
            .map(|seed| Plan::new(seed, 0, 0, None).burst.name())
            .collect();
        assert!(bursts.len() >= 6, "{bursts:?}");
    }

    #[test]
    fn it_begins_as_the_present_lay_there_and_all_of_it_stays_that_size() {
        let foot = PRESENT_AT.1 as usize + present::HEIGHT * PRESENTS;
        assert_eq!(foot, FOOT as usize * GIFTS_OWN);
        for design in 0..present::DESIGNS {
            for seed in 0..12 {
                let plan = Plan::new(seed, design, 7, None);
                // At the click it is drawn just as it was at rest, glow and
                // all, where its picture stood: each of its pixels two units
                // of the canvas, and nothing else on it.
                let first = frame(&plan, Room::default(), at(0), None).unwrap();
                let lay = present::posed(design, Lying::STILL);
                for (index, px) in first.rgba.as_chunks::<4>().0.iter().enumerate() {
                    let (x, y) = ((index % WIDTH) as i32, (index / WIDTH) as i32);
                    let (x, y) = (x - PRESENT_AT.0, y - PRESENT_AT.1);
                    let side = PRESENTS as i32;
                    let (wide, high) = (present::WIDTH as i32, present::HEIGHT as i32);
                    let inside = x >= 0 && y >= 0 && x < wide * side && y < high * side;
                    let was = if inside {
                        let from = (y / side * wide + x / side) as usize * 4;
                        lay[from..from + 4].try_into().unwrap()
                    } else {
                        [0; 4]
                    };
                    assert_eq!(*px, was, "{design}: {x},{y}");
                }
                // As it shakes its foot is where it was or in the air over
                // that, and it is no wider than it leans.
                for ms in (0..700).step_by(25) {
                    let pose = shaken(plan.shake, ms);
                    assert!(pose.hop <= 6 && pose.lean.abs() <= 2, "{pose:?}");
                    let shaken = frame(&plan, Room::default(), at(ms), None).unwrap();
                    assert!(
                        shaken.rgba[foot * WIDTH * 4..]
                            .iter()
                            .all(|part| *part == 0)
                    );
                }
                // Its lid off, the box under it is as it was, to the pixel,
                // but for a little of the burst in front of it.
                let (mut solid, mut same) = (0, 0);
                let (_, under) = present::lid(design);
                let plain = present::picture(design, Shown::Whole);
                let open = frame(&plan, Room::default(), at(1600), None).unwrap();
                for y in under..present::HEIGHT {
                    for x in 0..present::WIDTH {
                        let was = &plain[(y * present::WIDTH + x) * 4..][..4];
                        if was[3] == 0 {
                            continue;
                        }
                        let row = PRESENT_AT.1 as usize + y * PRESENTS;
                        let column = PRESENT_AT.0 as usize + x * PRESENTS;
                        let is = &open.rgba[(row * WIDTH + column) * 4..][..4];
                        solid += 1;
                        same += usize::from(is == was);
                    }
                }
                assert!(same * 10 >= solid * 9, "{design}: {same} of {solid}");
            }
        }
    }

    #[test]
    fn every_burst_and_every_gift_draws_something_and_nothing_once_it_is_over() {
        let room = Room::default();
        for burst in Burst::ALL {
            let plan = Plan::new(9, 1, 2, Some(burst));
            // Its burst draws more than the box and gift alone do.
            let lit_at = |plan: &Plan, ms: u64| lit(&frame(plan, room, at(ms), None).unwrap());
            let quiet = (900..1500)
                .step_by(100)
                .map(|ms| lit_at(&plan, ms))
                .sum::<usize>();
            assert!(quiet > 0, "{burst:?}");
        }
        for (index, gift) in GIFTS.iter().enumerate() {
            let plan = Plan::new(index as u64, index % present::DESIGNS, index, None);
            let waiting = frame(&plan, room, at(6000), None).unwrap();
            let (wide, high) = gift.size();
            let solid = gift.rows.concat().chars().filter(|c| *c != '.').count();
            assert!(lit(&waiting) >= solid, "{}", gift.name);
            let (x0, y0, x1, y1) = waiting.gift.unwrap();
            assert_eq!(((x1 - x0) as usize, (y1 - y0) as usize), (wide, high));
            assert!(waiting.tag.is_some());
        }
    }

    #[test]
    fn it_asks_for_frames_while_things_move_and_only_a_few_while_it_waits() {
        assert_eq!(wants(at(100), None), Wants::Frames);
        assert_eq!(wants(at(2900), None), Wants::Frames);
        assert_eq!(wants(at(12_000), None), Wants::Frames);
        assert_eq!(wants(at(12_300), None), Wants::Nothing);
        // While it waits, a frame each time it bobs, glints or twinkles:
        // a few dozen over the seven seconds and more.
        let mut t = 3000;
        let mut frames = 0;
        while t < 11_500 {
            match wants(at(t), None) {
                Wants::At(next) => {
                    assert!(ms(next) > t);
                    t = ms(next);
                    frames += 1;
                }
                other => panic!("{other:?} at {t}"),
            }
        }
        assert!(frames < 80, "{frames}");
        // And each of those is a change: what is drawn does not change
        // between them.
        let plan = Plan::new(3, 2, 5, None);
        let room = Room::default();
        let mut t = 3000;
        while let Wants::At(next) = wants(at(t), None) {
            let next = ms(next);
            let first = frame(&plan, room, at(t), None).unwrap().rgba;
            for between in (t..next).step_by(11) {
                let rgba = frame(&plan, room, at(between), None).unwrap().rgba;
                assert!(rgba == first, "changed at {between} between {t} and {next}");
            }
            t = next;
        }
    }

    #[test]
    fn with_no_room_above_it_the_gift_comes_down_into_the_window_and_stays_in_sight() {
        for gift in 0..GIFTS.len() {
            for up in [12, 20, 40] {
                let room = Room {
                    up,
                    left: 8,
                    right: 1000,
                };
                let plan = Plan::new(5, 0, gift, None);
                let shown = frame(&plan, room, at(6000), None).unwrap();
                let (x0, y0, ..) = shown.gift.unwrap();
                assert!(y0 > FOOT - up, "{gift} {up}");
                assert!(x0 > MIDDLE - 8);
            }
        }
    }

    #[test]
    fn a_gift_can_be_clicked_away_only_once_it_is_out() {
        let plan = Plan::new(8, 4, 11, None);
        let room = Room::default();
        assert!(frame(&plan, room, at(1700), None).unwrap().gift.is_none());
        assert!(frame(&plan, room, CLICKABLE, None).unwrap().gift.is_some());
        assert!(frame(&plan, room, at(9000), None).unwrap().gift.is_some());
        // Going, it is not there to click.
        assert!(
            frame(&plan, room, at(9000), Some(at(10)))
                .unwrap()
                .gift
                .is_none()
        );
    }

    #[test]
    fn every_tag_spells_its_gift_in_letters_there_are() {
        for (index, gift) in GIFTS.iter().enumerate() {
            for letter in gift.name.to_uppercase().chars() {
                assert!(
                    letter == ' ' || art::LETTERS.iter().any(|(key, _)| *key == letter),
                    "{letter}"
                );
            }
            let (wide, high) = tag_size(index);
            let plain = tag(index, None);
            assert_eq!((plain.wide, plain.high, plain.plate), (wide, high, wide));
            assert_eq!(plain.rgba.len(), wide * high * 4);
            let new = tag(index, Some(0));
            assert_eq!((new.wide, new.high, new.plate), (wide + 14, high, wide));
            // The name is the same with "NEW" beside it.
            for y in 0..high {
                assert_eq!(
                    plain.rgba[y * wide * 4..][..(wide - 1) * 4],
                    new.rgba[y * new.wide * 4..][..(wide - 1) * 4]
                );
            }
            assert_ne!(tag(index, Some(5)).rgba, new.rgba);
            // A long name goes on two lines, so that no tag is much wider
            // than the widest gift.
            assert!(wide <= 4 * ONE_LINE + 3, "{}", gift.name);
            assert!(high == 9 || high == 15);
        }
        let chocolates = super::super::named("box of chocolates").unwrap();
        assert_eq!(tag_lines(chocolates), ["BOX OF", "CHOCOLATES"]);
        assert_eq!(tag_lines(0), ["BICYCLE"]);
    }
}
