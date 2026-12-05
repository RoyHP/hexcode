//! Now and then, in the months it snows and with the snow turned on,
//! something comes along the bottom of the window, under the sessions'
//! windows, and goes out at the other side: a red-nosed reindeer that
//! stops on its way to look up at the pet, two or three penguins sliding
//! by on their bellies, or, more rarely, a gingerbread man running for his
//! life with Cosmo, the shepherd dog, after him. They stand on the snow
//! that lies there, and pass in front of the tag under the window for a
//! moment without ever stopping on it. They are only pictures: nothing can
//! be done to them, and a click where one is goes to whatever is under
//! it.
//!
//! They are always as large as the pet, two points to each of their
//! pixels, and every kind comes to a window of any size. One taller than
//! the strip under the sessions' windows simply reaches up over what is
//! there: the bottom of a window, the tag, a present. It stands on the
//! snow, but reaches up over the windows by no more than `REACH` of its
//! height, and the tall reindeer by no more than the dog: in a deeper
//! bank it stands lower, in the snow, drawn in front of it, so that it
//! covers no more than the edge of a window and the space under its last
//! row, unless its height alone takes it further. None is ever made
//! smaller to fit. A figure follows the snow up and down smoothly, a
//! pixel at a time and not on every lump, so that it glides rather than
//! trembles.
//!
//! When each comes is worked out from a seed, the hour and the sleigh's
//! flights, as the birds' visits are: every hour has a reindeer and
//! penguins, and one hour in three a chase, each at a moment of its own,
//! five minutes from the others and from the sleigh where there is room
//! for that, and less where there is not (on Christmas Eve the sleigh
//! flies every five minutes), but never so near a flight that the two
//! could meet. An hour with no room between the flights at all has no
//! visit. A moment the window was not there for, or that came while
//! something else was crossing it, has no visit: none is made up later,
//! and one cut short (the window covered, the Mac put to sleep) is over.
//! A visit already under way when the sleigh sets out (only an app that
//! stood still, or a test, can bring that about) carries on and finishes.
//!
//! Everything about a visit, once it has set out, is worked out from its
//! seed and how long ago it set out: where each figure is, which frame it
//! shows and what it is doing. So a visit is nothing more than a plan and
//! a start (and, if what it stopped by moved under it, when it moved on).

mod art;

use std::time::{Duration, Instant};

use crate::perch;
use crate::santa::{self, Grounded, Next, Wall};

use art::Sprite;

/// What the visits of the app are worked out from. It is the same every
/// time the app is opened, as the sleigh's is.
pub const SEED: u64 = 0x91e5_70a1_dee2_0b3c;
/// How far apart two visits are, and a visit and a flight of the sleigh,
/// where there is room for that, in seconds.
const APART: f64 = 300.0;
/// How far apart two visits of an hour are at the least, where the
/// sleigh leaves too little room for `APART`.
const OWN_LEAST: f64 = 120.0;
/// The longest a visit lasts, in seconds, whatever the window.
pub const LONGEST: f64 = 20.0;
/// How far a visit sets out from a flight of the sleigh at the least: the
/// time the sleigh takes to cross, the longest a visit lasts, and a few
/// seconds more, so that the two can never meet.
const LEAST: f64 = santa::CROSSING.as_secs_f64() + LONGEST + 5.0;
/// How much of the time between two flights is left to set out in, at
/// the least, before the visits keep less than `APART` from them.
const ROOM: f64 = 60.0;
/// How far from either end of the hour a visit sets out: so that it is
/// clear of the visits of the hours either side.
const EDGE: f64 = 150.0;
/// How many hours on the clock is looked through for the next visit.
const AHEAD: i64 = 48;
/// How many hours in each one have a chase.
const CHASES: f64 = 1.0 / 3.0;
/// How late a visit may set out, in seconds. A moment the app was not
/// awake for, or that came while something else crossed the window, is
/// missed.
const LATE: f64 = 2.0;
/// How much later than it asked to be looked at a visit may be looked
/// at, in seconds, and how far the clock on the wall may go another way
/// from the app's own. If more (the Mac slept, the app stood still), it
/// is over: it does not carry on from the middle of the window.
const STALL: f64 = 1.0;
/// While nothing in a visit moves, it is looked at again at least this
/// often; and while it moves, no sooner than a frame after the last look.
const STILL: f32 = 0.5;
const FRAME: f32 = 0.016;
/// How much of its height a figure may reach up over the sessions'
/// windows (and whatever else is above the strip under them) when it
/// stands on the snow. Over a window that is its bottom edge and the
/// space under its last row; any more and it covers text.
const REACH: f32 = 1.0 / 3.0;
/// But a figure taller than so many of its pixels reaches up no further
/// on the snow than one this tall: the space under a window's last row is
/// the same whatever stands under it. (The dog is this tall; the reindeer,
/// on its long legs, is taller, and in most windows stands on the bottom
/// edge, in whatever snow there is, reaching over by its height alone.)
const REACH_UP_TO: f32 = 17.0;
/// How far a figure stops clear of the tag under the window, in its own
/// pixels.
const CLEAR: f32 = 2.0;
/// How soon the dog is back in his place after a chase cut short, in
/// seconds.
const RETURN: f32 = 0.6;
/// How a figure follows the snow: it moves up or down a pixel of its own
/// once the snow under it is this many of them higher or lower than it
/// stands, and then at most once in so many of its pixels of the way.
/// The small ones, a penguin and the gingerbread man, are calmer still:
/// narrow, they feel every lump, and following them they bobbed.
const SETTLES: f32 = 1.0;
const GLIDES: f32 = 12.0;
const SMALL_SETTLES: f32 = 2.0;
const SMALL_GLIDES: f32 = 60.0;

/// How fast the reindeer trots, in points a second where the window is
/// not wide, and how long each frame of its trot is then shown, in
/// milliseconds. In a wide window it goes faster, so that its visit is no
/// longer than `REINDEER_FOR` seconds.
const TROT: f32 = 120.0;
const TROT_MS: f32 = 110.0;
const REINDEER_FOR: f32 = 20.0;
/// Where it stops, as a share of the way across the window from the side
/// it came in at: somewhere in the first half.
const STOPS: (f32, f32) = (0.18, 0.45);
/// How long it stands before it looks up and after, and how long it looks.
const HALT: f32 = 0.4;
const GAZE: f32 = 2.6;
/// While it looks: from when, which frame. It flicks an ear and its tail
/// twice.
const GAZING: [(f32, usize); 5] = [
    (0.0, LOOK),
    (0.9, FLICK),
    (1.15, LOOK),
    (1.85, FLICK),
    (2.1, LOOK),
];
/// The reindeer's frames.
const STAND: usize = 4;
const LOOK: usize = 5;
const FLICK: usize = 6;

/// How fast the first penguin slides, in points a second; each after it a
/// little slower than the one before, so that none ever comes up behind
/// another; and how long after the one before each sets out, in seconds.
/// In a wide window all go faster, so that it is all over in no more than
/// `PENGUINS_FOR` seconds.
const SLIDE: (f32, f32) = (300.0, 380.0);
const SLOWER: (f32, f32) = (0.88, 0.97);
const BEHIND: (f32, f32) = (0.3, 0.55);
const PENGUINS_FOR: f32 = 12.0;
/// How long each frame of a slide, and of the snow it throws up, is shown.
const WOBBLE_MS: f32 = 100.0;
const SPRAY_MS: f32 = 80.0;
/// How likely the last of them is to stand up on the way, and where, as a
/// share of the way across: about the middle.
const STANDS: f64 = 0.6;
const STANDS_AT: (f32, f32) = (0.35, 0.65);
/// What the one that stands up does, from when: it gets up, looks out of
/// the window, looks back the way it came, and flops down again.
const UP: [(f32, usize, bool, &str); 6] = [
    (0.0, RISE, false, "getting up"),
    (0.15, UPRIGHT, false, "standing"),
    (0.5, OUT, false, "looking out"),
    (1.0, UPRIGHT, true, "looking back"),
    (1.4, UPRIGHT, false, "standing"),
    (1.65, RISE, false, "flopping down"),
];
const UP_FOR: f32 = 1.8;
/// The penguin's frames.
const RISE: usize = 2;
const UPRIGHT: usize = 3;
const OUT: usize = 4;
/// How many of the penguin's pixels the snow it throws up reaches under
/// its tail.
const SPRAY_UNDER: usize = 3;

/// How fast the gingerbread man runs, and the dog after him, in points a
/// second where the window is not wide, and how long each frame of their
/// running is then shown. In a wide window they run faster, so that the
/// chase is no longer than `CHASE_FOR` seconds.
const RUN: f32 = 160.0;
const RUN_MS: f32 = 90.0;
const CHASE_FOR: f32 = 14.0;
/// How long before the two come in the dog is gone from his place (if he
/// is the pet), and how long after they have gone he is back in it.
const AWAY: f32 = 0.8;
const BACK: f32 = 1.2;
/// How far the dog is behind the gingerbread man, in their pixels: about
/// so far, now closer and now further, every so many seconds. He never
/// catches him.
const GAP: (f32, f32) = (9.0, 3.0);
const LUNGE: f32 = 1.6;

/// What comes by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Reindeer,
    Penguins,
    Chase,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Reindeer, Kind::Penguins, Kind::Chase];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Reindeer => "reindeer",
            Kind::Penguins => "penguins",
            Kind::Chase => "chase",
        }
    }

    pub fn named(name: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// How many of its pixels high the tallest of its figures is.
    #[cfg(test)]
    fn tallest(self) -> usize {
        match self {
            Kind::Reindeer => art::REINDEER.height,
            Kind::Penguins => art::PENGUIN.height,
            Kind::Chase => art::GINGERBREAD.height.max(art::DOG.height),
        }
    }
}

/// Which picture a figure is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Reindeer,
    Penguin,
    Spray,
    Gingerbread,
    Dog,
}

impl Shape {
    #[cfg(test)]
    pub const ALL: [Shape; 5] = [
        Shape::Reindeer,
        Shape::Penguin,
        Shape::Spray,
        Shape::Gingerbread,
        Shape::Dog,
    ];

    fn art(self) -> &'static Sprite {
        match self {
            Shape::Reindeer => &art::REINDEER,
            Shape::Penguin => &art::PENGUIN,
            Shape::Spray => &art::SPRAY,
            Shape::Gingerbread => &art::GINGERBREAD,
            Shape::Dog => &art::DOG,
        }
    }

    /// How many of its own pixels wide and high every frame of it is.
    pub fn size(self) -> (usize, usize) {
        (self.art().width, self.art().height)
    }
}

/// A frame as a picture, as wide and high as its shape says, RGBA,
/// see-through around it; mirrored, it faces left.
pub fn picture(shape: Shape, frame: usize, mirrored: bool) -> Vec<u8> {
    let art = shape.art();
    let rows = art.frames[frame % art.frames.len()];
    let mut rgba = Vec::with_capacity(art.width * art.height * 4);
    for row in rows {
        let mut line: Vec<char> = row.chars().collect();
        if mirrored {
            line.reverse();
        }
        for c in line {
            let colour = art::PALETTE.iter().find(|(key, _)| *key == c);
            rgba.extend(match colour {
                Some((_, [r, g, b])) => [*r, *g, *b, 0xff],
                None => [0; 4],
            });
        }
    }
    rgba
}

/// A number from 0 to 1 that looks like chance but is always the same for
/// a seed, an hour and a salt.
fn chance(seed: u64, hour: i64, salt: u64) -> f64 {
    let mut n = (hour as u64)
        .wrapping_add(1)
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (seed.rotate_left(29) ^ salt.wrapping_mul(0x2545_f491_4f6c_dd1d))
            .wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ (n >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ (n >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((n ^ (n >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

// ---- when they come ---------------------------------------------------

/// How far a visit keeps from a flight of the sleigh on the side where the
/// next (or last) flight is so many seconds away: `APART` where there is
/// room for that and `ROOM` to set out in between, otherwise half of what
/// there is, but never less than `LEAST`.
fn margin(gap: f64) -> f64 {
    ((gap - ROOM) / 2.0).clamp(LEAST, APART)
}

/// The stretches of `from..to` left once each of `shut` is taken out.
fn left_open(from: f64, to: f64, mut shut: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    shut.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut open = Vec::new();
    let mut at = from;
    for (start, end) in shut {
        if start > at {
            open.push((at, start.min(to)));
        }
        at = at.max(end);
    }
    if to > at {
        open.push((at, to));
    }
    open.retain(|(start, end)| end > start);
    open
}

/// The times in an hour a visit may set out at, as stretches from and to
/// (seconds from the hour's start): within its `EDGE`s and clear of each
/// flight of the sleigh by `APART`, or (`closer`) by its margins.
/// `flights` are as `perch::flights_near` gives them.
fn open_times(flights: &[f64], closer: bool) -> Vec<(f64, f64)> {
    let shut = flights
        .iter()
        .enumerate()
        .map(|(index, at)| {
            let before = index
                .checked_sub(1)
                .map_or(f64::INFINITY, |last| at - flights[last]);
            let after = flights
                .get(index + 1)
                .map_or(f64::INFINITY, |next| next - at);
            if closer {
                (at - margin(before), at + margin(after))
            } else {
                (at - APART, at + APART)
            }
        })
        .collect();
    left_open(EDGE, 3600.0 - EDGE, shut)
}

/// Somewhere in `open`, `chance` being how far through all of it.
fn somewhere(open: &[(f64, f64)], chance: f64) -> Option<f64> {
    let all: f64 = open.iter().map(|(start, end)| end - start).sum();
    if all <= 0.0 {
        return None;
    }
    let mut left = chance.clamp(0.0, 1.0) * all;
    for (start, end) in open {
        if left < end - start {
            return Some(start + left);
        }
        left -= end - start;
    }
    open.last().map(|(_, end)| *end)
}

/// The moments of an hour's visits, in seconds from its start, earliest
/// first: its reindeer, its penguins and, one hour in three, its chase,
/// each anywhere in the hour open to it (see `open_times`): `APART` from
/// the sleigh and the others where the hour has room for that, and
/// otherwise closer, as close as `margin` and `OWN_LEAST` let it be.
/// `flights` are when the sleigh sets out, as `perch::flights_near` gives
/// them. A kind with no room left in its hour has no visit that hour. The
/// same whenever it is asked for.
pub fn moments(seed: u64, hour: i64, flights: &[f64]) -> Vec<(f64, Kind)> {
    let (far, near) = (open_times(flights, false), open_times(flights, true));
    let chase = chance(seed, hour, 1) < CHASES;
    let kinds = [
        (chase, Kind::Chase, 2),
        (true, Kind::Reindeer, 3),
        (true, Kind::Penguins, 4),
    ];
    let mut moments: Vec<(f64, Kind)> = Vec::new();
    for (comes, kind, salt) in kinds {
        if !comes {
            continue;
        }
        let clear_by = |open: &[(f64, f64)], apart: f64| {
            let shut = moments.iter().map(|(at, _)| (at - apart, at + apart));
            let open = open
                .iter()
                .flat_map(|(from, to)| left_open(*from, *to, shut.clone().collect()))
                .collect::<Vec<_>>();
            somewhere(&open, chance(seed, hour, salt))
        };
        let at = clear_by(&far, APART)
            .or_else(|| clear_by(&near, APART))
            .or_else(|| clear_by(&near, OWN_LEAST));
        if let Some(at) = at {
            moments.push((at, kind));
        }
    }
    moments.sort_by(|a, b| a.0.total_cmp(&b.0));
    moments
}

// ---- where they go ----------------------------------------------------

/// The window as a visit has it: its size, how much of it is free above
/// its bottom edge all the way across (under the sessions' windows and
/// whatever else stays where it is), both in physical pixels, how many of
/// those there are to a point, and the left and right edges of the tag
/// under the window, which the figures pass in front of but never stop on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    pub viewport: (u32, u32),
    pub room: f32,
    pub scale: f32,
    pub tag: Option<(f32, f32)>,
}

impl Band {
    /// How large each pixel of the figures is, in physical pixels: two
    /// points, as the pet's, whatever the kind. None only if there is no
    /// window, or no strip under the sessions' windows at all.
    pub fn pixel(&self) -> Option<u32> {
        let pixel = (2.0 * self.scale).round().max(1.0) as u32;
        (self.viewport.0 > 0 && self.viewport.1 > 0 && self.room > 0.0).then_some(pixel)
    }
}

/// How high above the bottom edge of the window a figure `high` of its
/// pixels high may stand in a band `room` high (in physical pixels), in
/// its pixels: so high that it reaches up over the band by no more than
/// `REACH` of its height (of `REACH_UP_TO`, if it is taller), or by what
/// it does standing on the bottom edge, if that is more. It is never made
/// smaller, nor cut off.
pub fn highest(room: f32, high: usize, pixel: u32) -> f32 {
    let (pixel, high) = (pixel as f32, high as f32);
    (room / pixel + REACH * high.min(REACH_UP_TO) - high)
        .floor()
        .max(0.0)
}

/// How high a figure stands above the bottom edge of the window, in its
/// own pixels, and where along its way it last went up or down: it
/// follows the snow under it, smoothly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glide {
    pub lift: f32,
    at: f32,
}

impl Glide {
    /// Where a figure stands as it comes: on the snow under it (`snow`, in
    /// its pixels, averaged under it), but never higher than `most`, which
    /// is as high as the band lets it: in deeper snow it stands lower, in
    /// the snow, drawn in front of it. `x` is where it is, in its pixels.
    pub fn new(snow: f32, most: f32, x: f32) -> Glide {
        Glide {
            lift: snow.round().clamp(0.0, most.max(0.0)),
            at: x,
        }
    }

    /// Where it stands once it has gone on to `x`, with so much snow under
    /// it: a pixel up or down, if the snow is that much higher or lower
    /// than it stands and it has not gone up or down in the last
    /// `GLIDES` of its pixels; otherwise where it was (for the small ones,
    /// `SMALL_SETTLES` and `SMALL_GLIDES`). Never above `most`: if that
    /// comes down under it (the strip under the windows grew lower), it
    /// goes down a pixel each time it is placed until it is not.
    pub fn on(self, snow: f32, most: f32, x: f32, shape: Shape) -> Glide {
        let most = most.max(0.0);
        let wanted = snow.clamp(0.0, most);
        if self.lift > most {
            return Glide {
                lift: (self.lift - 1.0).max(most),
                at: x,
            };
        }
        let (settles, glides) = match shape {
            Shape::Penguin | Shape::Gingerbread => (SMALL_SETTLES, SMALL_GLIDES),
            _ => (SETTLES, GLIDES),
        };
        let off = wanted - self.lift;
        if off.abs() < settles || (x - self.at).abs() < glides {
            return self;
        }
        Glide {
            lift: self.lift + off.signum(),
            at: x,
        }
    }
}

/// One figure as it is at a moment of a visit: which picture, which frame
/// of it, its left edge (in physical pixels, on whole pixels of its own),
/// whether it faces left, and what it is doing. `id` is which of the
/// visit's figures it is; the snow a penguin throws up has its penguin's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Figure {
    pub id: usize,
    pub shape: Shape,
    pub frame: usize,
    pub x: f32,
    pub mirrored: bool,
    pub pose: &'static str,
    /// Whether it is on its way: if none of a visit's are, nothing about
    /// it changes until the next thing it does.
    moving: bool,
}

impl Figure {
    /// Whether it has stopped on its way (to look about).
    pub fn stopped(&self) -> bool {
        !self.moving
    }
}

/// What the pet is to do about a visit, as it goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    /// The reindeer has stopped and looks up at the pet.
    Reindeer,
    /// The dog has gone after the gingerbread man: if he is the pet, his
    /// place is empty from now until he is `Back`.
    Off,
    /// The two are half-way across.
    Chase,
    /// They have run out of sight, and the dog is back where he was.
    Back,
    /// The chase was cut short, and the dog is back where he was, with
    /// nothing to say about it.
    Home,
}

/// One penguin's way across.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Slider {
    /// How long after the visit began it sets out, in seconds.
    delay: f32,
    /// How fast it goes, in physical pixels a second.
    speed: f32,
    /// How far along its way it stands up for a moment, if it does.
    stands: Option<f32>,
}

/// How long a stop that begins at `start` and would last `full` lasts, if
/// a visit cut every stop short at `cut`.
fn stops_for(start: f32, full: f32, cut: Option<f32>) -> f32 {
    match cut {
        Some(cut) if cut >= start && cut < start + full => cut - start,
        _ => full,
    }
}

/// One visit, as it is worked out when it sets out: what comes, which way,
/// in a window of what size, at what size of pixel, and what its seed
/// gives it.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub kind: Kind,
    pub rightward: bool,
    pub viewport: (u32, u32),
    pub pixel: u32,
    /// The reindeer: how far along its way it stops, if it can stop
    /// somewhere clear of the tag, and how fast it trots, in physical
    /// pixels a second.
    stop: Option<f32>,
    speed: f32,
    sliders: Vec<Slider>,
    /// When (so long after it set out) whatever was stopped went on
    /// before its time, if it did.
    cut: Option<f32>,
}

impl Plan {
    /// A visit of a kind in a band, from a seed; none if the band has no
    /// room for it.
    pub fn new(kind: Kind, seed: u64, band: &Band) -> Option<Plan> {
        let pixel = band.pixel()?;
        let roll = |salt: u64| chance(seed, 0, salt) as f32;
        let mut plan = Plan {
            kind,
            rightward: roll(1) < 0.5,
            viewport: band.viewport,
            pixel,
            stop: None,
            speed: 0.0,
            sliders: Vec::new(),
            cut: None,
        };
        // (A point is half of one of their pixels.)
        let point = pixel as f32 / 2.0;
        let between = |(low, high): (f32, f32), salt: u64| low + (high - low) * roll(salt);
        match kind {
            Kind::Reindeer => {
                plan.stop = plan.spot(between(STOPS, 2), art::REINDEER.width, band.tag);
                let stops = if plan.stop.is_some() {
                    2.0 * HALT + GAZE
                } else {
                    0.0
                };
                let way = plan.way(Shape::Reindeer);
                plan.speed = (TROT * point).max(way / (REINDEER_FOR - stops));
            }
            Kind::Penguins => {
                let count = if roll(3) < 0.5 { 2 } else { 3 };
                let mut speed = between(SLIDE, 4) * point;
                let mut delay = 0.0;
                for index in 0..count {
                    if index > 0 {
                        speed *= between(SLOWER, 5 + 2 * index as u64);
                        delay += between(BEHIND, 6 + 2 * index as u64);
                    }
                    plan.sliders.push(Slider {
                        delay,
                        speed,
                        stands: None,
                    });
                }
                // Only the last may stand up: then none comes up behind
                // it while it stands.
                if f64::from(roll(20)) < STANDS {
                    let at = plan.spot(between(STANDS_AT, 21), art::PENGUIN.width, band.tag);
                    if let Some(last) = plan.sliders.last_mut() {
                        last.stands = at;
                    }
                }
                // In a wide window all go faster, by as much as it takes.
                let way = plan.slide();
                let faster = plan
                    .sliders
                    .iter()
                    .map(|slider| {
                        let up = if slider.stands.is_some() { UP_FOR } else { 0.0 };
                        way / slider.speed / (PENGUINS_FOR - slider.delay - up)
                    })
                    .fold(1.0, f32::max);
                for slider in &mut plan.sliders {
                    slider.speed *= faster;
                }
            }
            Kind::Chase => {
                let behind = plan.behind();
                plan.speed =
                    (RUN * point).max((plan.way(Shape::Dog) + behind) / (CHASE_FOR - AWAY - BACK));
            }
        }
        Some(plan)
    }

    fn p(&self) -> f32 {
        self.pixel as f32
    }

    fn width(&self) -> f32 {
        self.viewport.0 as f32
    }

    /// How far a figure goes from wholly out of sight on the side it
    /// comes in at to wholly out of sight on the other, in physical
    /// pixels.
    fn way(&self, shape: Shape) -> f32 {
        self.width() + (shape.size().0 as u32 * self.pixel) as f32
    }

    /// How far the dog's nose is behind the gingerbread man's front, as
    /// far as it ever is, in physical pixels.
    fn behind(&self) -> f32 {
        (art::GINGERBREAD.width as f32 + GAP.0 + GAP.1) * self.p()
    }

    /// The left edge of a figure whose front has gone so far along its
    /// way, on a whole one of its pixels.
    fn place(&self, along: f32, shape: Shape) -> f32 {
        let p = self.p();
        let along = (along / p).floor() * p;
        if self.rightward {
            along - shape.size().0 as f32 * p
        } else {
            self.width() - along
        }
    }

    /// How far along its way a figure `wide` of its pixels wide is to
    /// stop: with its middle so much of the way across the window from
    /// the side it came in at, or if that is on the tag (or too near it),
    /// as near there as it can be and clear of it. None if it cannot be
    /// anywhere wholly in the window and clear of the tag.
    fn spot(&self, share: f32, wide: usize, tag: Option<(f32, f32)>) -> Option<f32> {
        let p = self.p();
        let (width, wide) = (self.width(), wide as f32 * p);
        let middle = if self.rightward {
            share * width
        } else {
            (1.0 - share) * width
        };
        let wanted = middle - wide / 2.0;
        // (Its left edge where it is so far along, and back.)
        let along = |x: f32| {
            let along = if self.rightward { x + wide } else { width - x };
            (along / p).round() * p
        };
        let left = |along: f32| {
            if self.rightward {
                along - wide
            } else {
                width - along
            }
        };
        let fine = |x: f32| x >= 0.0 && x + wide <= width && clear_of_tag(x, wide, p, tag);
        let mut tries = vec![wanted];
        if let Some((from, to)) = tag {
            // (Past either end of it, and a pixel more, so that being put
            // on a whole pixel does not bring it back.)
            tries.push(from - (CLEAR + 1.0) * p - wide);
            tries.push(to + (CLEAR + 1.0) * p);
        }
        tries.sort_by(|a, b| (a - wanted).abs().total_cmp(&(b - wanted).abs()));
        tries.into_iter().map(along).find(|at| fine(left(*at)))
    }

    /// How long the reindeer stops for, once it has stopped.
    fn stopped_for(&self) -> f32 {
        let Some(stop) = self.stop else {
            return 0.0;
        };
        stops_for(stop / self.speed, 2.0 * HALT + GAZE, self.cut)
    }

    /// How long a penguin stands up for, if it does.
    fn up_for(&self, slider: &Slider) -> f32 {
        let Some(stands) = slider.stands else {
            return 0.0;
        };
        stops_for(slider.delay + stands / slider.speed, UP_FOR, self.cut)
    }

    /// How far a penguin goes until both it and the snow it throws up are
    /// wholly out of sight.
    fn slide(&self) -> f32 {
        let behind = (art::PENGUIN.width - SPRAY_UNDER) as f32 * self.p();
        self.way(Shape::Penguin)
            .max(behind + self.way(Shape::Spray))
    }

    /// How long the visit lasts, in seconds: from when it sets out, with
    /// nothing yet in sight, until all of it has gone (and the dog, after
    /// a chase, is back in his place).
    pub fn lasts(&self) -> f32 {
        match self.kind {
            Kind::Reindeer => self.way(Shape::Reindeer) / self.speed + self.stopped_for(),
            Kind::Penguins => self
                .sliders
                .iter()
                .map(|slider| slider.delay + self.slide() / slider.speed + self.up_for(slider))
                .fold(0.0, f32::max),
            Kind::Chase => self.run_out() + BACK,
        }
    }

    /// When the dog has run out of sight after a chase: when he would
    /// have, as far behind the gingerbread man as he ever is.
    fn run_out(&self) -> f32 {
        AWAY + (self.way(Shape::Dog) + self.behind()) / self.speed
    }

    /// When the pet is to do what about it, in seconds from when it set
    /// out. (That the dog is back is told when the visit is over.)
    fn cues(&self) -> Vec<(f32, Cue)> {
        match self.kind {
            // (Not if it moved on before it looked up.)
            Kind::Reindeer => self
                .stop
                .map(|stop| (stop / self.speed + HALT, Cue::Reindeer))
                .filter(|(at, _)| self.cut.is_none_or(|cut| cut > *at))
                .into_iter()
                .collect(),
            Kind::Penguins => Vec::new(),
            Kind::Chase => {
                let half = (self.width() + art::GINGERBREAD.width as f32 * self.p()) / 2.0;
                vec![(0.0, Cue::Off), (AWAY + half / self.speed, Cue::Chase)]
            }
        }
    }

    /// Every figure in sight (or about to be) so long after it set out,
    /// those behind first.
    pub fn figures(&self, since: f32) -> Vec<Figure> {
        match self.kind {
            Kind::Reindeer => self.reindeer(since).into_iter().collect(),
            Kind::Penguins => self.penguins(since),
            Kind::Chase => self.chase(since),
        }
    }

    fn reindeer(&self, since: f32) -> Option<Figure> {
        let shape = Shape::Reindeer;
        let speed = self.speed;
        // (Its legs keep time with how fast it goes.)
        let trot_ms = TROT_MS * TROT * self.p() / 2.0 / speed;
        let trot = |along: f32| Figure {
            id: 0,
            shape,
            frame: (since * 1000.0 / trot_ms) as usize % 4,
            x: self.place(along, shape),
            mirrored: !self.rightward,
            pose: "trotting",
            moving: true,
        };
        let shown = |along: f32| (along < self.way(shape)).then_some(along);
        let Some(stop) = self.stop else {
            return shown(speed * since).map(trot);
        };
        let stops = stop / speed;
        let still = |frame: usize, mirrored: bool, pose: &'static str| Figure {
            id: 0,
            shape,
            frame,
            x: self.place(stop, shape),
            mirrored,
            pose,
            moving: false,
        };
        let into = since - stops;
        if into < 0.0 {
            return Some(trot(speed * since));
        }
        let stopped = self.stopped_for();
        if into >= stopped {
            return shown(stop + speed * (into - stopped)).map(trot);
        }
        if into < HALT {
            return Some(still(STAND, !self.rightward, "standing"));
        }
        if into < HALT + GAZE {
            // It turns to the pet, which is up on the left, and looks up
            // at it.
            let gaze = into - HALT;
            let frame = GAZING
                .iter()
                .rev()
                .find(|(from, _)| gaze >= *from)
                .map_or(LOOK, |(_, frame)| *frame);
            let pose = if frame == FLICK {
                "looking up, flicking an ear"
            } else {
                "looking up"
            };
            return Some(still(frame, true, pose));
        }
        Some(still(STAND, !self.rightward, "standing"))
    }

    fn penguins(&self, since: f32) -> Vec<Figure> {
        let (penguin, spray) = (Shape::Penguin, Shape::Spray);
        let p = self.p();
        let mut figures = Vec::new();
        for (index, slider) in self.sliders.iter().enumerate() {
            let gone = since - slider.delay;
            if gone < 0.0 {
                continue;
            }
            let mut along = slider.speed * gone;
            let mut standing = None;
            if let Some(stands) = slider.stands {
                let up = gone - stands / slider.speed;
                let up_for = self.up_for(slider);
                if up >= up_for {
                    along = stands + slider.speed * (up - up_for);
                } else if up >= 0.0 {
                    along = stands;
                    standing = UP.iter().rev().find(|(from, ..)| up >= *from);
                }
            }
            if along >= self.slide() {
                continue;
            }
            let x = self.place(along, penguin);
            if let Some((_, frame, back, pose)) = standing {
                figures.push(Figure {
                    id: index,
                    shape: penguin,
                    frame: *frame,
                    x,
                    mirrored: self.rightward == *back,
                    pose,
                    moving: false,
                });
                continue;
            }
            // The snow it throws up, under its tail, until it has gone out
            // of sight itself.
            let behind = (art::PENGUIN.width - SPRAY_UNDER) as f32 * p;
            if along - behind < self.way(spray) {
                figures.push(Figure {
                    id: index,
                    shape: spray,
                    frame: (since * 1000.0 / SPRAY_MS) as usize % 2,
                    x: self.place((along - behind).max(0.0), spray),
                    mirrored: !self.rightward,
                    pose: "spray",
                    moving: true,
                });
            }
            if along < self.way(penguin) {
                figures.push(Figure {
                    id: index,
                    shape: penguin,
                    frame: ((since + slider.delay) * 1000.0 / WOBBLE_MS) as usize % 2,
                    x,
                    mirrored: !self.rightward,
                    pose: "sliding",
                    moving: true,
                });
            }
        }
        figures
    }

    fn chase(&self, since: f32) -> Vec<Figure> {
        let p = self.p();
        let running = since - AWAY;
        if running < 0.0 || since >= self.run_out() {
            return Vec::new();
        }
        let ahead = self.speed * running;
        let gap = GAP.0 + GAP.1 * (running * std::f32::consts::TAU / LUNGE).sin();
        let dog = ahead - (art::GINGERBREAD.width as f32 + gap) * p;
        let run_ms = RUN_MS * RUN * p / 2.0 / self.speed;
        let frame = (running * 1000.0 / run_ms) as usize;
        let figure = |id: usize, shape: Shape, along: f32, frame: usize, pose| {
            (along >= 0.0 && along < self.way(shape)).then(|| Figure {
                id,
                shape,
                frame: frame % 4,
                x: self.place(along, shape),
                mirrored: !self.rightward,
                pose,
                moving: true,
            })
        };
        [
            figure(0, Shape::Dog, dog, frame + 2, "chasing"),
            figure(1, Shape::Gingerbread, ahead, frame, "running"),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// When anything about it next looks other than it does now, so long
    /// after it set out: when a figure has gone on by one of its pixels or
    /// shows another frame, and not sooner than a frame from now; while
    /// nothing moves, no later than `STILL` from now.
    fn changes(&self, since: f32) -> f32 {
        let now = self.figures(since);
        let mut then = since + FRAME;
        while then < since + STILL {
            if self.figures(then) != now {
                // (Just when, within a few microseconds, and a little
                // after it, to be past it for certain.)
                let mut before = (then - 0.002).max(since + FRAME);
                for _ in 0..8 {
                    let half = (before + then) / 2.0;
                    if self.figures(half) == now {
                        before = half;
                    } else {
                        then = half;
                    }
                }
                return then + 0.0005;
            }
            then += 0.002;
        }
        since + STILL
    }
}

/// Whether a figure whose left edge is at `x`, `wide` across, is clear of
/// the tag by `CLEAR` of its pixels.
fn clear_of_tag(x: f32, wide: f32, pixel: f32, tag: Option<(f32, f32)>) -> bool {
    tag.is_none_or(|(from, to)| x + wide + CLEAR * pixel <= from || x >= to + CLEAR * pixel)
}

// ---- the visits -------------------------------------------------------

/// One visit under way.
#[derive(Clone, Debug)]
struct Visit {
    plan: Plan,
    began: Instant,
    /// When it was last looked at: by the time the app keeps, and by the
    /// clock on the wall where that is known. (The first stands still
    /// while the Mac sleeps; the second does not.)
    looked: (Instant, Option<f64>),
    /// When it asked to be looked at next.
    expects: Instant,
    /// For a still: how far through it is kept, and it goes no further.
    held: Option<f32>,
    /// How many of its cues have been given.
    cued: usize,
}

impl Visit {
    fn new(plan: Plan, now: Instant, wall: Option<f64>, held: Option<f32>) -> Visit {
        Visit {
            plan,
            began: now,
            looked: (now, wall),
            expects: now,
            held,
            cued: 0,
        }
    }

    /// How long since it set out, in seconds, as far as what it shows goes
    /// (a still is kept where it is).
    fn at(&self, now: Instant) -> f32 {
        match self.held {
            Some(held) => held * self.plan.lasts(),
            None => now.saturating_duration_since(self.began).as_secs_f32(),
        }
    }

    /// How long since it set out; none once it is over.
    fn since(&self, now: Instant) -> Option<f32> {
        let at = self.at(now);
        (self.held.is_some() || at < self.plan.lasts()).then_some(at)
    }

    /// If something of it has stopped where the tag under the window now
    /// is (the tag moved under it), it goes on at once.
    fn move_off(&mut self, now: Instant, tag: Option<(f32, f32)>) {
        if self.held.is_some() || self.plan.cut.is_some() {
            return;
        }
        let at = self.at(now);
        let p = self.plan.p();
        let on_it = self.plan.figures(at).iter().any(|figure| {
            let wide = figure.shape.size().0 as f32 * p;
            figure.stopped() && !clear_of_tag(figure.x, wide, p, tag)
        });
        if on_it {
            self.plan.cut = Some(at);
        }
    }

    /// Whether it has been looked at lately enough to be carried on with:
    /// not much later than it asked to be, and with the clock on the wall
    /// gone on about as far as the app's own time since the last look.
    fn kept_up(&self, now: Instant, wall: Option<f64>) -> bool {
        let late = now.saturating_duration_since(self.expects).as_secs_f64();
        let app = now.saturating_duration_since(self.looked.0).as_secs_f64();
        let clock = wall
            .zip(self.looked.1)
            .map_or(0.0, |(wall, looked)| (wall - looked - app).abs());
        self.held.is_some() || late.max(clock) <= STALL
    }
}

/// What the clock says of the visits: one is due now, the next is so many
/// seconds off and which it is, or none comes for `AHEAD` hours.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Due {
    Now { kind: Kind, at: f64 },
    In(f64, Kind),
    Never,
}

/// The figures of a visit as they are now, and how large their pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub kind: Kind,
    pub pixel: u32,
    pub figures: Vec<Figure>,
}

/// What the window says of itself to the visits, each frame: the band at
/// the bottom (none while nothing may come), whether nothing else is
/// crossing it, whether the dog may go out (he is not, as the pet, asleep
/// in his place), and when the sleigh sets out in an hour (`hour` in
/// seconds since 1970, what it gives in seconds from that hour's start).
pub struct Stage<'a> {
    pub band: Option<Band>,
    pub clear: bool,
    pub dog_free: bool,
    pub flights: &'a dyn Fn(i64) -> Vec<f64>,
}

/// The visits: the one under way, if there is one, and the moment of the
/// last.
pub struct Runners {
    seed: u64,
    /// Whether they come by the clock. Offscreen they do not unless a
    /// test asks, so that none crosses a picture taken of something else.
    hourly: bool,
    /// For tests: how many seconds the clock they go by is ahead of the
    /// wall's.
    ahead: f64,
    visit: Option<Visit>,
    /// The moment of the last visit by the clock, in seconds since 1970:
    /// a moment has one visit, and an earlier one none after it.
    done: Option<f64>,
    /// When the dog is back in his place after a chase cut short.
    returning: Option<Instant>,
}

impl Runners {
    pub fn new(seed: u64, hourly: bool) -> Self {
        Self {
            seed,
            hourly,
            ahead: 0.0,
            visit: None,
            done: None,
            returning: None,
        }
    }

    /// Whether something of theirs is in sight, or about to be: a visit is
    /// under way.
    pub fn busy(&self) -> bool {
        self.visit.is_some()
    }

    /// Whether the dog is out after the gingerbread man: from just before
    /// the two come in until just after they have gone (or the chase was
    /// cut short).
    pub fn dog_out(&self) -> bool {
        self.returning.is_some()
            || self
                .visit
                .as_ref()
                .is_some_and(|visit| visit.plan.kind == Kind::Chase)
    }

    /// The wall's time, as the visits go by it.
    fn shifted(&self, wall: Wall) -> Wall {
        let into = wall.into + self.ahead;
        let hours = (into / 3600.0).floor();
        Wall {
            hour: wall.hour + hours as i64 * 3600,
            into: into - hours * 3600.0,
        }
    }

    /// The moments of an hour's visits.
    fn hour(&self, hour: i64, flights: &dyn Fn(i64) -> Vec<f64>) -> Vec<(f64, Kind)> {
        moments(self.seed, hour, &perch::flights_near(hour, flights))
    }

    /// What the clock says is due: a moment of this hour that has come in
    /// the last second or two and has not had its visit; otherwise how
    /// long until the next, in this hour or one after, and which.
    fn due(&self, wall: Wall, flights: &dyn Fn(i64) -> Vec<f64>) -> Due {
        let wall = self.shifted(wall);
        let hour = self.hour(wall.hour, flights);
        let undone = |at: f64| self.done.is_none_or(|done| wall.hour as f64 + at > done);
        let now = |(at, _): &&(f64, Kind)| (0.0..LATE).contains(&(wall.into - at)) && undone(*at);
        if let Some((at, kind)) = hour.iter().find(now) {
            return Due::Now {
                kind: *kind,
                at: *at,
            };
        }
        if let Some((at, kind)) = hour.iter().find(|(at, _)| *at > wall.into) {
            return Due::In(at - wall.into, *kind);
        }
        (1..=AHEAD)
            .find_map(|hours| {
                let first = self
                    .hour(wall.hour + hours * 3600, flights)
                    .first()
                    .copied();
                first.map(|(at, kind)| Due::In(hours as f64 * 3600.0 + at - wall.into, kind))
            })
            .unwrap_or(Due::Never)
    }

    /// Whether there is anything for them to look at the window for now:
    /// a visit is under way, one is due by the clock, or the dog is on his
    /// way back.
    pub fn wanted(&self, wall: Option<Wall>, flights: &dyn Fn(i64) -> Vec<f64>) -> bool {
        let due = |wall: Wall| matches!(self.due(wall, flights), Due::Now { .. });
        self.busy() || self.returning.is_some() || wall.filter(|_| self.hourly).is_some_and(due)
    }

    /// The visit under way is over before its time: if it was a chase, the
    /// dog is back in his place a moment later.
    fn cut_short(&mut self, now: Instant) {
        if let Some(visit) = self.visit.take()
            && visit.plan.kind == Kind::Chase
        {
            self.returning = Some(now + Duration::from_secs_f32(RETURN));
        }
    }

    /// Let time pass. `grounded` is why nothing may come now, if nothing
    /// may. A visit sets out only at its moment, and only if nothing keeps
    /// it from it then; one under way is over as soon as something does,
    /// if it has not been looked at about when it asked to be, or if the
    /// window is not the size it set out in any more.
    ///
    /// Returns what the window is to do for it next, and what the pet is
    /// to do about it.
    pub fn tend(
        &mut self,
        now: Instant,
        wall: Option<Wall>,
        grounded: Option<Grounded>,
        stage: &Stage,
    ) -> (Next, Vec<Cue>) {
        let mut cues = Vec::new();
        if self.returning.is_some_and(|at| now >= at) {
            self.returning = None;
            cues.push(Cue::Home);
        }
        let secs = wall.map(|wall| wall.hour as f64 + wall.into);
        if let Some(visit) = &mut self.visit {
            let fits = stage.band.is_some_and(|band| {
                band.viewport == visit.plan.viewport && band.pixel() == Some(visit.plan.pixel)
            });
            if grounded.is_none() && fits && visit.kept_up(now, secs) {
                visit.move_off(now, stage.band.and_then(|band| band.tag));
                let given = visit.plan.cues();
                let since = visit.since(now);
                let upto = since.unwrap_or(f32::MAX);
                while let Some((at, cue)) = given.get(visit.cued).copied() {
                    if at > upto {
                        break;
                    }
                    cues.push(cue);
                    visit.cued += 1;
                }
                if let Some(since) = since {
                    visit.looked = (now, secs);
                    // (One kept for a picture goes nowhere.)
                    let next = match visit.held {
                        Some(_) => Next::Nothing,
                        None => {
                            let next =
                                visit.began + Duration::from_secs_f32(visit.plan.changes(since));
                            visit.expects = next;
                            Next::At(next)
                        }
                    };
                    return (self.or_back(next), cues);
                }
                // Across and gone: the dog is back.
                if visit.plan.kind == Kind::Chase {
                    cues.push(Cue::Back);
                }
                self.visit = None;
            } else {
                self.cut_short(now);
            }
        }
        // (Out of sight, the dog is back at once: nothing is drawn now.)
        if grounded.is_some() && self.returning.take().is_some() {
            cues.push(Cue::Home);
        }
        let Some(wall) = wall.filter(|_| self.hourly && grounded.is_none()) else {
            return (self.or_back(Next::Nothing), cues);
        };
        let next = match self.due(wall, stage.flights) {
            Due::Now { kind, at } => {
                let shifted = self.shifted(wall);
                let free = stage.clear && (kind != Kind::Chase || stage.dog_free);
                let plan = stage.band.filter(|_| free).and_then(|band| {
                    let seed = (shifted.hour as u64) ^ (at as u64).rotate_left(20) ^ self.seed;
                    Plan::new(kind, seed, &band)
                });
                match plan {
                    Some(plan) => {
                        self.done = Some(shifted.hour as f64 + at);
                        self.visit = Some(Visit::new(plan, now, secs, None));
                        let (next, more) = self.tend(now, Some(wall), grounded, stage);
                        cues.extend(more);
                        return (next, cues);
                    }
                    // Something else is crossing, the dog is asleep, or
                    // there is no room: it may yet set out in the second
                    // or two it has, and otherwise it is missed.
                    None => Next::At(now + Duration::from_millis(250)),
                }
            }
            // The next moment is still to come: the ones gone by (the app
            // was not open, the window not seen) are not made up.
            Due::In(wait, _) => Next::At(now + Duration::from_secs_f64(wait)),
            Due::Never => Next::Nothing,
        };
        (self.or_back(next), cues)
    }

    /// What the window is to do next, or sooner if the dog is to be back
    /// in his place before then.
    fn or_back(&self, next: Next) -> Next {
        match (next, self.returning) {
            (Next::At(at), Some(back)) => Next::At(at.min(back)),
            (Next::Nothing, Some(back)) => Next::At(back),
            (next, _) => next,
        }
    }

    /// For tests: set a visit of a kind out now, by a seed, or keep it so
    /// far through (0 to 1) for a picture. False if the band has no room
    /// for it.
    pub fn start(
        &mut self,
        now: Instant,
        kind: Kind,
        seed: u64,
        band: &Band,
        held: Option<f32>,
    ) -> bool {
        let Some(plan) = Plan::new(kind, seed, band) else {
            return false;
        };
        let held = held.map(|along| if along.is_nan() { 0.0 } else { along });
        self.visit = Some(Visit::new(
            plan,
            now,
            None,
            held.map(|along| along.clamp(0.0, 1.0)),
        ));
        true
    }

    /// For tests: keep the visit under way so far through it (0 to 1).
    /// False if there is none.
    pub fn hold(&mut self, along: f32) -> bool {
        let along = if along.is_nan() { 0.0 } else { along };
        self.visit
            .as_mut()
            .map(|visit| visit.held = Some(along.clamp(0.0, 1.0)))
            .is_some()
    }

    /// Put away the visit under way, if there is one: it is cut short.
    pub fn off(&mut self, now: Instant) {
        self.cut_short(now);
    }

    /// For tests: come by the clock from now on, the next visit due so
    /// many seconds from now: the first visit to come with none in the
    /// `secs` before it, so that it is the next. (Nothing, if none comes
    /// for `AHEAD` hours.)
    pub fn due_in(&mut self, wall: Wall, secs: f64, flights: &dyn Fn(i64) -> Vec<f64>) {
        self.hourly = true;
        self.done = None;
        let shifted = self.shifted(wall);
        let all: Vec<f64> = (-1..=AHEAD)
            .flat_map(|hours| {
                let start = hours as f64 * 3600.0;
                self.hour(shifted.hour + hours * 3600, flights)
                    .into_iter()
                    .map(move |(at, _)| start + at)
            })
            .collect();
        let first = all.iter().enumerate().find(|(index, at)| {
            let alone = index
                .checked_sub(1)
                .is_none_or(|last| all[last] < *at - secs - LATE);
            **at > shifted.into && alone
        });
        if let Some((_, at)) = first {
            self.ahead += at - secs - shifted.into;
        }
    }

    /// When the next visit is due by the clock, and what it is: so many
    /// seconds from now. None if they do not come by the clock, or none
    /// comes for a day and more.
    pub fn next(
        &self,
        wall: Option<Wall>,
        flights: &dyn Fn(i64) -> Vec<f64>,
    ) -> Option<(f64, Kind)> {
        let wall = wall.filter(|_| self.hourly)?;
        match self.due(wall, flights) {
            Due::Now { kind, .. } => Some((0.0, kind)),
            Due::In(wait, kind) => Some((wait, kind)),
            Due::Never => None,
        }
    }

    /// What to draw, if a visit is under way.
    pub fn look(&self, now: Instant) -> Option<Look> {
        let visit = self.visit.as_ref()?;
        let since = visit.since(now)?;
        Some(Look {
            kind: visit.plan.kind,
            pixel: visit.plan.pixel,
            figures: visit.plan.figures(since),
        })
    }

    /// What is crossing and where, or when the next is due, or why none
    /// comes, in a line, for diagnostics. `lift` is how far above the
    /// bottom edge the first figure stands, in physical pixels.
    pub fn describe(
        &self,
        now: Instant,
        wall: Option<Wall>,
        grounded: Option<Grounded>,
        scale: f32,
        lift: Option<f32>,
        flights: &dyn Fn(i64) -> Vec<f64>,
    ) -> String {
        if let Some(grounded) = grounded {
            return format!("runner: none: {}", grounded.why());
        }
        let next = match (self.next(wall, flights), wall.filter(|_| self.hourly)) {
            (Some((wait, kind)), _) if wait <= 0.0 => format!("next {} now", kind.name()),
            (Some((wait, kind)), _) => format!("next {} in {wait:.0}s", kind.name()),
            (None, Some(_)) => "none due for two days".to_owned(),
            (None, None) => "none by the clock".to_owned(),
        };
        let crowded = wall.filter(|_| self.hourly).is_some_and(|wall| {
            let wall = self.shifted(wall);
            self.hour(wall.hour, flights).is_empty()
        });
        let next = if crowded {
            format!("{next} (none this hour: no room between the sleigh's flights)")
        } else {
            next
        };
        let visit = self.visit.as_ref();
        let Some((visit, look)) = visit.zip(self.look(now)) else {
            let back = if self.returning.is_some() {
                " (the dog is on his way back)"
            } else {
                ""
            };
            return format!("runner: none{back}, {next}");
        };
        let shown: Vec<&Figure> = look
            .figures
            .iter()
            .filter(|figure| figure.shape != Shape::Spray)
            .collect();
        let along = visit.since(now).unwrap_or(0.0) / visit.plan.lasts();
        let held = if visit.held.is_some() { " (held)" } else { "" };
        let place = match shown.first() {
            Some(first) => {
                let (wide, high) = first.shape.size();
                let p = look.pixel as f32;
                format!(
                    " at={:.0},{:.0} size={:.0}x{:.0}",
                    first.x / scale,
                    lift.unwrap_or(0.0) / scale,
                    wide as f32 * p / scale,
                    high as f32 * p / scale,
                )
            }
            None => " out of sight".to_owned(),
        };
        let poses: Vec<String> = shown
            .iter()
            .map(|figure| {
                format!(
                    "{} {} facing {}",
                    shape_name(figure.shape),
                    figure.pose,
                    if figure.mirrored { "left" } else { "right" }
                )
            })
            .collect();
        format!(
            "runner: {} along={along:.2}{held}{place} going {} lasts={:.1}s figures=[{}]{}, {next}",
            look.kind.name(),
            if visit.plan.rightward {
                "right"
            } else {
                "left"
            },
            visit.plan.lasts(),
            poses.join("; "),
            if self.dog_out() {
                " (the dog is out)"
            } else {
                ""
            },
        )
    }
}

fn shape_name(shape: Shape) -> &'static str {
    match shape {
        Shape::Reindeer => "reindeer",
        Shape::Penguin => "penguin",
        Shape::Spray => "spray",
        Shape::Gingerbread => "gingerbread man",
        Shape::Dog => "dog",
    }
}

#[cfg(test)]
mod tests;
