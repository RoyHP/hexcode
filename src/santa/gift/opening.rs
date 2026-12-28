//! What happens when a present is opened, from the click to the gift's
//! going. Everything here is worked out from the plan (the present's seed,
//! which wrapping it has and which gift it holds, and what that seed
//! chooses of the rest) and the time since the click, and, once the gift
//! has been clicked away, the time since that: nothing else is kept.
//!
//! It is drawn as one picture, the canvas, with the present standing where
//! it stood and as large as it was; and the gift's name on a small tag of
//! its own under the gift. The gift and all that bursts out with it have
//! pixels as large as the present's (two points), and all that is said
//! below of places and sizes is in those. A gift may well be larger than
//! the box it was in. In turn:
//!
//! - It rocks, or hops, or its lid rattles, as it did now and then as it
//!   lay there but more, with its glow swelling (0 to 0.7 s).
//! - Its bow comes undone, the two loops flying off either way, and the
//!   lid pops off and tumbles away; light streams up out of the box (0.7 s).
//! - A burst: confetti, sparkles, stars, a ring of light, streamers,
//!   hearts or snow (from 0.75 s, for a second or so).
//! - The gift rises out of the box, overshoots and settles, or shoots up
//!   and bounces down, or turns as it rises (0.8 to 1.75 s); from then on
//!   a click on it sends it away. One wider than the box is squeezed where
//!   it comes out of it, and springs to its own width over that.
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
//! One opened where it floated is opened in mid-air: its glow goes on under it
//! (`Plan::floats`), and its shadow becomes the gift's as the box falls away,
//! and is under that for as long as it is there (`shadow`).
//!
//! A parcel of Valentine's is opened by the same clock and in the same way (see
//! `valentine::parcels`): it is only its own box that opens, a letter whose
//! flap goes up or a bag that something comes up out of, with hearts more
//! often than not; and on the day all of it is at half price a second thing
//! comes out after the first (`Plan::second`).
//!
//! The gift may cover what is under it for those seconds, but as a present
//! does it keeps off a few things, the line being typed at above all (see
//! `Room::clear_of`): it comes to rest as near over its box as it can
//! clear of those as they are at the click, its tag as well, and only where
//! there is no such place near does it lie over them. Where there is too
//! little room above a present for its gift (one on the top edge of a
//! window, under the title bar), the gift does not rise but grows out of
//! the box, and comes down over it and its window rather than out of sight.

use std::time::Duration;

use super::{GIFTS, Gift, OUTLINE, art};
use crate::santa::chance;
use crate::santa::present::{self, Pose as Lying, Shown};
use crate::valentine::{
    self,
    parcels::Parcel,
    sweets::{SWEETS, Sweet},
};

/// How large the canvas is, in pixels as large as the present's.
pub const WIDTH: usize = 108;
pub const HEIGHT: usize = 196;
/// The row the present stands on (its picture's last is the one above),
/// and the column down its middle: with room above for a gift that comes to
/// rest higher up, and below for one that comes down over the window its
/// present lay on.
const FOOT: i32 = 116;
const MIDDLE: i32 = WIDTH as i32 / 2;
/// Where the present's own picture stands in it: its top-left corner.
pub const PRESENT_AT: (i32, i32) = (
    MIDDLE - present::WIDTH as i32 / 2,
    FOOT - present::HEIGHT as i32,
);

/// The same of any design: a parcel's picture is higher.
pub fn present_at(design: usize) -> (i32, i32) {
    (PRESENT_AT.0, FOOT - present::height(design) as i32)
}

/// When each part begins, in milliseconds after the click.
const POP: u64 = 700;
const BURSTS: u64 = 750;
const RISES: u64 = 800;
/// How long one takes to go aside, once it is out of a letter that opens to a side.
const ASIDE_MS: u64 = 360;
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
/// (So that it is there to be looked at for seven seconds, from its name on.)
const STAY_MS: u64 = NAMED + 7000 - OPENING_MS;
const GOING_MS: u64 = 800;

/// How long the opening is: the present is opening for so long.
pub const OPENING: Duration = Duration::from_millis(OPENING_MS);
/// How long after the click the gift goes by itself: the opening and the
/// while it is on show after it; and how long its going takes.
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
    /// something to hug, and with whatever comes in a parcel, and no snow then.
    fn weight(self, cuddly: bool, parcel: bool) -> f64 {
        match self {
            Burst::Hearts if parcel => 8.0,
            Burst::Snow if parcel => 0.0,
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
    /// Which gift, in `GIFTS`; or for a parcel, which thing in `SWEETS`.
    pub gift: usize,
    pub burst: Burst,
    shake: Shake,
    rise: Rise,
    flourish: Flourish,
    going: Going,
    /// Which way the lid flies.
    lid_right: bool,
    /// Whether the present floated: its glow goes on under its foot.
    pub floats: bool,
    /// Whether the pet is the shepherd, who is on his own valentine.
    pub dog: bool,
    /// Whether it is the second thing out of a parcel: the first has opened
    /// it.
    pub second: bool,
    /// How far to the right of the middle it comes to rest, there being two.
    pub beside: i32,
}

/// How far either side of the middle two things out of one parcel come to
/// rest, and how much further aside then at the most (see `ASIDE`).
pub const BESIDE: i32 = 20;
const ASIDE_OF_TWO: i32 = 14;

/// What comes out: its name, its picture, and the colours that is in.
#[derive(Clone, Copy)]
struct Thing {
    name: &'static str,
    rows: &'static [&'static str],
    colour: fn(char) -> Option<[u8; 3]>,
}

impl Thing {
    fn size(&self) -> (usize, usize) {
        (
            self.rows.first().map_or(0, |row| row.len()),
            self.rows.len(),
        )
    }
}

impl From<&Gift> for Thing {
    fn from(gift: &Gift) -> Thing {
        Thing {
            name: gift.name,
            rows: gift.rows,
            colour: super::colour,
        }
    }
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
        let parcel = present::parcel_of(design).is_some();
        let (gift, cuddly) = if parcel {
            (gift % SWEETS.len(), false)
        } else {
            let gift = gift % GIFTS.len();
            (gift, GIFTS[gift].cuddly)
        };
        let shakes = [Shake::Wobble, Shake::Hops, Shake::Rattle];
        let burst = burst.unwrap_or_else(|| {
            let total: f64 = Burst::ALL.iter().map(|b| b.weight(cuddly, parcel)).sum();
            let mut left = draw(seed, 0, 0xb5) * total;
            Burst::ALL
                .into_iter()
                .find(|burst| {
                    left -= burst.weight(cuddly, parcel);
                    left < 0.0
                })
                .unwrap_or(Burst::Confetti)
        });
        Plan {
            seed,
            design: if parcel {
                design
            } else {
                design % present::DESIGNS
            },
            gift,
            burst,
            // (A parcel has no lid to rattle.)
            shake: one_of(seed, 0xa1, &shakes[..if parcel { 2 } else { 3 }]),
            rise: one_of(seed, 0xa2, &[Rise::Overshoot, Rise::Bounce, Rise::Turning]),
            flourish: one_of(
                seed,
                0xa3,
                &[Flourish::Turn, Flourish::Hop, Flourish::Shine],
            ),
            going: one_of(seed, 0xa4, &[Going::Twinkle, Going::FloatUp, Going::Puff]),
            lid_right: draw(seed, 0, 0xa5) < 0.5,
            floats: false,
            dog: false,
            second: false,
            beside: 0,
        }
    }

    /// Which parcel is opened, if it is one and no present.
    fn parcel(&self) -> Option<Parcel> {
        present::parcel_of(self.design)
    }

    /// What is in it, if it is a parcel.
    pub fn sweet(&self) -> Option<&'static Sweet> {
        self.parcel().map(|_| &SWEETS[self.gift])
    }

    fn gift(&self) -> Thing {
        match self.sweet() {
            Some(sweet) => Thing {
                name: sweet.called(self.dog),
                rows: sweet.rows(self.dog),
                colour: |key| valentine::colour(key as u8),
            },
            None => (&GIFTS[self.gift]).into(),
        }
    }

    /// What it is called that is in it.
    pub fn name(&self) -> &'static str {
        self.gift().name
    }

    /// For diagnostics: the choices it was made with.
    pub fn describe(&self) -> String {
        format!(
            "gift={} burst={} shake={:?} rise={:?} then={:?} going={:?}",
            self.name().replace(' ', "-"),
            self.burst.name(),
            self.shake,
            self.rise,
            self.flourish,
            self.going,
        )
        .to_lowercase()
    }
}

/// How much room there is about the present in the window, from the middle
/// of its foot: up to the window's top, down to its bottom, and to either
/// side. The gift is kept within it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    pub up: i32,
    pub down: i32,
    pub left: i32,
    pub right: i32,
    /// How far from its place over the box the gift comes to rest, across
    /// and down, to be clear of what it is to keep off (see `clear_of`).
    pub aside: (i32, i32),
}

impl Default for Room {
    fn default() -> Self {
        Room {
            up: 1000,
            down: 1000,
            left: 1000,
            right: 1000,
            aside: (0, 0),
        }
    }
}

/// A part of the window: its first column and row and those after its
/// last, from the middle of the present's foot.
pub type Area = (i32, i32, i32, i32);

/// How far aside of its place over the box a gift comes to rest at most
/// to be clear of something: across, up and down.
const ASIDE: (i32, i32, i32) = (24, 60, 60);

impl Room {
    /// The same room, with the gift's resting place moved as little as
    /// will have it and its tag clear of all of `never` (what a present is
    /// never over, the line being typed at above all) and of `gifts` (the
    /// other gifts there are and their tags). Where no place near is clear
    /// of both, it is clear of `never` at least, and over the other gifts as
    /// little as can be. If nowhere near is clear even of `never`, only the
    /// other gifts count.
    pub fn clear_of(mut self, plan: &Plan, never: &[Area], gifts: &[Area]) -> Room {
        self.aside = (0, 0);
        let rests = resting(plan, self);
        let at = |(dx, dy): (i32, i32)| {
            rests.map(|(x0, y0, x1, y1)| (x0 + dx, y0 + dy, x1 + dx, y1 + dy))
        };
        // (Moved, it is still wholly in the window, its tag too, and on the
        // canvas, with room above it for its bounces.)
        let within = |place: &(i32, i32)| {
            let [gift, tag] = at(*place);
            *place == (0, 0)
                || gift.0 > -self.left
                    && gift.2 < self.right
                    && gift.1 > -self.up.min(FOOT - BOUNCES)
                    && gift.3 <= HEIGHT as i32 - FOOT
                    && tag.3 <= self.down
        };
        // How much of what there is it would lie over, in pixels.
        let over = |place: (i32, i32), there: &[Area]| -> i32 {
            let shared = |a: &Area, b: &Area| {
                let (wide, high) = (a.2.min(b.2) - a.0.max(b.0), a.3.min(b.3) - a.1.max(b.1));
                wide.max(0) * high.max(0)
            };
            let own = at(place);
            (there.iter())
                .map(|there| own.iter().map(|own| shared(own, there)).sum::<i32>())
                .sum()
        };
        let (across, up, down) = ASIDE;
        let across = if plan.beside == 0 {
            across
        } else {
            ASIDE_OF_TWO
        };
        self.aside = (-across..=across)
            .flat_map(|dx| (-up..=down).map(move |dy| (dx, dy)))
            .filter(within)
            .min_by_key(|place| {
                let (dx, dy) = *place;
                (
                    over(*place, never) > 0,
                    over(*place, gifts),
                    dx * dx + dy * dy,
                )
            })
            .unwrap_or((0, 0));
        self
    }
}

/// Where the gift is once it is out, and its tag with "NEW" beside it: all
/// that it takes up as it waits.
pub fn resting(plan: &Plan, room: Room) -> [Area; 2] {
    let thing = plan.gift();
    let (wide, high) = thing.size();
    let (wide, high) = (wide as i32, high as i32);
    let (x, bottom) = gift_home(plan, room, rim_of(plan.design));
    let (x, bottom) = (x - MIDDLE, bottom - FOOT);
    let (plate, tall) = name_tag_size(thing.name);
    let left = x + wide / 2 - plate as i32 / 2;
    [
        (x, bottom - high - BOBS, x + wide, bottom),
        (
            left,
            bottom,
            left + (plate + BADGE.0) as i32,
            bottom + 1 + tall as i32,
        ),
    ]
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

/// One picture of an opening: the canvas, `WIDTH` by `HEIGHT` RGBA; how far
/// below its place the tag with the gift's name is, if it is shown (it
/// comes up into its place and stays there, however the gift hops over it:
/// see `resting`); and where the gift is, if a click on it now sends it
/// away (its first column and row, and those after its last).
pub struct Frame {
    pub rgba: Vec<u8>,
    pub tag: Option<f32>,
    pub gift: Option<(i32, i32, i32, i32)>,
    /// How far the gift is above where it comes to rest, and how much of it
    /// is there: all, until it goes.
    pub up: i32,
    pub left: f32,
}

struct Canvas {
    rgba: Vec<u8>,
    /// The row from which down nothing is put: for the gift, while it is
    /// still in the box.
    clip: i32,
    /// Where the picture begins of what is opened.
    corner: (i32, i32),
}

impl Canvas {
    fn new() -> Canvas {
        Canvas {
            corner: PRESENT_AT,
            rgba: vec![0; WIDTH * HEIGHT * 4],
            clip: HEIGHT as i32,
        }
    }

    fn put(&mut self, x: i32, y: i32, [r, g, b]: [u8; 3]) {
        self.put_rgba(x, y, [r, g, b, 0xff]);
    }

    fn put_rgba(&mut self, x: i32, y: i32, rgba: [u8; 4]) {
        if (0..WIDTH as i32).contains(&x) && (0..self.clip).contains(&y) {
            let at = (y as usize * WIDTH + x as usize) * 4;
            self.rgba[at..at + 4].copy_from_slice(&rgba);
        }
    }

    /// Put so many pixels across and down, the first of them there.
    fn fill(&mut self, (x, y): (i32, i32), (wide, high): (i32, i32), rgb: [u8; 3]) {
        for row in y..y + high {
            for column in x..x + wide {
                self.put(column, row, rgb);
            }
        }
    }

    /// Put a pixel by its place in the present's picture as that stood.
    fn put_presents(&mut self, x: i32, y: i32, rgba: [u8; 4]) {
        self.put_rgba(self.corner.0 + x, self.corner.1 + y, rgba);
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
    [0, 1, BOBS, 1][(within / (ROUND / 4)) as usize % 4]
}

/// How far up it bobs, and how far above its place it is before it
/// bounces down to that.
const BOBS: i32 = 2;
const BOUNCES: i32 = 12;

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

/// Paint a small twinkle: a dot, a cross, and larger crosses with a white
/// heart.
fn twinkle(canvas: &mut Canvas, (x, y): (i32, i32), size: i32, arm: [u8; 3]) {
    let white = size - 2;
    canvas.put(x, y, if white >= 0 { WHITE } else { arm });
    for reach in 1..=size {
        let rgb = if reach <= white { WHITE } else { arm };
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            canvas.put(x + dx * reach, y + dy * reach, rgb);
        }
    }
}

/// The size a twinkle has so far through its life of six steps.
fn twinkled(p: f64) -> Option<i32> {
    (0.0..1.0)
        .contains(&p)
        .then(|| [0, 1, 3, 3, 2, 1][(p * 6.0) as usize])
}

const STAR: [&str; 7] = [
    "...y...", "...y...", "yyywyyy", ".ywwwy.", "..ywy..", ".yy.yy.", ".y...y.",
];
const HEART: [&str; 6] = [
    ".rr.rr.", "rwwrrrr", "rwrrrrr", ".rrrrr.", "..rrr..", "...r...",
];
const PUFF: [[&str; 15]; 3] = [
    [
        "...................",
        "...................",
        "...................",
        ".......ccccc.......",
        "......cwwwwwc......",
        ".....cwwwwwwwc.....",
        "....cwwwwwwwwwc....",
        "....cwwwwwwwwwc....",
        "....cwwwwwwwwwc....",
        ".....cwwwwwwwc.....",
        "......cwwwwwc......",
        ".......ccccc.......",
        "...................",
        "...................",
        "...................",
    ],
    [
        ".....ccc...ccc.....",
        "...ccwwwc.cwwwcc...",
        "..cwwwwwwcwwwwwwc..",
        ".cwwwwwwwwwwwwwwwc.",
        ".cwwwwwwwwwwwwwwwc.",
        "cwwwwwwwwwwwwwwwwwc",
        "cwwwwwwwwwwwwwwwwwc",
        ".cwwwwwwwwwwwwwwwc.",
        "..cwwwwwwwwwwwwwc..",
        ".cwwwwwwwwwwwwwwwc.",
        ".cwwwwwwcwwcwwwwwc.",
        "..cwwwwc.cc.cwwwc..",
        "...cccc......ccc...",
        "...................",
        "...................",
    ],
    [
        "...cc.........cc...",
        "..cwwc........cwc..",
        "..cwwc..w......c...",
        "...cc..............",
        "................w..",
        "cc...............cc",
        "wc........w......cw",
        "c.................c",
        "...w...............",
        ".............w.....",
        "..cc............c..",
        ".cwwc....w.....cwc.",
        "..cc...........cc..",
        "......cc...........",
        "......cwc...cc.....",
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
                let speed = 67.0 + 83.0 * r(i, 3);
                let (vx, vy) = (angle.cos() * speed, angle.sin() * speed);
                let (x, y) = dragged((vx, vy), 2.2, 105.0, secs);
                let x = x + (secs * 9.0 + r(i, 4) * 6.0).sin() * 2.2;
                let rgb = if i % 5 == 0 {
                    ribbon
                } else {
                    CONFETTI[i % CONFETTI.len()]
                };
                let at = (x0 + x.round() as i32, y0 + y.round() as i32);
                let turned = ((secs * 10.0 + r(i, 5) * 3.0) as usize) % 3;
                canvas.fill(at, [(3, 2), (2, 3), (2, 2)][turned], rgb);
            }
        }
        Burst::Sparkles => {
            for i in 0..14 {
                let start = 0.04 * i as f64 + 0.1 * r(i, 1);
                let angle = std::f64::consts::TAU * (i as f64 / 14.0 + 0.05 * r(i, 2));
                let reach = 14.0 + 22.0 * r(i, 3);
                let at = (
                    x0 + (angle.cos() * reach).round() as i32,
                    y0 - 6 + (angle.sin() * reach * 0.8).round() as i32,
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
                let reach = (22.0 + 14.0 * r(i, 3)) * (1.0 - (-4.0 * secs).exp());
                let at = (
                    x0 + (angle.cos() * reach).round() as i32,
                    y0 - 5 + (angle.sin() * reach).round() as i32 + (secs * secs * 9.0) as i32,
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
                let reach = 3.0 + 33.0 * ease_out(p);
                let steps = (reach * 7.0) as usize + 8;
                for step in 0..steps {
                    let angle = std::f64::consts::TAU * step as f64 / steps as f64;
                    let at = (
                        x0 + (angle.cos() * reach).round() as i32,
                        y0 - 5 + (angle.sin() * reach * 0.75).round() as i32,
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
                    for along in 0..3 {
                        let reach = 9.0 + 27.0 * ease_out(p) + along as f64;
                        canvas.put(
                            x0 + (angle.cos() * reach).round() as i32,
                            y0 - 5 + (angle.sin() * reach * 0.75).round() as i32,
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
                let vx = side * (15.0 + 39.0 * r(i, 1));
                let vy = -(90.0 + 52.0 * r(i, 2));
                let colours = [CONFETTI[i % CONFETTI.len()], WHITE];
                let long = if secs > life - 0.4 {
                    ((life - secs) / 0.4 * 36.0) as usize
                } else {
                    36
                };
                for k in 0..long {
                    let then = secs - 0.0133 * k as f64;
                    if then < 0.0 {
                        break;
                    }
                    let (x, y) = dragged((vx, vy), 2.0, 67.0, then);
                    let curl = (then * 11.0 + i as f64).sin() * 3.7;
                    let at = (x0 + (x + curl).round() as i32, y0 + y.round() as i32);
                    let rgb = colours[usize::from((k / 5) % 4 == 3)];
                    // (Where it faces this way it is wider.)
                    let facing = (then * 11.0 + i as f64).cos() > 0.0;
                    canvas.fill(at, (2 + i32::from(facing), 2), rgb);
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
                let x = (r(i, 1) - 0.5) * 34.0 + (along * 5.0 + i as f64).sin() * 3.0;
                let y = -6.0 - along * 33.0;
                let at = (x0 + x.round() as i32, y0 + y.round() as i32);
                if p > 0.8 {
                    twinkle(canvas, at, 1, [0xee, 0x6f, 0x8c]);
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
                let speed = 45.0 + 45.0 * r(i, 3);
                let (vx, vy) = (angle.cos() * speed, angle.sin() * speed - 37.0);
                let (x, y) = dragged((vx, vy), 3.0, 21.0, secs);
                let sway = (secs * 4.0 + i as f64).sin() * 2.2;
                let at = (x0 + (x + sway).round() as i32, y0 - 5 + y.round() as i32);
                match i % 3 {
                    0 if secs < life - 0.3 => {
                        twinkle(canvas, at, 2, PALE);
                        for (dx, dy) in [(1, 1), (-1, 1), (1, -1), (-1, -1)] {
                            canvas.put(at.0 + dx, at.1 + dy, PALE);
                        }
                    }
                    1 => canvas.fill(at, (2, 2), WHITE),
                    _ => canvas.put(at.0, at.1, WHITE),
                }
            }
        }
    }
}

/// How far something thrown at a speed has gone after so long, slowed by
/// the air (`drag`) and pulled down (`fall`), in pixels.
pub fn dragged((vx, vy): (f64, f64), drag: f64, fall: f64, secs: f64) -> (f64, f64) {
    let held = (1.0 - (-drag * secs).exp()) / drag;
    (vx * held, vy * held + fall / drag * (secs - held))
}

/// Where the gift is and how it is drawn at a moment.
struct Pose {
    /// Its first column, and the row after its last, at its full size.
    x: i32,
    bottom: i32,
    /// How large it is drawn, 1 being as it is, about the middle of its
    /// foot.
    size: f64,
    /// How wide it is drawn, from 1 (as it is) through 0 to -1 (turned
    /// round, its back as its front turned over).
    turn: f64,
    /// The box it is still in, of which it is seen from the rim up.
    inside: Option<Mouth>,
    /// How much of it is gone.
    gone: f64,
    /// Where a glint is crossing it, if one is.
    glint: Option<i32>,
}

/// The opening of a box: the row of its rim, and how wide it is.
#[derive(Clone, Copy)]
struct Mouth {
    rim: i32,
    wide: f64,
}

/// How far above the rim a gift that is coming out has all its own width.
const SPRINGS: f64 = 14.0;

impl Mouth {
    fn of(wrapped: &Wrapped, design: usize) -> Mouth {
        let solid = (0..present::WIDTH).filter(|x| wrapped.at(*x, wrapped.lid.1).is_some());
        Mouth {
            rim: rim_of(design),
            wide: solid.count() as f64 - 2.0,
        }
    }

    /// How wide a gift is at a row that would be `wide` there, its bottom
    /// row so far down: squeezed to the opening at the rim, and springing
    /// to its own width above it, sooner the less of it is still inside.
    fn squeezed(&self, wide: f64, row: i32, (bottom, high): (i32, i32)) -> f64 {
        let inside = (f64::from(bottom - self.rim) / f64::from(high)).clamp(0.0, 1.0);
        let over = f64::from(self.rim - row) / (SPRINGS * inside.sqrt()).max(0.1);
        let over = over.clamp(0.0, 1.0);
        let free = over * over * (3.0 - 2.0 * over);
        wide.min(self.wide + (wide - self.wide).max(0.0) * free)
    }
}

fn draw_gift(canvas: &mut Canvas, gift: Thing, pose: &Pose, seed: u64) {
    let (wide, high) = gift.size();
    let (wide, high) = (wide as i32, high as i32);
    // (The picture's own column or row for one of so many drawn.)
    let from = |at: i32, drawn: i32, own: i32| {
        let from = (f64::from(at) + 0.5) * f64::from(own) / f64::from(drawn);
        (from as i32).clamp(0, own - 1)
    };
    let tall = ((f64::from(high) * pose.size).round() as i32).max(1);
    for row in 0..tall {
        let y = pose.bottom - tall + row;
        let mut across = f64::from(wide) * pose.size * pose.turn.abs();
        if let Some(mouth) = &pose.inside {
            across = mouth.squeezed(across, y, (pose.bottom, high));
        }
        let drawn = (across.round() as i32).max(1);
        let left = pose.x + (wide - drawn).div_euclid(2);
        let own = from(row, tall, high);
        let line = gift.rows[own as usize].as_bytes();
        for column in 0..drawn {
            let mut key = from(column, drawn, wide);
            if pose.turn < 0.0 {
                key = wide - 1 - key;
            }
            let Some(mut rgb) = (gift.colour)(char::from(line[key as usize])) else {
                continue;
            };
            if specked(seed ^ 0x9, column, row, pose.gone) {
                continue;
            }
            if let Some(band) = pose.glint
                && rgb != OUTLINE
            {
                let at = column + row - band;
                if (0..3).contains(&at) {
                    rgb = WHITE;
                } else if at == 3 || at == -1 {
                    rgb = rgb.map(|c| ((u16::from(c) + 255) / 2) as u8);
                }
            }
            canvas.put(left + column, y, rgb);
        }
    }
}

/// The shadow under what was opened in mid-air, in the present's pixels from
/// the middle of the present's foot: the middle of its picture's top edge, how
/// wide it is, and how strong.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shade {
    pub middle: f32,
    pub top: f32,
    pub wide: f32,
    pub strong: f32,
}

/// How far under a gift its shadow is at the least, and how much narrower
/// than the gift, in the present's pixels.
const SHADE_UNDER: f32 = 6.0;
const SHADE_LESS: f32 = 2.0;

/// The shadow so long after the click, given the present's as it was then
/// (`was`), where the gift's name is (`name`), and how far above its place the
/// gift is now and how much of it is there (see `Frame`). It is the present's
/// until its box falls away, and as that does it becomes the gift's: under
/// that where it rests, and under its name where that is in between; a little
/// narrower as the gift goes up, and gone as it goes.
pub fn shadow(
    plan: &Plan,
    room: Room,
    was: Shade,
    name: Area,
    since: Duration,
    (up, left): (i32, f32),
) -> Shade {
    let (from, to) = BOX_GOES;
    let part = (ms(since).clamp(from, to) - from) as f32 / (to - from) as f32;
    let part = part * part * (3.0 - 2.0 * part);
    if part <= 0.0 {
        return was;
    }
    let [(x0, _, x1, bottom), _] = resting(plan, room);
    let wide = (x1 - x0) as f32 - SHADE_LESS;
    let mut own = Shade {
        middle: (x0 + x1) as f32 / 2.0,
        top: (bottom as f32 + SHADE_UNDER).max(was.top + room.aside.1 as f32),
        wide: (wide - 2.0 * up as f32).max(8.0),
        strong: 1.0 - up as f32 / present::NO_SHADOW,
    };
    let reach = present::SHADOW.0 as f32 / 2.0;
    let beside = own.middle + reach > name.0 as f32 && own.middle - reach < name.2 as f32;
    let high = present::SHADOW.1 as f32;
    if beside && own.top < name.3 as f32 && own.top + high > name.1 as f32 {
        own.top = name.3 as f32 + 1.0;
    }
    let between = |was: f32, is: f32| was + (is - was) * part;
    Shade {
        middle: between(was.middle, own.middle),
        top: between(was.top, own.top),
        wide: between(was.wide, own.wide).round(),
        strong: (between(was.strong, own.strong) * left).clamp(0.0, 1.0),
    }
}

/// The row of the open box's rim, by which present it was.
fn rim_of(design: usize) -> i32 {
    if let Some(parcel) = present::parcel_of(design) {
        return FOOT - parcel.mouth().0;
    }
    PRESENT_AT.1 + present::lid(design).1 as i32 - 1
}

/// The first column of the gift when it is out, and its bottom row (the
/// row after its last), given the rim of the box it came out of.
fn gift_home(plan: &Plan, room: Room, rim: i32) -> (i32, i32) {
    let (wide, high) = plan.gift().size();
    let (wide, high) = (wide as i32, high as i32);
    // (Room is kept for its bob, too.)
    let bottom = (rim - 3).max(highest(room) + high + BOBS);
    let mut x = MIDDLE + plan.beside - wide / 2;
    let (least, most) = (MIDDLE - room.left + 1, MIDDLE + room.right - 1 - wide);
    if least <= most {
        x = x.clamp(least, most);
    }
    (x + room.aside.0, bottom + room.aside.1)
}

/// The first row of the canvas that is in the window, with one to spare.
fn highest(room: Room) -> i32 {
    FOOT - room.up + 1
}

/// How far along a gift is on its way out so long after the click, the row it is over
/// then, and how it is turned, from the row it starts at to the one it comes to rest at.
fn risen(rise: Rise, t: u64, (start, home): (i32, i32)) -> (f64, i32, f64) {
    let between = |p: f64| start + (f64::from(home - start) * p).round() as i32;
    let span = |from: u64, to: u64| in_span(t, (from, to)).map(|at| at as f64 / (to - from) as f64);
    let (mut along, mut bottom, mut turn) = (1.0, home, 1.0);
    match rise {
        Rise::Overshoot => {
            if let Some(p) = span(RISES, 1500) {
                along = overshoot(p);
                bottom = between(along);
            } else if let Some(p) = span(1500, OUT) {
                bottom = home - (1.5 * (std::f64::consts::PI * p).sin()).round() as i32;
            }
        }
        Rise::Bounce => {
            let up = f64::from(BOUNCES);
            if let Some(p) = span(RISES, 1080) {
                along = ease_out(p);
                bottom = start + ((f64::from(home - start) - up) * along).round() as i32;
            } else if let Some(p) = span(1080, 1420) {
                bottom = home - (up * (1.0 - p * p)).round() as i32;
            } else if let Some(p) = span(1420, 1600) {
                bottom = home - (4.0 * 4.0 * p * (1.0 - p)).round() as i32;
            } else if let Some(p) = span(1600, OUT) {
                bottom = home - (1.5 * 4.0 * p * (1.0 - p)).round() as i32;
            }
        }
        Rise::Turning => {
            if let Some(p) = span(RISES, 1650) {
                along = ease_out(p);
                bottom = between(along);
                turn = (std::f64::consts::TAU * 2.0 * p).cos();
            }
        }
    }
    (along, bottom, turn)
}

/// The gift's pose so long after the click (`t`), or none: it is not out
/// yet, or it is gone.
fn gift_pose(plan: &Plan, room: Room, mouth: Mouth, t: u64, going: u64) -> Option<Pose> {
    if t < RISES || t >= going + GOING_MS {
        return None;
    }
    let (wide, high) = plan.gift().size();
    let (wide, high) = (wide as i32, high as i32);
    let rim = mouth.rim;
    let (x, home) = gift_home(plan, room, rim);
    // It rises out of the box from wholly in it; or where it comes to rest
    // too low for that, it grows out of it, in front of it; as it does out of
    // a box that lies on its back.
    let grows = home > rim || plan.parcel().is_some_and(Parcel::flat);
    let start = if grows { rim } else { rim + high };
    let mut pose = Pose {
        x,
        bottom: home,
        size: 1.0,
        turn: 1.0,
        inside: (t < BOX_GOES.0 && !grows).then_some(mouth),
        gone: 0.0,
        glint: None,
    };
    let span = |from: u64, to: u64| in_span(t, (from, to)).map(|at| at as f64 / (to - from) as f64);
    let along;
    (along, pose.bottom, pose.turn) = risen(plan.rise, t, (start, home));
    // It comes out in the middle of the box, whichever side of that it
    // comes to rest.
    let along = along.clamp(0.0, 1.0);
    let aside = plan.parcel().map_or(0, |parcel| parcel.mouth().2);
    // (Out of one that opens to a side it goes nowhere else before it is over
    // the rim: there is less room there than it takes. Then it goes there
    // by the clock, as it has only a few rows left to rise.)
    let over = match aside != 0 && home < rim {
        true => {
            let up = |t: &u64| risen(plan.rise, *t, (start, home)).1 < rim;
            let from = (RISES..OUT).step_by(10).find(up).unwrap_or(OUT);
            let p = (t.saturating_sub(from) as f64 / ASIDE_MS as f64).min(1.0);
            p * p * (3.0 - 2.0 * p)
        }
        false => along,
    };
    let middle = MIDDLE + aside - wide / 2;
    pose.x = middle + (f64::from(x - middle) * over).round() as i32;
    if grows {
        pose.size = 0.15 + 0.85 * along;
        let tall = (f64::from(high) * pose.size).round() as i32;
        pose.bottom = pose.bottom.max(highest(room) + tall);
    }
    if let Some(p) = span(FLOURISH.0, FLOURISH.1) {
        match plan.flourish {
            Flourish::Turn => pose.turn = (std::f64::consts::TAU * p).cos(),
            Flourish::Hop => pose.bottom -= (6.0 * 4.0 * p * (1.0 - p)).round() as i32,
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
        let across = f64::from(wide + high) + 4.0;
        pose.glint = Some((p * across).round() as i32 - 3);
    }
    if t >= going {
        let p = (t - going) as f64 / GOING_MS as f64;
        match plan.going {
            Going::Twinkle => pose.gone = p,
            Going::FloatUp => {
                pose.gone = p;
                pose.bottom -= (18.0 * p * p).round() as i32;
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
    canvas.corner = present_at(plan.design);
    let parcel = plan.parcel();
    let wrapped = parcel.is_none().then(|| Wrapped::of(plan.design));
    let floats = plan.floats;
    let wide = present::WIDTH;
    let rim = rim_of(plan.design);
    let gift = plan.gift();
    let mouth = match (&wrapped, parcel) {
        (Some(wrapped), _) => Mouth::of(wrapped, plan.design),
        (None, parcel) => Mouth {
            rim,
            wide: parcel.map_or(0.0, |parcel| f64::from(parcel.mouth().1)),
        },
    };
    // Where the middle of the box's opening is.
    let open_at = MIDDLE + parcel.map_or(0, |parcel| parcel.mouth().2);
    let pose = gift_pose(plan, room, mouth, t, going);
    let (_, home) = gift_home(plan, room, rim);

    // Light streams up out of the open box, behind all the rest.
    if let Some(at) = in_span(t, (POP, POP + 450)).filter(|_| !plan.second) {
        let p = at as f64 / 450.0;
        let long = (24.0 * (std::f64::consts::PI * p).sin()).round() as i32;
        let rays = [
            (-7, GOLD),
            (-4, GOLD),
            (-1, WHITE),
            (0, WHITE),
            (3, GOLD),
            (6, GOLD),
        ];
        for (dx, rgb) in rays {
            let long = long * (8 - i32::abs(dx)) / 8;
            for up in 1..=long.max(i32::from(long > 0)) {
                if (up + dx) % 4 != 0 || rgb == WHITE {
                    canvas.put(open_at + dx, rim - up, rgb);
                }
            }
        }
    }
    // The gift is behind the box while it comes out of it, and in front
    // of all the rest once it is out.
    let coming_out = |canvas: &mut Canvas| {
        if let Some(pose) = pose.as_ref().filter(|pose| pose.inside.is_some()) {
            canvas.clip = rim + 1;
            draw_gift(canvas, gift, pose, plan.seed);
            canvas.clip = HEIGHT as i32;
        }
    };
    if parcel.is_none() {
        coming_out(&mut canvas);
    }
    if plan.second {
        // (The first has the parcel.)
    } else if t < POP {
        let lying = Lying {
            floats,
            ..shaken(plan.shake, t)
        };
        let lying = present::posed(plan.design, lying);
        for (at, px) in lying.as_chunks::<4>().0.iter().enumerate() {
            if *px != [0; 4] {
                canvas.put_presents((at % wide) as i32, (at / wide) as i32, *px);
            }
        }
    } else if let Some(parcel) = parcel {
        opened_parcel(&mut canvas, plan, parcel, t);
    } else if let Some(wrapped) = &wrapped
        && t < BOX_GOES.1
    {
        let ((_, under), high) = (wrapped.lid, present::HEIGHT);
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
    if parcel.is_some() {
        coming_out(&mut canvas);
    }
    // The lid, and the two loops of the bow, flying off.
    if let Some(wrapped) = &wrapped
        && let Some(at) = in_span(t, (POP, POP + 1000))
    {
        let (top, under) = wrapped.lid;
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
    if t >= BURSTS && !plan.second {
        let ribbon = present::ribbon(plan.design);
        burst(&mut canvas, plan, ribbon, t - BURSTS, (open_at, rim));
    }
    if let Some(pose) = pose.as_ref().filter(|pose| pose.inside.is_none()) {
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
            (pose.x - 2, pose.bottom - gift_high),
            (pose.x + gift_wide, pose.bottom - gift_high + 2),
            (pose.x + gift_wide, pose.bottom - 3),
            (pose.x - 2, pose.bottom - 5),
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
                0 => (pose.x - 3, pose.bottom - gift_high - 1),
                1 => (pose.x + gift_wide + 2, pose.bottom - gift_high + 3),
                2 => (pose.x - 3, pose.bottom - 5),
                _ => (pose.x + gift_wide + 2, pose.bottom - gift_high / 2),
            };
            twinkle(&mut canvas, (x, y), size, GOLD);
        }
    }
    // And twinkles as it goes, or a puff.
    if t >= going {
        let p = (t - going) as f64 / GOING_MS as f64;
        let middle = pose.as_ref().map_or((MIDDLE, rim - 12), |pose| {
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
    let tag = (t >= NAMED && t < going).then(|| {
        in_span(t, (NAMED, NAMED + 150)).map_or(0.0, |at| 3.0 * (1.0 - at as f32 / 150.0))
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
        up: pose.as_ref().map_or(0, |pose| home - pose.bottom),
        left: pose.as_ref().map_or(0.0, |pose| 1.0 - pose.gone as f32),
    })
}

/// A parcel once it is open: as it is then, falling away in specks at the end,
/// and what comes off it, flying away as a present's lid does.
fn opened_parcel(canvas: &mut Canvas, plan: &Plan, parcel: Parcel, t: u64) {
    let mut draw = |rows: &[&str], (dx, dy): (i32, i32), flip: bool, seed: u64, part: f64| {
        let (wide, high) = (rows[0].len() as i32, rows.len() as i32);
        for (y, row) in rows.iter().enumerate() {
            let y = if flip { high - 1 - y as i32 } else { y as i32 };
            for (x, key) in row.bytes().enumerate() {
                let at = (MIDDLE - wide / 2 + x as i32, FOOT - high + y);
                if let Some(rgb) = valentine::colour(key)
                    && !specked(plan.seed ^ seed, at.0, at.1, part)
                {
                    canvas.put(at.0 + dx, at.1 + dy, rgb);
                }
            }
        }
    };
    if t < BOX_GOES.1 {
        let part = in_span(t, BOX_GOES).map_or(0.0, |at| at as f64);
        let part = part / (BOX_GOES.1 - BOX_GOES.0) as f64;
        draw(parcel.open(), (0, 0), false, 0x3, part);
    }
    if let Some(rows) = parcel.off()
        && let Some(at) = in_span(t, (POP, POP + 1000))
    {
        let secs = at as f64 / 1000.0;
        let side = if plan.lid_right { 1.0 } else { -1.0 };
        let (x, y) = dragged((side * 46.0, -105.0), 0.3, 210.0, secs);
        let flip = (at / 140) % 2 == 1;
        let fading = (secs - 0.7).max(0.0) / 0.3;
        let by = (x.round() as i32, y.round() as i32);
        draw(rows, by, flip, 0x5, fading);
    }
}

/// The longest name written on one line of a tag; a longer one with a
/// space in it is written on two, broken where the longer line is
/// shortest.
const ONE_LINE: usize = 10;

/// The lines of a gift's name on its tag, in capitals.
#[cfg(test)]
fn tag_lines(gift: usize) -> Vec<String> {
    lines_of(GIFTS[gift % GIFTS.len()].name)
}

/// The lines of a name on a tag, a gift's or a cookie's.
fn lines_of(name: &str) -> Vec<String> {
    let name = name.to_uppercase();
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
#[cfg(test)]
pub fn tag_size(gift: usize) -> (usize, usize) {
    name_tag_size(GIFTS[gift % GIFTS.len()].name)
}

/// The same of any name.
pub fn name_tag_size(name: &str) -> (usize, usize) {
    let lines = lines_of(name);
    let longest = lines
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(1);
    (longest * 4 - 1 + 4, 3 + lines.len() * 6)
}

/// "NEW" beside the tag of a gift opened for the first time: how large
/// it is in the tag's pixels.
pub const BADGE: (usize, usize) = (15, 9);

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

/// The same of a name that came up so long ago, and glints once.
pub fn first_glint(since: Duration) -> u64 {
    in_span(ms(since), (0, GLINT_MS)).map_or(0, |at| 1 + at / GLINT_STEP)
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
#[cfg(test)]
pub fn tag(gift: usize, new: Option<u64>) -> Tag {
    name_tag(GIFTS[gift % GIFTS.len()].name, new)
}

/// The same with any name on it.
pub fn name_tag(name: &str, new: Option<u64>) -> Tag {
    let (plate, high) = name_tag_size(name);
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
    for (line, text) in lines_of(name).iter().enumerate() {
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
pub mod pictures;

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    fn lit(frame: &Frame) -> usize {
        lit_in(&frame.rgba)
    }

    #[test]
    fn it_opens_and_then_shows_the_gift_for_seven_seconds_with_its_name_and_goes() {
        assert_eq!(part(at(0), None), Some(Part::Shaking));
        assert_eq!(part(at(750), None), Some(Part::Opening));
        assert_eq!(part(at(1000), None), Some(Part::Rising));
        assert_eq!(part(at(2000), None), Some(Part::Out));
        assert_eq!(part(at(4499), None), Some(Part::Waiting));
        assert_eq!(part(at(9_199), None), Some(Part::Waiting));
        assert_eq!(part(at(9_200), None), Some(Part::Going));
        assert_eq!(part(at(9_999), None), Some(Part::Going));
        assert_eq!(part(at(10_000), None), None);
        assert_eq!(NAMED_AT + Duration::from_secs(7), SHOWN);
        assert_eq!(SHOWN + GOES, at(10_000));
        // Clicked away at five seconds, it goes then.
        assert_eq!(part(at(5000), Some(at(0))), Some(Part::Going));
        assert_eq!(part(at(5799), Some(at(799))), Some(Part::Going));
        assert_eq!(part(at(5800), Some(at(800))), None);
        let plan = Plan::new(1, 0, 0, None);
        assert!(frame(&plan, Room::default(), at(10_000), None).is_none());
        assert!(frame(&plan, Room::default(), at(5800), Some(at(800))).is_none());
    }

    #[test]
    fn the_same_seed_opens_the_same_way_and_ten_seeds_open_ten_ways() {
        let room = Room::default();
        let plan = Plan::new(42, 3, 7, None);
        for ms in (0..10_000).step_by(250) {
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
        let foot = PRESENT_AT.1 as usize + present::HEIGHT;
        assert_eq!(foot, FOOT as usize);
        for design in 0..present::DESIGNS {
            for seed in 0..12 {
                let plan = Plan::new(seed, design, 7, None);
                // At the click it is drawn just as it was at rest, glow and
                // all, where its picture stood, and nothing else with it.
                let first = frame(&plan, Room::default(), at(0), None).unwrap();
                let lay = present::posed(design, Lying::STILL);
                for (index, px) in first.rgba.as_chunks::<4>().0.iter().enumerate() {
                    let (x, y) = ((index % WIDTH) as i32, (index / WIDTH) as i32);
                    let (x, y) = (x - PRESENT_AT.0, y - PRESENT_AT.1);
                    let (wide, high) = (present::WIDTH as i32, present::HEIGHT as i32);
                    let inside = x >= 0 && y >= 0 && x < wide && y < high;
                    let was = if inside {
                        let from = (y * wide + x) as usize * 4;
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
                        let row = PRESENT_AT.1 as usize + y;
                        let column = PRESENT_AT.0 as usize + x;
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
        assert_eq!(wants(at(9_700), None), Wants::Frames);
        assert_eq!(wants(at(10_000), None), Wants::Nothing);
        // While it waits, a frame each time it bobs, glints or twinkles:
        // a few dozen over the seconds it is there.
        let mut t = 3000;
        let mut frames = 0;
        while t < 9_200 {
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

    /// The gift alone at a moment, as the frame draws it.
    fn alone(plan: &Plan, room: Room, ms: u64) -> (Canvas, Option<Pose>) {
        let mut canvas = Canvas::new();
        let mouth = Mouth::of(&Wrapped::of(plan.design), plan.design);
        let pose = gift_pose(plan, room, mouth, ms, OPENING_MS + STAY_MS);
        if let Some(pose) = &pose {
            if pose.inside.is_some() {
                canvas.clip = mouth.rim + 1;
            }
            draw_gift(&mut canvas, plan.gift(), pose, plan.seed);
        }
        (canvas, pose)
    }

    /// The first and last column a row of a canvas has something in.
    fn across(canvas: &Canvas, row: i32) -> Option<(i32, i32)> {
        let row = &canvas.rgba.as_chunks::<4>().0[row as usize * WIDTH..][..WIDTH];
        let first = row.iter().position(|px| px[3] != 0)?;
        let last = row.iter().rposition(|px| px[3] != 0)?;
        Some((first as i32, last as i32))
    }

    #[test]
    fn a_gift_comes_out_of_its_box_however_much_larger_than_the_box_it_is() {
        for design in 0..present::DESIGNS {
            let rim = rim_of(design);
            let wide = Mouth::of(&Wrapped::of(design), design).wide as i32;
            for (gift, held) in GIFTS.iter().enumerate() {
                for seed in 0..6 {
                    let plan = Plan::new(seed, design, gift, None);
                    for ms in (RISES..BOX_GOES.0).step_by(20) {
                        let (canvas, pose) = alone(&plan, Room::default(), ms);
                        let pose = pose.unwrap();
                        // Nothing of it is beside the box or under it, and
                        // where it comes out it is no wider than the box.
                        assert!(pose.inside.is_some());
                        assert!((rim + 1..HEIGHT as i32).all(|y| across(&canvas, y).is_none()));
                        if pose.bottom > rim
                            && let Some((first, last)) = across(&canvas, rim)
                        {
                            assert!(last - first < wide, "{gift} {design} {ms}");
                            assert!((first + last + 1 - 2 * MIDDLE).abs() <= wide);
                        }
                    }
                    // And once it is out it has its own size, over the box.
                    let (canvas, pose) = alone(&plan, Room::default(), SETTLED);
                    let pose = pose.unwrap();
                    assert!((pose.bottom, pose.turn, pose.size) == (rim - 3, 1.0, 1.0));
                    let solid = held.rows.concat().replace('.', "").len();
                    let shown = canvas.rgba.as_chunks::<4>().0;
                    assert_eq!(shown.iter().filter(|px| px[3] != 0).count(), solid);
                }
            }
        }
    }

    /// A small letter opens to a side: until it is over the rim, what is in it stays over the
    /// middle of that.
    #[test]
    fn a_sweet_goes_to_no_side_before_it_is_out_of_its_letter() {
        let parcels = (present::DESIGNS..).filter_map(|n| present::parcel_of(n).zip(Some(n)));
        for (parcel, design) in parcels.take(Parcel::ALL.len()) {
            let (_, _, aside) = parcel.mouth();
            // (By itself, and as either of two.)
            let rooms = [0, -14, 14].map(|to| Room {
                aside: (to, 0),
                ..Room::default()
            });
            for n in 0..90 {
                let room = rooms[n / 30];
                let plan = Plan::new(n as u64, design, n % 30, None);
                let middle = MIDDLE + aside - plan.gift().size().0 as i32 / 2;
                let (x, _) = gift_home(&plan, room, rim_of(plan.design));
                let pose = |ms| alone(&plan, room, ms).1.unwrap();
                for ms in (RISES..SETTLED).step_by(20) {
                    let now = pose(ms);
                    if aside != 0 && now.bottom >= rim_of(plan.design) {
                        assert_eq!(now.x, middle, "{parcel:?} {n} {ms}");
                    }
                    // Nor does it get there in a jump (at thirty frames a second).
                    let (step, far) = ((pose(ms + 33).x - now.x).abs(), (x - middle).abs());
                    let most = far / 5 + 2;
                    assert!(aside == 0 || step <= most, "{parcel:?} {n} {ms}: {step}");
                }
                // And it is where it rests in the end.
                assert_eq!(pose(SETTLED).x, x, "{parcel:?} {n}");
            }
        }
    }

    #[test]
    fn with_no_room_above_it_the_gift_comes_down_into_the_window_and_stays_in_sight() {
        for (gift, held) in GIFTS.iter().enumerate() {
            let solid = held.rows.concat().replace('.', "").len();
            for up in [12, 18, 30, 60] {
                for (left, right) in [(8, 1000), (1000, 8), (1000, 1000)] {
                    let room = Room {
                        up,
                        left,
                        right,
                        ..Room::default()
                    };
                    let plan = Plan::new(5 + gift as u64, gift % 6, gift, None);
                    // Whole and in the window while it waits, bobbing.
                    for ms in (SETTLED..SETTLED + ROUND).step_by(200) {
                        let shown = frame(&plan, room, at(ms), None).unwrap();
                        let (x0, y0, x1, y1) = shown.gift.unwrap();
                        assert!(y0 > FOOT - up && y1 <= HEIGHT as i32, "{gift} {up}");
                        assert!(x0 > MIDDLE - left && x1 < MIDDLE + right, "{gift}");
                        // Its name is under it, whatever it does over that.
                        let [_, name] = resting(&plan, room);
                        assert_eq!(shown.tag, Some(0.0));
                        assert!(name.1 + 1 + FOOT > y1, "{gift} {up}");
                        let (canvas, _) = alone(&plan, room, ms);
                        assert_eq!(lit_in(&canvas.rgba), solid);
                    }
                    // With no room to rise out of its box it grows out of
                    // it, never above what room there is.
                    let mouth = Mouth::of(&Wrapped::of(plan.design), plan.design);
                    let (_, home) = gift_home(&plan, room, mouth.rim);
                    if home > mouth.rim {
                        let mut widest = 0;
                        for ms in (RISES..OUT).step_by(20) {
                            let (canvas, pose) = alone(&plan, room, ms);
                            assert!(pose.unwrap().inside.is_none());
                            let above = 0..FOOT - up;
                            assert!(above.into_iter().all(|y| across(&canvas, y).is_none()));
                            widest = widest.max(lit_in(&canvas.rgba));
                            if ms == RISES {
                                assert!(widest * 8 < solid, "{gift}: {widest} of {solid}");
                            }
                        }
                        assert!(widest * 10 >= solid * 9);
                    }
                }
            }
        }
    }

    fn lit_in(rgba: &[u8]) -> usize {
        let pixels = rgba.as_chunks::<4>().0;
        pixels.iter().filter(|px| px[3] != 0).count()
    }

    #[test]
    fn a_gift_keeps_off_the_line_being_typed_at_and_other_gifts_where_there_is_a_place_near() {
        let meets = |a: &Area, b: &Area| a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3;
        for (gift, held) in GIFTS.iter().enumerate() {
            for design in 0..present::DESIGNS {
                let plan = Plan::new(7, design, gift, None);
                // At the bottom of the window, under a line all across a
                // session's window, wherever that is; and on the top edge
                // of one, whose line is its first, or its second ...
                let floor = Room {
                    down: 0,
                    ..Room::default()
                };
                let edge = Room {
                    up: 13,
                    down: 300,
                    ..Room::default()
                };
                let lines = (-52..=0).step_by(4).map(|line| (floor, line));
                let lines = lines.chain((2..40).step_by(8).map(|line| (edge, line)));
                for (room, line) in lines {
                    let line = (-300, line, 300, line + 8);
                    let moved = room.clear_of(&plan, &[line], &[]);
                    assert!(
                        resting(&plan, moved).iter().all(|part| !meets(part, &line)),
                        "{gift} {design} {line:?} {:?}",
                        moved.aside
                    );
                    // It is moved only if it has to be, and is whole.
                    let clear = resting(&plan, room).iter().all(|part| !meets(part, &line));
                    assert_eq!(moved.aside == (0, 0), clear);
                    let shown = frame(&plan, moved, at(6000), None).unwrap();
                    let solid = held.rows.concat().replace('.', "").len();
                    assert!(lit(&shown) >= solid);
                }
                // Beside another gift it goes aside of that one.
                let other = resting(&plan, Room::default())
                    .map(|(x0, y0, x1, y1)| (x0 + 20, y0, x1 + 20, y1));
                let moved = Room::default().clear_of(&plan, &[], &other);
                assert!(moved.aside != (0, 0));
                let rests = resting(&plan, moved);
                assert!(!rests.iter().any(|a| other.iter().any(|b| meets(a, b))));
                // Where all there is about it is to be kept off (a question
                // that fills the window), it comes out where it would have.
                let all = [(-300, -300, 300, 300)];
                let there = Room::default().clear_of(&plan, &all, &[]);
                assert_eq!(there, Room::default());
                // With others about it wherever it could go, it is over one
                // of them and not over the line.
                let line = (-300, -40, 300, -32);
                let above = floor.clear_of(&plan, &[line], &[]);
                let crowd: Vec<Area> = (-3..=3)
                    .flat_map(|nth| {
                        resting(&plan, above)
                            .map(|(x0, y0, x1, y1)| (x0 + 22 * nth, y0 - 60, x1 + 22 * nth, y1 + 4))
                    })
                    .collect();
                let moved = floor.clear_of(&plan, &[line], &crowd);
                let rests = resting(&plan, moved);
                assert!(rests.iter().any(|a| crowd.iter().any(|b| meets(a, b))));
                assert!(!rests.iter().any(|part| meets(part, &line)), "{moved:?}");
            }
        }
    }

    #[test]
    fn opened_in_mid_air_the_boxs_shadow_becomes_the_gifts_and_goes_with_it() {
        let was = Shade {
            middle: 0.0,
            top: 5.0,
            wide: 18.0,
            strong: 0.95,
        };
        let shared = |a: Area, b: Area| a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3;
        for gift in 0..GIFTS.len() {
            // (The last is near the top of the window, where the gift comes to
            // rest lower than its box was.)
            for (seed, aside, up) in [
                (1, (0, 0), 1000),
                (2, (-20, -40), 1000),
                (3, (14, 25), 1000),
                (4, (0, 0), 1000),
                (5, (0, 0), 24),
            ] {
                let plan = Plan::new(seed, gift % present::DESIGNS, gift, None);
                let room = Room {
                    aside,
                    up,
                    ..Room::default()
                };
                let [rests, name] = resting(&plan, room);
                let at = |ms: u64, sent: Option<u64>| {
                    let (since, sent) = (at(ms), sent.map(Duration::from_millis));
                    let frame = frame(&plan, room, since, sent)?;
                    let gift = (frame.up, frame.left);
                    Some((shadow(&plan, room, was, name, since, gift), frame))
                };
                // The box's own until that falls away.
                for ms in [0, 400, 900, 1400, BOX_GOES.0] {
                    assert_eq!(at(ms, None).unwrap().0, was, "{gift} {ms}");
                }
                // Then, without a blink, the gift's: never much fainter, and
                // it goes over to where that is and grows to its width a
                // little at a time.
                let mut before = was;
                for ms in (BOX_GOES.0..going_from(0, None)).step_by(16) {
                    let (is, _) = at(ms, None).unwrap();
                    assert!((0.65..=1.0).contains(&is.strong), "{gift} {ms}: {is:?}");
                    assert!((is.strong - before.strong).abs() < 0.15, "{gift} {ms}");
                    let off = (is.middle - before.middle).hypot(is.top - before.top);
                    assert!(off < 4.0, "{gift} {ms}: {before:?} {is:?}");
                    before = is;
                    if ms < SETTLED {
                        continue;
                    }
                    // Under it, as wide as it is or a little less, clear of its
                    // name and of "NEW".
                    let reach = present::SHADOW.0 as f32 / 2.0;
                    let own = (
                        (is.middle - reach) as i32,
                        is.top as i32,
                        (is.middle + reach) as i32,
                        is.top as i32 + present::SHADOW.1 as i32,
                    );
                    assert!(!shared(own, name), "{gift} {ms}: {own:?} {name:?}");
                    assert_eq!(is.middle, (rests.0 + rests.2) as f32 / 2.0);
                    assert!(is.top >= rests.3 as f32, "{gift}: {is:?} {rests:?}");
                    assert!(is.top <= name.3 as f32 + 12.0, "{gift}: {is:?} {name:?}");
                    let wide = (rests.2 - rests.0) as f32;
                    let less = wide - is.wide;
                    assert!(
                        (0.0..=6.0).contains(&less) || is.wide == 8.0,
                        "{gift}: {is:?}"
                    );
                }
                // It goes as the gift goes, by itself or clicked away.
                for (start, sent) in [(going_from(0, None), false), (4000, true)] {
                    let mut left = 1.0;
                    for ago in (0..GOING_MS).step_by(16) {
                        let sent = sent.then_some(ago);
                        let (is, frame) = at(start + ago, sent).unwrap();
                        assert!(is.strong <= frame.left && frame.left <= left, "{ago}");
                        left = frame.left;
                    }
                    assert!(left < 0.05, "{gift}: {left}");
                    assert!(at(start + GOING_MS, sent.then_some(GOING_MS)).is_none());
                }
            }
        }
    }

    #[test]
    fn the_name_stays_where_it_is_while_the_gift_turns_hops_and_bobs() {
        for seed in 0..40 {
            let plan = Plan::new(seed, seed as usize % 6, seed as usize, None);
            let (mut highest, mut lowest) = (i32::MAX, i32::MIN);
            for ms in (NAMED..OPENING_MS + STAY_MS).step_by(20) {
                let shown = frame(&plan, Room::default(), at(ms), None).unwrap();
                let down = shown.tag.unwrap();
                assert!((0.0..=3.0).contains(&down));
                assert!(down == 0.0 || ms < NAMED + 150, "{ms}: {down}");
                let (_, y0, ..) = shown.gift.unwrap();
                (highest, lowest) = (highest.min(y0), lowest.max(y0));
            }
            let hops = plan.flourish == Flourish::Hop;
            assert_eq!(lowest - highest, if hops { 6 } else { BOBS });
        }
        // It is not there before it is named, nor once the gift goes.
        let plan = Plan::new(3, 0, 0, None);
        let tag = |ms: u64| frame(&plan, Room::default(), at(ms), None).unwrap().tag;
        assert_eq!(tag(NAMED - 1), None);
        assert_eq!(tag(OPENING_MS + STAY_MS + 10), None);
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
