//! Now and then, in the months it snows and with the snow turned on,
//! something comes along the bottom of the window, under the sessions'
//! windows, and goes out at the other side: a red-nosed reindeer that
//! stops on its way to look up at the pet, two or three penguins sliding
//! by on their bellies, or, more rarely, a gingerbread man running for his
//! life with Cosmo, the shepherd dog, after him. They stand on the snow
//! that lies there, in front of it, and pass in front of the tag under the
//! window for a moment without ever stopping on it. They are only
//! pictures: nothing can be done to them, and a click where one is goes
//! to whatever is under it.
//!
//! When each comes is worked out from a seed and the hour, as the sleigh's
//! flights are: every hour has a reindeer and penguins, and one hour in
//! three a chase, each at a moment of its own, never within five minutes
//! of another or of the sleigh. A moment the window was not there for, or
//! that came while something else was crossing it, has no visit: none is
//! made up later, and one cut short (the window covered, the Mac put to
//! sleep) is over.
//!
//! Everything about a visit, once it has set out, is worked out from its
//! seed and how long ago it set out: where each figure is, which frame it
//! shows and what it is doing. So a visit is nothing more than a plan and
//! a start.

mod art;

use std::time::{Duration, Instant};

use crate::santa::{self, Grounded, Next, Wall};

use art::Sprite;

/// What the visits of the app are worked out from. It is the same every
/// time the app is opened, as the sleigh's is.
pub const SEED: u64 = 0x91e5_70a1_dee2_0b3c;
/// How far apart two visits are at the least, and a visit and a flight
/// of the sleigh, in seconds.
const APART: f64 = 300.0;
/// How many hours in each one have a chase.
const CHASES: f64 = 1.0 / 3.0;
/// How late a visit may set out, in seconds. A moment the app was not
/// awake for, or that came while something else crossed the window, is
/// missed.
const LATE: f64 = 2.0;
/// How long may pass between two looks at a visit. If more does (the Mac
/// slept, the app stood still), it is over: it does not carry on from the
/// middle of the window.
const STALL: f64 = 1.0;
/// While nothing in a visit moves, it is looked at again at least this
/// often, so that it is never thought to have stalled.
const STILL: f32 = 0.5;
/// How much of the band a figure walks in it leaves free above its head,
/// in its own pixels: it never touches what the band is under.
const AIR: f32 = 0.5;
/// How far a figure stops clear of the tag under the window, in its own
/// pixels.
const CLEAR: f32 = 2.0;

/// How fast the reindeer trots, in its own pixels a second, and how long
/// each frame of its trot is shown, in milliseconds.
const TROT: f32 = 60.0;
const TROT_MS: f32 = 110.0;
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

/// How fast the first penguin slides, in its own pixels a second; each
/// after it a little slower than the one before, so that none ever comes
/// up behind another; and how long after the one before each sets out, in
/// seconds.
const SLIDE: (f32, f32) = (150.0, 190.0);
const SLOWER: (f32, f32) = (0.88, 0.97);
const BEHIND: (f32, f32) = (0.3, 0.55);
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

/// How fast the gingerbread man runs, and the dog after him, in their own
/// pixels a second, and how long each frame of their running is shown.
const RUN: f32 = 80.0;
const RUN_MS: f32 = 90.0;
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

    /// How many of its pixels high the tallest of its figures is: what
    /// the band has to have room for.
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

/// Somewhere in the hour clear of every moment taken: in its middle fifty
/// minutes (so that it is clear of the hours either side, whatever they
/// have) and five minutes from each of the others, `chance` being how far
/// through all the time that leaves. None if it leaves none.
fn clear_of(chance: f64, taken: &[f64]) -> Option<f64> {
    let (from, to) = (APART, 3600.0 - APART);
    let mut cuts: Vec<(f64, f64)> = taken
        .iter()
        .map(|at| ((at - APART).max(from), (at + APART).min(to)))
        .filter(|(start, end)| start < end)
        .collect();
    cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut free = Vec::new();
    let mut at = from;
    for (start, end) in cuts {
        if start > at {
            free.push((at, start));
        }
        at = at.max(end);
    }
    if at < to {
        free.push((at, to));
    }
    let all: f64 = free.iter().map(|(start, end)| end - start).sum();
    if all <= 0.0 {
        return None;
    }
    let mut left = chance.clamp(0.0, 1.0) * all;
    for (start, end) in &free {
        if left < end - start {
            return Some(start + left);
        }
        left -= end - start;
    }
    free.last().map(|(_, end)| *end)
}

/// The moments of an hour's visits, in seconds from its start, earliest
/// first: its reindeer, its penguins and, one hour in three, its chase,
/// each anywhere in the hour that is five minutes clear of the others and
/// of the flights of the sleigh whose seed is `sleigh`. (Their first five
/// minutes and last five are left out, so they are clear of whatever the
/// hours either side have too.) The same whenever it is asked for.
pub fn moments(seed: u64, sleigh: u64, hour: i64) -> Vec<(f64, Kind)> {
    let flights = santa::Moments::of(sleigh, hour);
    let mut taken: Vec<f64> = [Some(flights.first), flights.second]
        .into_iter()
        .flatten()
        .collect();
    let chase = chance(seed, hour, 1) < CHASES;
    let kinds = [
        (chase, Kind::Chase, 2),
        (true, Kind::Reindeer, 3),
        (true, Kind::Penguins, 4),
    ];
    let mut moments = Vec::new();
    for (comes, kind, salt) in kinds {
        if !comes {
            continue;
        }
        if let Some(at) = clear_of(chance(seed, hour, salt), &taken) {
            taken.push(at);
            moments.push((at, kind));
        }
    }
    moments.sort_by(|a, b| a.0.total_cmp(&b.0));
    moments
}

/// The window as a visit has it: its size, how much of it is free above
/// its bottom edge all the way across (under the sessions' windows and
/// whatever else stays where it is), both in physical pixels, how many of
/// those there are to a point, the left and right edges of the tag under
/// the window, which the figures pass in front of but never stop on, and
/// how high the snow along the bottom lies, on the whole, in physical
/// pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    pub viewport: (u32, u32),
    pub room: f32,
    pub scale: f32,
    pub tag: Option<(f32, f32)>,
    pub bank: f32,
}

impl Band {
    /// How large each pixel of a visit's figures is in this band, in
    /// physical pixels: the size of the settled snow's (and the pet's) if
    /// there is room for the tallest of them so on top of the snow, or
    /// else the largest whole number at which there is, down to half that.
    /// Where the snow is too deep for them on top of it even so, the
    /// largest at which they fit the band, walking in front of the snow.
    /// None if they do not fit at half size: the visit does not come.
    pub fn pixel(&self, kind: Kind) -> Option<u32> {
        let usual = (2.0 * self.scale).round().max(1.0) as u32;
        let least = usual.div_ceil(2);
        let high = |pixel: u32| (kind.tallest() as f32 + AIR) * pixel as f32;
        let on_top = |pixel: &u32| high(*pixel) + self.bank.max(0.0) <= self.room;
        (self.viewport.0 > 0 && self.viewport.1 > 0)
            .then(|| {
                (least..=usual)
                    .rev()
                    .find(on_top)
                    .or_else(|| (least..=usual).rev().find(|pixel| self.fits(kind, *pixel)))
            })
            .flatten()
    }

    /// Whether a visit's figures fit the band at a size of pixel.
    fn fits(&self, kind: Kind, pixel: u32) -> bool {
        (kind.tallest() as f32 + AIR) * pixel as f32 <= self.room
    }

    /// How high the band has to be for a visit of a kind to come, in
    /// physical pixels.
    pub fn needs(&self, kind: Kind) -> f32 {
        let usual = (2.0 * self.scale).round().max(1.0) as u32;
        (kind.tallest() as f32 + AIR) * usual.div_ceil(2) as f32
    }
}

/// How far above the bottom edge of the window a figure stands, in
/// physical pixels: on the snow, `bank` being how high it lies under the
/// figure, but never so high that the figure reaches out of the band it
/// walks in (in a deep drift it walks in front of the snow instead), and
/// on a whole one of its pixels.
pub fn lift(bank: f32, room: f32, high: usize, pixel: u32) -> f32 {
    let pixel = pixel as f32;
    let most = ((room - (high as f32 + AIR) * pixel) / pixel)
        .floor()
        .max(0.0);
    (bank / pixel).round().clamp(0.0, most) * pixel
}

/// One figure as it is at a moment of a visit: which picture, which frame
/// of it, its left edge (in physical pixels, on whole pixels of its own),
/// whether it faces left, and what it is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Figure {
    pub shape: Shape,
    pub frame: usize,
    pub x: f32,
    pub mirrored: bool,
    pub pose: &'static str,
    /// Whether it is on its way: if none of a visit's are, nothing about
    /// it changes until the next thing it does.
    moving: bool,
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
    /// somewhere clear of the tag.
    stop: Option<f32>,
    sliders: Vec<Slider>,
}

impl Plan {
    /// A visit of a kind in a band, from a seed; none if the band has no
    /// room for it.
    pub fn new(kind: Kind, seed: u64, band: &Band) -> Option<Plan> {
        let pixel = band.pixel(kind)?;
        let roll = |salt: u64| chance(seed, 0, salt) as f32;
        let mut plan = Plan {
            kind,
            rightward: roll(1) < 0.5,
            viewport: band.viewport,
            pixel,
            stop: None,
            sliders: Vec::new(),
        };
        let between = |(low, high): (f32, f32), salt: u64| low + (high - low) * roll(salt);
        match kind {
            Kind::Reindeer => {
                plan.stop = plan.spot(between(STOPS, 2), art::REINDEER.width, band.tag);
            }
            Kind::Penguins => {
                let count = if roll(3) < 0.5 { 2 } else { 3 };
                let p = pixel as f32;
                let mut speed = between(SLIDE, 4) * p;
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
            }
            Kind::Chase => {}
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
        let fine = |x: f32| {
            let clear =
                tag.is_none_or(|(from, to)| x + wide + CLEAR * p <= from || x >= to + CLEAR * p);
            x >= 0.0 && x + wide <= width && clear
        };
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

    /// How long the visit lasts, in seconds: from when it sets out, with
    /// nothing yet in sight, until all of it has gone (and the dog, after
    /// a chase, is back in his place).
    pub fn lasts(&self) -> f32 {
        match self.kind {
            Kind::Reindeer => {
                let speed = TROT * self.p();
                let stops = if self.stop.is_some() {
                    2.0 * HALT + GAZE
                } else {
                    0.0
                };
                self.way(Shape::Reindeer) / speed + stops
            }
            Kind::Penguins => self
                .sliders
                .iter()
                .map(|slider| {
                    let up = if slider.stands.is_some() { UP_FOR } else { 0.0 };
                    slider.delay + self.way(Shape::Penguin) / slider.speed + up
                })
                .fold(0.0, f32::max),
            Kind::Chase => self.run_out() + BACK,
        }
    }

    /// When the dog has run out of sight after a chase: when he would
    /// have, as far behind the gingerbread man as he ever is.
    fn run_out(&self) -> f32 {
        let p = self.p();
        let behind = (art::GINGERBREAD.width as f32 + GAP.0 + GAP.1) * p;
        AWAY + (self.way(Shape::Dog) + behind) / (RUN * p)
    }

    /// When the pet is to do what about it, in seconds from when it set
    /// out. (That the dog is back is told when the visit is over.)
    fn cues(&self) -> Vec<(f32, Cue)> {
        match self.kind {
            Kind::Reindeer => self
                .stop
                .map(|stop| (stop / (TROT * self.p()) + HALT, Cue::Reindeer))
                .into_iter()
                .collect(),
            Kind::Penguins => Vec::new(),
            Kind::Chase => {
                let p = self.p();
                let half = (self.width() + art::GINGERBREAD.width as f32 * p) / 2.0;
                vec![(0.0, Cue::Off), (AWAY + half / (RUN * p), Cue::Chase)]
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
        let speed = TROT * self.p();
        let trot = |along: f32| Figure {
            shape,
            frame: (since * 1000.0 / TROT_MS) as usize % 4,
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
        if into < 2.0 * HALT + GAZE {
            return Some(still(STAND, !self.rightward, "standing"));
        }
        shown(stop + speed * (into - 2.0 * HALT - GAZE)).map(trot)
    }

    fn penguins(&self, since: f32) -> Vec<Figure> {
        let (penguin, spray) = (Shape::Penguin, Shape::Spray);
        let p = self.p();
        let mut figures = Vec::new();
        for slider in &self.sliders {
            let gone = since - slider.delay;
            if gone < 0.0 {
                continue;
            }
            let mut along = slider.speed * gone;
            let mut standing = None;
            if let Some(stands) = slider.stands {
                let up = gone - stands / slider.speed;
                if up >= UP_FOR {
                    along = stands + slider.speed * (up - UP_FOR);
                } else if up >= 0.0 {
                    along = stands;
                    standing = UP.iter().rev().find(|(from, ..)| up >= *from);
                }
            }
            if along >= self.way(penguin) {
                continue;
            }
            let x = self.place(along, penguin);
            if let Some((_, frame, back, pose)) = standing {
                figures.push(Figure {
                    shape: penguin,
                    frame: *frame,
                    x,
                    mirrored: self.rightward == *back,
                    pose,
                    moving: false,
                });
                continue;
            }
            // The snow it throws up, under its tail.
            let behind = (art::PENGUIN.width - SPRAY_UNDER) as f32 * p;
            figures.push(Figure {
                shape: spray,
                frame: (since * 1000.0 / SPRAY_MS) as usize % 2,
                x: self.place((along - behind).max(0.0), spray),
                mirrored: !self.rightward,
                pose: "spray",
                moving: true,
            });
            figures.push(Figure {
                shape: penguin,
                frame: ((since + slider.delay) * 1000.0 / WOBBLE_MS) as usize % 2,
                x,
                mirrored: !self.rightward,
                pose: "sliding",
                moving: true,
            });
        }
        figures
    }

    fn chase(&self, since: f32) -> Vec<Figure> {
        let p = self.p();
        let running = since - AWAY;
        if running < 0.0 || since >= self.run_out() {
            return Vec::new();
        }
        let ahead = RUN * p * running;
        let gap = GAP.0 + GAP.1 * (running * std::f32::consts::TAU / LUNGE).sin();
        let dog = ahead - (art::GINGERBREAD.width as f32 + gap) * p;
        let frame = (running * 1000.0 / RUN_MS) as usize;
        let figure = |shape: Shape, along: f32, frame: usize, pose| {
            (along >= 0.0 && along < self.way(shape)).then(|| Figure {
                shape,
                frame: frame % 4,
                x: self.place(along, shape),
                mirrored: !self.rightward,
                pose,
                moving: true,
            })
        };
        [
            figure(Shape::Dog, dog, frame + 2, "chasing"),
            figure(Shape::Gingerbread, ahead, frame, "running"),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// When anything about it next looks other than it does now, if
    /// nothing in it is on its way: so long after it set out. None while
    /// something moves (it is drawn frame by frame then).
    fn still_until(&self, since: f32) -> Option<f32> {
        let now = self.figures(since);
        if now.iter().any(|figure| figure.moving) {
            return None;
        }
        let mut then = since;
        while then < since + STILL {
            then += 0.01;
            if self.figures(then) != now {
                return Some(then);
            }
        }
        Some(since + STILL)
    }
}

/// One visit under way.
#[derive(Clone, Debug)]
struct Visit {
    plan: Plan,
    began: Instant,
    /// When it was last looked at: by the time the app keeps, and by the
    /// clock on the wall where that is known. (The first stands still
    /// while the Mac sleeps; the second does not.)
    looked: (Instant, Option<f64>),
    /// For a still: how far through it is kept, and it goes no further.
    held: Option<f32>,
    /// How many of its cues have been given.
    cued: usize,
}

impl Visit {
    /// How long since it set out, in seconds; none once it is over.
    fn since(&self, now: Instant) -> Option<f32> {
        let lasts = self.plan.lasts();
        if let Some(held) = self.held {
            return Some(held * lasts);
        }
        let since = now.saturating_duration_since(self.began).as_secs_f32();
        (since < lasts).then_some(since)
    }

    /// Whether it has been looked at lately enough to be carried on with.
    fn kept_up(&self, now: Instant, wall: Option<f64>) -> bool {
        let app = now.saturating_duration_since(self.looked.0).as_secs_f64();
        let clock = wall
            .zip(self.looked.1)
            .map_or(0.0, |(wall, looked)| (wall - looked).abs());
        self.held.is_some() || app.max(clock) <= STALL
    }
}

/// What the clock says of the visits: one is due now, or the next is so
/// many seconds off.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Due {
    Now { kind: Kind, at: f64 },
    In(f64, Kind),
}

/// The figures of a visit as they are now, and how large their pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub kind: Kind,
    pub pixel: u32,
    pub figures: Vec<Figure>,
}

/// The visits: the one under way, if there is one, and the moment of the
/// last.
pub struct Runners {
    seed: u64,
    /// The seed of the sleigh's flights, which the visits keep clear of.
    sleigh: u64,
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
}

impl Runners {
    pub fn new(seed: u64, hourly: bool) -> Self {
        Self {
            seed,
            sleigh: santa::SEED,
            hourly,
            ahead: 0.0,
            visit: None,
            done: None,
        }
    }

    /// Whether something of theirs is in sight, or about to be: a visit is
    /// under way.
    pub fn busy(&self) -> bool {
        self.visit.is_some()
    }

    /// Whether the dog is out after the gingerbread man: from just before
    /// the two come in until just after they have gone.
    pub fn dog_out(&self) -> bool {
        self.visit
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

    /// What the clock says is due: a moment of this hour that has come in
    /// the last second or two and has not had its visit; otherwise how
    /// long until the next, in this hour or the one after, and which.
    fn due(&self, wall: Wall) -> Due {
        let wall = self.shifted(wall);
        let hour = moments(self.seed, self.sleigh, wall.hour);
        let undone = |at: f64| self.done.is_none_or(|done| wall.hour as f64 + at > done);
        let now = |(at, _): &&(f64, Kind)| (0.0..LATE).contains(&(wall.into - at)) && undone(*at);
        if let Some((at, kind)) = hour.iter().find(now) {
            return Due::Now {
                kind: *kind,
                at: *at,
            };
        }
        let next = hour.iter().find(|(at, _)| *at > wall.into).copied();
        let (at, kind) = next.unwrap_or_else(|| {
            let (at, kind) = moments(self.seed, self.sleigh, wall.hour + 3600)[0];
            (at + 3600.0, kind)
        });
        Due::In(at - wall.into, kind)
    }

    /// Let time pass. `grounded` is why nothing may come now, if nothing
    /// may; `band` is the window as a visit has it (none while grounded);
    /// `clear` is whether nothing else is crossing the window. A visit
    /// sets out only at its moment, and only if nothing keeps it from it
    /// then; one under way is over as soon as something does, if it has
    /// not been looked at for a while, or if the window is not the size
    /// it set out in any more. While nothing may come nothing is asked for
    /// at all.
    ///
    /// Returns what the window is to do for it next, and what the pet is
    /// to do about it.
    pub fn tend(
        &mut self,
        now: Instant,
        wall: Option<Wall>,
        grounded: Option<Grounded>,
        band: Option<Band>,
        clear: bool,
    ) -> (Next, Vec<Cue>) {
        let mut cues = Vec::new();
        let secs = wall.map(|wall| wall.hour as f64 + wall.into);
        if let Some(visit) = &mut self.visit {
            let fits = band.is_some_and(|band| {
                band.viewport == visit.plan.viewport && band.fits(visit.plan.kind, visit.plan.pixel)
            });
            let since = visit.since(now);
            let on = grounded.is_none() && fits && visit.kept_up(now, secs);
            if on {
                let given = visit.plan.cues();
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
                    let next = match (visit.held, visit.plan.still_until(since)) {
                        // (One kept for a picture goes nowhere.)
                        (Some(_), _) => Next::Nothing,
                        (None, None) => Next::Flying,
                        (None, Some(until)) => {
                            Next::At(visit.began + Duration::from_secs_f32(until))
                        }
                    };
                    return (next, cues);
                }
                // Across and gone: the dog is back.
                if visit.plan.kind == Kind::Chase {
                    cues.push(Cue::Back);
                }
            }
            self.visit = None;
        }
        let Some(wall) = wall.filter(|_| self.hourly && grounded.is_none()) else {
            return (Next::Nothing, cues);
        };
        let next = match self.due(wall) {
            Due::Now { kind, at } => {
                let shifted = self.shifted(wall);
                let plan = band.filter(|_| clear).and_then(|band| {
                    let seed = (shifted.hour as u64) ^ (at as u64).rotate_left(20) ^ self.seed;
                    Plan::new(kind, seed, &band)
                });
                match plan {
                    Some(plan) => {
                        self.done = Some(shifted.hour as f64 + at);
                        self.visit = Some(Visit {
                            plan,
                            began: now,
                            looked: (now, secs),
                            held: None,
                            cued: 0,
                        });
                        return self.tend(now, Some(wall), grounded, band, clear);
                    }
                    // Something else is crossing, or there is no room: it
                    // may yet set out in the second or two it has, and
                    // otherwise it is missed.
                    None => Next::At(now + Duration::from_millis(250)),
                }
            }
            // The next moment is still to come: the ones gone by (the app
            // was not open, the window not seen) are not made up.
            Due::In(wait, _) => Next::At(now + Duration::from_secs_f64(wait)),
        };
        (next, cues)
    }

    /// Whether there is anything for them to look at the window for now:
    /// a visit is under way, or one is due by the clock.
    pub fn wanted(&self, wall: Option<Wall>) -> bool {
        let due = |wall: Wall| matches!(self.due(wall), Due::Now { .. });
        self.busy() || wall.filter(|_| self.hourly).is_some_and(due)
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
        self.visit = Some(Visit {
            plan,
            began: now,
            looked: (now, None),
            held: held.map(|along| along.clamp(0.0, 1.0)),
            cued: 0,
        });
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

    /// For tests: put away the visit under way, if there is one.
    pub fn off(&mut self) {
        self.visit = None;
    }

    /// For tests: come by the clock from now on, the next visit due so
    /// many seconds from now.
    pub fn due_in(&mut self, wall: Wall, secs: f64) {
        self.hourly = true;
        self.done = None;
        let wait = match self.due(wall) {
            Due::Now { .. } => 0.0,
            Due::In(wait, _) => wait,
        };
        self.ahead += wait - secs;
    }

    /// When the next visit is due by the clock, and what it is: so many
    /// seconds from now. None if they do not come by the clock.
    pub fn next(&self, wall: Option<Wall>) -> Option<(f64, Kind)> {
        let wall = wall.filter(|_| self.hourly)?;
        Some(match self.due(wall) {
            Due::Now { kind, .. } => (0.0, kind),
            Due::In(wait, kind) => (wait, kind),
        })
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
    ) -> String {
        if let Some(grounded) = grounded {
            return format!("runner: none: {}", grounded.why());
        }
        let next = match self.next(wall) {
            Some((wait, kind)) if wait <= 0.0 => format!("next {} now", kind.name()),
            Some((wait, kind)) => format!("next {} in {wait:.0}s", kind.name()),
            None => "none by the clock".to_owned(),
        };
        let visit = self.visit.as_ref();
        let Some((visit, look)) = visit.zip(self.look(now)) else {
            return format!("runner: none, {next}");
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
            "runner: {} along={along:.2}{held}{place} going {} figures=[{}]{}, {next}",
            look.kind.name(),
            if visit.plan.rightward {
                "right"
            } else {
                "left"
            },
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
