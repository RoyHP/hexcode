//! A present that floats: it drifts down from the sleigh, comes to a stop
//! in mid-air and hovers there, up and down a little, with its shadow under
//! it. Two in three do (see `Aim`); the rest land on an edge.
//!
//! Where it hovers belongs to the app's window and to nothing in it: it is
//! kept as a share of the window's width and height (`Home::Air`), so it is
//! at as sensible a place in a window of another size, all of it in sight,
//! and it stays whatever becomes of the sessions. It keeps a little room
//! about it (`Berth`), for its hovering, its glow and its shadow.
//!
//! It goes ahead of the sleigh, to an empty place if there is any
//! (`Ground::in_the_air`): of those the nearest to where the flight's seed
//! has it aim. What is empty is told by the words in the sessions' windows
//! (`Ground::words`), which are looked at once, as it leaves the sleigh,
//! and by whatever else is drawn. Only where there is no empty place ahead
//! does it cover something, as little as it can near there. Once it has
//! stopped it stays, whatever comes to be written under it. Only where one
//! of the things comes to be that a present is never over (see `Ground`)
//! does it move aside, to the nearest place that is clear, for as long as
//! that is there.
//!
//! It hovers by whole pixels of the screen, half a pixel of its own at a
//! time, and asks for a frame only when it moves: where the snow falls, for
//! none at all, since the window is drawn for the flakes. All that hover
//! keep to the same quarters of a second, so that five ask for no more
//! frames than four a second, and each is at another point of its round. It
//! keeps still while somebody types (see `wiggle::HUSH`).

use std::time::{Duration, Instant};

use super::{APART, Block, GRAVITY, Ground, Home, Leaving, On, RISE, Size, WIDTH, wiggle};

/// The room one keeps about it where it hovers, in its pixels, from what is
/// drawn of it at its lowest: to either side, above (what it goes up, and as
/// much again) and below (its shadow).
const SIDE: f32 = APART;
const ABOVE: f32 = 4.0;
const BELOW: f32 = 10.0;

/// Where one aims that floats: so far on from where it left the sleigh, in
/// the sleigh's pixels, and so far down from there, as a share of the
/// window's height (less than none is higher up); each somewhere between
/// these.
const ON: (f32, f32) = (20.0, 80.0);
const DOWN: (f32, f32) = (-0.06, 0.34);
/// How far apart the places are that are looked at, in its pixels.
const STEP: f32 = 4.0;
/// What a place costs, that the best may be taken: for being so far from
/// where it aims, as a share of the window's width and height together; for
/// covering anything, so much and so much more for each of its own size of
/// it; and for being across the top or the foot of a session's window, where
/// it would look like one that has landed, and badly, as much as for being
/// over words all of it. So one that does neither comes before any that
/// does, and in a window written full it is over the words.
const COST_OF_BEING_FAR: f32 = 2.0;
const COST_OF_COVERING: f32 = 3.0;
const COST_OF_ALL_OF_IT: f32 = 1.0;
const COST_OF_AN_EDGE: f32 = 4.5;
/// How little of its room may be over something for that to be nothing.
const NOTHING: f32 = 0.002;

/// The way down: at least so far, in its pixels, from the top of its toss;
/// so fast on the whole, in points a second; and for so long, in seconds.
const DRIFTS: f32 = 26.0;
const SPEED: f32 = 50.0;
const TAKES: (f32, f32) = (2.6, 5.0);
/// How fast it may go on at the most as it leaves, in points a second: about
/// as the sleigh does. One that goes far takes longer for it, up to so long.
const GOES_ON: f32 = 190.0;
const LONGEST: f32 = 6.5;
/// How far it sways to either side, in its pixels, and how long each sway
/// takes, there and back, in seconds, or a little less.
const SWAYS: f32 = 6.0;
const SWAY: f32 = 1.7;
/// By how much of its way it is as large as it will be.
const GROWN: f32 = 0.6;

/// How it hovers: how high it is, in halves of its pixels, at each quarter
/// of a second of a round of three.
const TICK: Duration = Duration::from_millis(250);
const ROUND: [u8; 12] = [0, 0, 1, 2, 3, 4, 4, 4, 3, 2, 1, 0];
/// How far on in its round each is after the one before it: of any five one
/// after another no two are at the same point.
const OUT_OF_STEP: u64 = 5;
/// How far ahead of the clock it is drawn, as a move is (see `wiggle`).
const EARLY: Duration = Duration::from_millis(12);

/// The room for the picture of a shadow, in a present's pixels, and how far
/// under the present's foot at its lowest that begins.
pub const SHADOW: (usize, usize) = (WIDTH, 7);
const UNDER: f32 = 3.0;
/// How dark a shadow is in its middle, and how strong the light is about it.
const DARK: f32 = 0.6;
const LIGHT: f32 = 0.32;
/// How far above its lowest a present has no shadow yet, in its pixels, as
/// it comes down.
const NO_SHADOW: f32 = 22.0;

/// What a flight's seed says of where its present goes: whether it floats or
/// lands on an edge, and where it aims if it floats (each from 0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aim {
    pub floats: bool,
    pub on: f32,
    pub down: f32,
}

impl Aim {
    /// One that lands on an edge, if there is a place on one.
    pub const LANDS: Aim = Aim {
        floats: false,
        on: 0.5,
        down: 0.5,
    };
    /// One that floats, half way between the least and the most.
    #[cfg(test)]
    pub const FLOATS: Aim = Aim {
        floats: true,
        ..Aim::LANDS
    };
}

fn between((from, to): (f32, f32), part: f32) -> f32 {
    from + (to - from) * part
}

/// The room one that floats keeps, from the middle of its foot where it is
/// at its lowest: to either side, up and down, in physical pixels.
#[derive(Clone, Copy, Debug)]
pub(super) struct Berth {
    half: f32,
    above: f32,
    below: f32,
}

impl Berth {
    pub(super) fn of(design: usize, pixel: u32) -> Berth {
        let size = Size::of(design, pixel);
        Berth {
            half: size.half + SIDE * size.pixel,
            above: size.high + ABOVE * size.pixel,
            below: BELOW * size.pixel,
        }
    }

    /// All of it, for one with the middle of its foot there.
    pub(super) fn at(&self, (x, y): (f32, f32)) -> Block {
        Block {
            from: (x - self.half, y - self.above),
            to: (x + self.half, y + self.below),
        }
    }

    /// Where the middle of its foot may not be (the edges aside), for it to
    /// be clear of something.
    fn shut(&self, block: &Block) -> Block {
        Block {
            from: (block.from.0 - self.half, block.from.1 - self.below),
            to: (block.to.0 + self.half, block.to.1 + self.above),
        }
    }

    /// Where it may be in a window of that size, all of its room in sight:
    /// from where to where, in whole pixels.
    fn within(&self, view: (f32, f32)) -> Option<Block> {
        let within = Block {
            from: (self.half.ceil(), self.above.ceil()),
            to: ((view.0 - self.half).floor(), (view.1 - self.below).floor()),
        };
        (within.to.0 >= within.from.0 && within.to.1 >= within.from.1).then_some(within)
    }
}

/// Whether a place is inside a part of the window, not at its edge.
fn inside(block: &Block, (x, y): (f32, f32)) -> bool {
    x > block.from.0 && x < block.to.0 && y > block.from.1 && y < block.to.1
}

/// The nearest place to one that is within a part of the window and in none
/// of `shut`, on a whole pixel. (That is the place itself, or one straight
/// beside, above or below it at the edge of one of those, or a corner of
/// them.)
fn nearest(within: &Block, shut: &[Block], wanted: (f32, f32)) -> Option<(f32, f32)> {
    let wanted = (
        wanted.0.round().clamp(within.from.0, within.to.0),
        wanted.1.round().clamp(within.from.1, within.to.1),
    );
    let open = |at: (f32, f32)| !shut.iter().any(|block| inside(block, at));
    if open(wanted) {
        return Some(wanted);
    }
    let across = shut
        .iter()
        .flat_map(|block| [block.from.0.floor(), block.to.0.ceil()]);
    let down = shut
        .iter()
        .flat_map(|block| [block.from.1.floor(), block.to.1.ceil()]);
    let (mut across, mut down): (Vec<f32>, Vec<f32>) = (across.collect(), down.collect());
    across.push(wanted.0);
    down.push(wanted.1);
    across.retain(|x| (within.from.0..=within.to.0).contains(x));
    down.retain(|y| (within.from.1..=within.to.1).contains(y));
    let far = |(x, y): (f32, f32)| (x - wanted.0).hypot(y - wanted.1);
    across
        .iter()
        .flat_map(|x| down.iter().map(|y| (*x, *y)))
        .filter(|at| open(*at))
        .min_by(|a, b| far(*a).total_cmp(&far(*b)))
}

/// A share of the way from one to another as it is kept, and back again:
/// fine enough for any window to come out at the pixel it went in at.
fn kept(from: f32, to: f32, at: f32) -> u16 {
    let share = if to > from {
        ((at - from) / (to - from)).clamp(0.0, 1.0)
    } else {
        0.5
    };
    (share * f32::from(u16::MAX)).round() as u16
}

fn told(from: f32, to: f32, share: u16) -> f32 {
    from + (to - from) * f32::from(share) / f32::from(u16::MAX)
}

impl Ground {
    /// Where one that floats may not have its foot, for what it is never
    /// over.
    fn shut_in_the_air(&self, berth: &Berth) -> Vec<Block> {
        let never = self.taken.iter().chain(&self.passing);
        never.map(|block| berth.shut(block)).collect()
    }

    /// What is kept of one that hovers with the middle of its foot there.
    pub fn air(&self, at: (f32, f32), design: usize, pixel: u32) -> Option<Home> {
        let within = Berth::of(design, pixel).within(self.view)?;
        let ((x0, y0), (x1, y1)) = (within.from, within.to);
        Some(Home::Air(kept(x0, x1, at.0), kept(y0, y1, at.1)))
    }

    /// Where one that is kept so hovers now: the middle of its foot at its
    /// lowest. That is where it stopped, or while something is there that it
    /// is never over, the nearest place that is clear of all of that;
    /// nowhere, if there is none.
    pub(super) fn hovers(
        &self,
        (across, down): (u16, u16),
        design: usize,
        pixel: u32,
    ) -> Option<(f32, f32)> {
        let berth = Berth::of(design, pixel);
        let within = berth.within(self.view)?;
        let wanted = (
            told(within.from.0, within.to.0, across),
            told(within.from.1, within.to.1, down),
        );
        nearest(&within, &self.shut_in_the_air(&berth), wanted)
    }

    /// Where one stops that leaves the sleigh to float: ahead of where it
    /// left, clear of what it is never over, and of all such places the
    /// nearest to where it aims that covers nothing (and is not across the top
    /// or the foot of a session's window); or if there is none, the one that covers
    /// least near there. If there is none
    /// ahead at all, one that is `sure` to come has the nearest behind.
    pub(super) fn in_the_air(&self, leaving: &Leaving, pixel: u32) -> Option<Home> {
        let berth = Berth::of(leaving.design, pixel);
        let within = berth.within(self.view)?;
        let (from, aim) = (leaving.from, leaving.aim);
        if !(from.0.is_finite() && from.1.is_finite()) {
            return None;
        }
        let ahead = Block {
            from: (within.from.0.max(from.0.ceil()), within.from.1),
            ..within
        };
        let aims_at = (
            from.0 + between(ON, aim.on) * leaving.sleigh as f32,
            from.1 + between(DOWN, aim.down) * self.view.1,
        );
        let shut = self.shut_in_the_air(&berth);
        let behind = || {
            let sure = leaving.sure.then_some(());
            sure.and_then(|()| nearest(&within, &shut, aims_at))
        };
        let best = self
            .emptiest(&berth, &ahead, &shut, aims_at, pixel)
            .or_else(behind)?;
        self.air(best, leaving.design, pixel)
    }

    /// The best of the places about where one aims (see `in_the_air`): of
    /// those a few pixels apart all over that part of the window, and of
    /// those right beside, above and below each thing there is, so that no
    /// empty one is missed, however narrow.
    fn emptiest(
        &self,
        berth: &Berth,
        within: &Block,
        shut: &[Block],
        aims_at: (f32, f32),
        pixel: u32,
    ) -> Option<(f32, f32)> {
        let step = STEP * pixel as f32;
        let over: Vec<&Block> = self.lain_on.iter().chain(&self.words).collect();
        // Every place from one end to the other that is looked at, `beside`
        // being those that something has beside it.
        let places = |from: f32, to: f32, aims_at: f32, beside: Vec<f32>| -> Vec<f32> {
            if from > to {
                return Vec::new();
            }
            let middle = aims_at.round().clamp(from, to);
            let (back, on) = ((middle - from) / step, (to - middle) / step);
            let steps = -(back as i32)..=on as i32;
            let mut all: Vec<f32> = steps.map(|nth| middle + nth as f32 * step).collect();
            all.extend(beside);
            all.extend([from, to]);
            all.retain(|at| (from..=to).contains(at));
            all.sort_by(f32::total_cmp);
            all.dedup();
            all
        };
        let clear = |block: &&Block| {
            let block = berth.shut(block);
            [block.from.1.floor(), block.to.1.ceil()]
        };
        let edges = shut
            .iter()
            .flat_map(|block| [block.from.1.floor(), block.to.1.ceil()]);
        let down = over.iter().flat_map(clear).chain(edges).collect();
        let room = (berth.above + berth.below) * 2.0 * berth.half;
        let mut best: Option<(f32, (f32, f32))> = None;
        for y in places(within.from.1, within.to.1, aims_at.1, down) {
            // What is beside it that far down: what it is never over, by
            // where its foot may not be; what it may lie over, and how high a
            // part of that; and the windows whose top or foot it is across.
            let shut: Vec<(f32, f32)> = (shut.iter())
                .filter(|block| y > block.from.1 && y < block.to.1)
                .map(|block| (block.from.0, block.to.0))
                .collect();
            let there: Vec<(f32, f32, f32)> = (over.iter())
                .filter_map(|block| {
                    let high = block.to.1.min(y + berth.below) - block.from.1.max(y - berth.above);
                    (high > 0.0).then_some((block.from.0, block.to.0, high))
                })
                .collect();
            // (A window's edge is its empty border away from what is written.)
            let across = |edge: f32| y - berth.above < edge && edge < y + berth.below;
            let edges: Vec<(f32, f32)> = (self.written.iter())
                .filter(|window| {
                    across(window.from.1 - self.sinks) || across(window.to.1 + self.sinks)
                })
                .map(|window| (window.from.0 - berth.half, window.to.0 + berth.half))
                .collect();
            let beside = (shut.iter().chain(&edges).copied())
                .chain(
                    there
                        .iter()
                        .map(|(from, to, _)| (from - berth.half, to + berth.half)),
                )
                .flat_map(|(from, to)| [from.floor(), to.ceil()]);
            for x in places(within.from.0, within.to.0, aims_at.0, beside.collect()) {
                if shut.iter().any(|(from, to)| x > *from && x < *to) {
                    continue;
                }
                let covers: f32 = (there.iter())
                    .map(|(from, to, high)| {
                        let wide = to.min(x + berth.half) - from.max(x - berth.half);
                        wide.max(0.0) * high
                    })
                    .sum::<f32>()
                    / room;
                let far = (x - aims_at.0).hypot(y - aims_at.1) / (self.view.0 + self.view.1);
                let mut cost = COST_OF_BEING_FAR * far;
                if covers > NOTHING {
                    cost += COST_OF_COVERING + COST_OF_ALL_OF_IT * covers;
                }
                if edges.iter().any(|(from, to)| x > *from && x < *to) {
                    cost += COST_OF_AN_EDGE;
                }
                if best.is_none_or(|(least, _)| cost < least) {
                    best = Some((cost, (x, y)));
                }
            }
        }
        best.map(|(_, at)| at)
    }
}

/// The way of one that floats: tossed up a little from the pile, or as high
/// as it takes to come down to where it stops, and from there down, slowly,
/// swaying to either side and slower and slower, until it stops. It goes on
/// the sleigh's way as it left it, less and less. In physical pixels and
/// seconds; its places are of the middle of its foot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Drift {
    from: (f32, f32),
    to: (f32, f32),
    top: f32,
    gravity: f32,
    up: f32,
    down: f32,
    pixel: f32,
    small: f32,
}

impl Drift {
    pub(super) fn new(leaving: &Leaving, to: (f32, f32), pixel: u32, scale: f32) -> Drift {
        let (from, size) = (leaving.from, Size::of(leaving.design, pixel));
        let scale = scale.max(0.1);
        // (Never above the window: what is up there cannot be seen.)
        let least = from.1.min(to.1);
        let top = (from.1 - RISE * size.pixel)
            .min(to.1 - DRIFTS * size.pixel)
            .max(size.high)
            .min(least);
        let gravity = GRAVITY * scale;
        let up = (2.0 * (from.1 - top).max(0.0) / gravity).sqrt();
        let slowly = ((to.1 - top) / (SPEED * scale)).clamp(TAKES.0, TAKES.1);
        let on = 2.0 * (to.0 - from.0).abs() / (GOES_ON * scale);
        Drift {
            from,
            to,
            top,
            gravity,
            up,
            down: slowly.max((on - up).min(LONGEST)),
            pixel: size.pixel,
            small: leaving.small(pixel),
        }
    }

    pub(super) fn takes(&self) -> f32 {
        self.up + self.down
    }

    /// How it is so long after it left.
    pub(super) fn at(&self, after: f32) -> On {
        let after = after.max(0.0);
        if after >= self.takes() {
            return On {
                at: self.to,
                grown: 1.0,
                lean: 0,
                sinks: true,
            };
        }
        let part = after / self.takes();
        let grown = self.small + (1.0 - self.small) * (part / GROWN).min(1.0);
        let on = 1.0 - (1.0 - part).powi(2);
        let x = self.from.0 + (self.to.0 - self.from.0) * on;
        if after < self.up {
            let left = self.up - after;
            return On {
                at: (x, self.top + self.gravity * left * left / 2.0),
                grown,
                lean: 0,
                sinks: false,
            };
        }
        let part = (after - self.up) / self.down;
        let sways = (self.down / SWAY).ceil();
        let turn = std::f32::consts::TAU * sways * part;
        let much = (std::f32::consts::PI * part).sin();
        let aside = SWAYS * self.pixel * much * turn.sin();
        let y = self.top + (self.to.1 - self.top) * part * part * (3.0 - 2.0 * part);
        On {
            at: (x + aside, y),
            grown,
            lean: (1.4 * much * turn.cos()).round() as i8,
            sinks: true,
        }
    }
}

/// The shadow under one that floats: the middle of its picture's top edge,
/// how wide it is, in the present's pixels, and how strong.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub at: (f32, f32),
    pub wide: usize,
    pub opacity: f32,
}

impl Shadow {
    /// Of one that hovers at `home`, the middle of its foot at its lowest,
    /// and is now so far above that, in physical pixels: the lower it is, the
    /// wider its shadow and the stronger.
    pub(super) fn under(home: (f32, f32), above: f32, design: usize, pixel: u32) -> Option<Shadow> {
        let size = Size::of(design, pixel);
        let above = above.max(0.0) / size.pixel;
        let strong = 1.0 - above / NO_SHADOW;
        let widest = (2.0 * size.half / size.pixel) as usize - 2;
        let less = 2 * above.round() as usize;
        (strong > 0.0).then(|| Shadow {
            at: (home.0, home.1 + UNDER * size.pixel),
            wide: widest.saturating_sub(less).max(8),
            opacity: strong,
        })
    }

    /// How large its picture is drawn for a present's pixels of that size.
    pub fn size(pixel: u32) -> (f32, f32) {
        let pixel = pixel as f32;
        (SHADOW.0 as f32 * pixel, SHADOW.1 as f32 * pixel)
    }

    /// Its picture, `SHADOW` pixels across and down, RGBA (premultiplied):
    /// dark in the middle and nothing at its edge, about it a little of the
    /// light the present gives, which is what it is told by where the ground
    /// is as dark as it.
    pub fn picture(design: usize, wide: usize) -> Vec<u8> {
        let (across, down) = SHADOW;
        let light = super::ribbon(design);
        let mut rgba = vec![0u8; across * down * 4];
        for (at, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = (at % across) as f32 + 0.5 - across as f32 / 2.0;
            let y = (at / across) as f32 + 0.5 - down as f32 / 2.0;
            let far = |half: f32, high: f32| (x / half).powi(2) + (y / high).powi(2);
            let half = wide as f32 / 2.0;
            let dark = (1.0 - far(half, 2.2)).clamp(0.0, 1.0).sqrt() * DARK;
            let glow = (1.0 - far(half + 5.0, 3.6)).clamp(0.0, 1.0) * LIGHT;
            // (None of the light in the dark of it.)
            let lit = glow * (1.0 - dark / DARK);
            let part = |value: u8| (f32::from(value) * lit).round() as u8;
            let cover = dark + (1.0 - dark) * glow * 0.35;
            *px = [
                part(light[0]),
                part(light[1]),
                part(light[2]),
                (255.0 * cover).round() as u8,
            ];
        }
        rgba
    }
}

/// How one that has stopped goes up and down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Hover {
    /// How many ticks of its round it has gone through.
    ticks: u64,
    /// Up to which tick of the clock they all keep to that was, once it has
    /// stopped and been seen.
    upto: Option<u64>,
}

/// The clock all that hover keep to: which tick it is on, given when it
/// began.
fn tick(began: Instant, now: Instant) -> u64 {
    let since = (now + EARLY).saturating_duration_since(began);
    (since.as_nanos() / TICK.as_nanos()) as u64
}

impl Hover {
    pub(super) fn new(serial: u64) -> Hover {
        Hover {
            ticks: serial.wrapping_mul(OUT_OF_STEP) % ROUND.len() as u64,
            upto: None,
        }
    }

    fn high(ticks: u64) -> u8 {
        ROUND[(ticks % ROUND.len() as u64) as usize]
    }

    /// How far above its lowest it is, in physical pixels: whole ones.
    pub(super) fn up(&self, pixel: u32) -> f32 {
        (u32::from(Self::high(self.ticks)) * pixel / 2) as f32
    }

    /// It is not to be seen just now: it goes on from here when it is.
    pub(super) fn unseen(&mut self) {
        self.upto = None;
    }

    /// Let its time pass, by the clock that began at `began`. It stands still
    /// for a while after something was `typed`. Returns when it next moves.
    pub(super) fn tend(&mut self, now: Instant, began: Instant, typed: Option<Instant>) -> Instant {
        let is = tick(began, now);
        // (From when it may move again, if that has been since it was last
        // looked at, or is still to come.)
        let still = typed.map_or(0, |typed| tick(began, typed + wiggle::HUSH));
        let from = self.upto.unwrap_or(is).max(still);
        self.ticks += is.saturating_sub(from);
        self.upto = Some(is);
        let high = Self::high(self.ticks);
        let moves = (1..).find(|on| Self::high(self.ticks + on) != high);
        let at = is.max(still) + moves.unwrap_or(1);
        began + TICK * u32::try_from(at).unwrap_or(u32::MAX)
    }
}

#[cfg(test)]
mod tests;
