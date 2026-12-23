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
//! It goes to an empty place if there is one (`Ground::in_the_air`): ahead of
//! the sleigh, of those the nearest to where the flight's seed has it aim, or a
//! little behind, where the sleigh leaves it behind. What is empty is told by the words in the sessions' windows
//! (`Ground::words`), which are looked at once, as it leaves the sleigh,
//! and by whatever else is drawn. Only where there is no such place
//! does it cover something, ahead, as little as it can near there. Once it has
//! its place it stays there, whatever comes to be under it: on its way down as
//! well as when it has stopped. Only where the window becomes too small for
//! its place does it make way, for as long as the window is (see `Aside` in
//! `present`).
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
/// How far behind where it left an empty place may be that it goes to rather
/// than cover something, in its pixels: as far as it can be left behind by the
/// sleigh without looking as if it were thrown back.
const BEHIND: f32 = 150.0;
/// How far apart the places are that are looked at, in its pixels, and how many
/// of them there are from one end of the window to the other at the most.
const STEP: f32 = 4.0;
const LOOKED_AT: f32 = 120.0;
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
/// One that stops behind where it left goes on with the sleigh a little first,
/// so far, in its pixels; and then comes back so fast at the most, in points a
/// second, if that takes no longer than any may.
const CARRIED: f32 = 14.0;
const COMES_BACK: f32 = 60.0;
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
pub const NO_SHADOW: f32 = 22.0;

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
    /// What is kept of one that hovers with the middle of its foot there.
    pub fn air(&self, at: (f32, f32), design: usize, pixel: u32) -> Option<Home> {
        let within = Berth::of(design, pixel).within(self.view)?;
        let ((x0, y0), (x1, y1)) = (within.from, within.to);
        Some(Home::Air(kept(x0, x1, at.0), kept(y0, y1, at.1)))
    }

    /// Where one that is kept so hovers now: the middle of its foot at its
    /// lowest. That is where it stopped, or if the window has become too small
    /// for that, the nearest place clear of the window's own buttons and of the
    /// other presents (`Ground::taken`); nowhere, if there is none.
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
        let shut: Vec<Block> = self.taken.iter().map(|block| berth.shut(block)).collect();
        nearest(&within, &shut, wanted)
    }

    /// Where one stops that leaves the sleigh to float. That is clear of what
    /// it is never over, and of all such places the nearest to where it aims
    /// that covers nothing (and is not across the top or the foot of a
    /// session's window): ahead of where it left, or if there is none ahead, so
    /// little behind that it is only left behind as the sleigh goes on
    /// (`BEHIND`). If there is none there either, it is the place ahead that
    /// covers least near where it aims. If there is no place ahead at all, one
    /// that is `sure` to come has the one so little behind that covers least,
    /// and if there is none there and it may go `far`, the best there is however
    /// far behind.
    pub(super) fn in_the_air(&self, leaving: &Leaving, pixel: u32, far: bool) -> Option<Home> {
        let berth = Berth::of(leaving.design, pixel);
        let within = berth.within(self.view)?;
        let (from, aim) = (leaving.from, leaving.aim);
        if !(from.0.is_finite() && from.1.is_finite()) {
            return None;
        }
        let aims_at = (
            from.0 + between(ON, aim.on) * leaving.sleigh as f32,
            from.1 + between(DOWN, aim.down) * self.view.1,
        );
        let there = There::new(self, &berth);
        let best = |least: f32, most: f32| {
            let part = Block {
                from: (within.from.0.max(least.ceil()), within.from.1),
                to: (within.to.0.min(most.floor()), within.to.1),
            };
            self.emptiest(&berth, &part, &there, aims_at, pixel)
        };
        let empty = |place: &(f32, (f32, f32))| place.0 < COST_OF_COVERING;
        let ahead = best(from.0, f32::MAX);
        let place = ahead.filter(empty).or_else(|| {
            let behind = best(from.0 - BEHIND * pixel as f32, from.0);
            let further = || far.then(|| best(f32::MIN, from.0)).flatten();
            let sure = || behind.or_else(further);
            (behind.filter(empty).or(ahead)).or_else(|| leaving.sure.then(sure).flatten())
        });
        let (_, at) = place?;
        self.air(at, leaving.design, pixel)
    }

    /// Where one that floats goes that is to move over from there: see
    /// `moved_over`.
    pub(super) fn air_beside(&self, at: (f32, f32), design: usize, pixel: u32) -> Option<Home> {
        let berth = Berth::of(design, pixel);
        let within = berth.within(self.view)?;
        let there = There::new(self, &berth);
        let near = super::NEAR * pixel as f32;
        let part = Block {
            from: (
                within.from.0.max((at.0 - near).ceil()),
                within.from.1.max((at.1 - near).ceil()),
            ),
            to: (
                within.to.0.min((at.0 + near).floor()),
                within.to.1.min((at.1 + near).floor()),
            ),
        };
        let best = |part: &Block| self.emptiest(&berth, part, &there, at, pixel);
        let (_, at) = best(&part).or_else(|| best(&within))?;
        self.air(at, design, pixel)
    }

    /// The best of the places in a part of the window about where one aims (see
    /// `in_the_air`), with what it costs: of those a few pixels apart all over
    /// that, and of those right beside, above and below each thing there is, so
    /// that no empty one is missed, however narrow.
    ///
    /// However much is written, that is done in a few thousandths of a second:
    /// it is done in the frame in which the present leaves the sleigh. (From
    /// where it aims up and down, until nothing further off can be better; and
    /// how much each place in a row covers is summed up going along it.)
    fn emptiest(
        &self,
        berth: &Berth,
        within: &Block,
        there: &There,
        aims_at: (f32, f32),
        pixel: u32,
    ) -> Option<(f32, (f32, f32))> {
        // Every place from one end to the other that is looked at, `beside`
        // being those that something has beside it.
        let places = |from: f32, to: f32, aims_at: f32, beside: &mut dyn Iterator<Item = f32>| {
            if from > to {
                return Vec::new();
            }
            let step = (STEP * pixel as f32).max((to - from) / LOOKED_AT);
            let middle = aims_at.round().clamp(from, to);
            let (back, on) = ((middle - from) / step, (to - middle) / step);
            let steps = -(back as i32)..=on as i32;
            let mut all: Vec<f32> = steps
                .map(|nth| (middle + nth as f32 * step).round())
                .collect();
            all.extend(beside);
            all.extend([from, to]);
            all.retain(|at| (from..=to).contains(at));
            all.sort_by(f32::total_cmp);
            all.dedup();
            all
        };
        let far = |off: f32| COST_OF_BEING_FAR * off / (self.view.0 + self.view.1);
        let mut rows = places(
            within.from.1,
            within.to.1,
            aims_at.1,
            &mut there.down.iter().copied(),
        );
        rows.sort_by(|a, b| (a - aims_at.1).abs().total_cmp(&(b - aims_at.1).abs()));
        let room = f64::from((berth.above + berth.below) * 2.0 * berth.half);
        let mut best: Option<(f32, (f32, f32))> = None;
        for y in rows {
            if best.is_some_and(|(least, _)| far((y - aims_at.1).abs()) >= least) {
                break;
            }
            // What is beside it that far down: what it is never over, by
            // where its foot may not be; what it may lie over; and the windows
            // whose top or foot it is across.
            let shut: Vec<(f32, f32)> = (there.shut.iter())
                .filter(|block| y > block.from.1 && y < block.to.1)
                .map(|block| (block.from.0, block.to.0))
                .collect();
            let over = there.beside(y - berth.above, y + berth.below);
            // (A window's edge is its empty border away from what is written.)
            let across = |edge: f32| y - berth.above < edge && edge < y + berth.below;
            let edges: Vec<(f32, f32)> = (self.written.iter())
                .filter(|window| {
                    across(window.from.1 - self.sinks) || across(window.to.1 + self.sinks)
                })
                .map(|window| (window.from.0 - berth.half, window.to.0 + berth.half))
                .collect();
            let mut beside = (shut.iter().chain(&edges).copied())
                .chain(
                    over.iter()
                        .map(|(block, _)| (block.0 - berth.half, block.1 + berth.half)),
                )
                .flat_map(|(from, to)| [from.floor(), to.ceil()]);
            let along = places(within.from.0, within.to.0, aims_at.0, &mut beside);
            let ends = Covered::ends(&over);
            let (mut left, mut right) = (Covered::new(&ends), Covered::new(&ends));
            for x in along {
                let covers = right.upto(x + berth.half) - left.upto(x - berth.half);
                if shut.iter().any(|(from, to)| x > *from && x < *to) {
                    continue;
                }
                let covers = (covers / room) as f32;
                let mut cost = far((x - aims_at.0).hypot(y - aims_at.1));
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
        best
    }
}

/// What there is in the window for one that looks for a place to hover.
struct There {
    /// Where its foot may not be, for what it is never over.
    shut: Vec<Block>,
    /// What it may lie over, from the top down, and how high the highest is.
    over: Vec<Block>,
    highest: f32,
    /// How far down its foot is just above each of all those, and just below.
    down: Vec<f32>,
}

impl There {
    fn new(ground: &Ground, berth: &Berth) -> There {
        let shut: Vec<Block> = ground.never().map(|block| berth.shut(block)).collect();
        // Words with a gap between them that it does not fit in are one thing
        // to it. (That is most of what is written: where there is much, a row
        // is a few things and not a hundred.)
        let mut over: Vec<Block> = Vec::with_capacity(ground.words.len() / 4);
        for words in &ground.words {
            match over.last_mut() {
                Some(last)
                    if last.from.1 == words.from.1
                        && last.to.1 == words.to.1
                        && (last.to.0..last.to.0 + 2.0 * berth.half).contains(&words.from.0) =>
                {
                    last.to.0 = words.to.0;
                }
                _ => over.push(*words),
            }
        }
        over.extend(&ground.lain_on);
        over.sort_by(|a, b| a.from.1.total_cmp(&b.from.1));
        let highest = over.iter().map(|block| block.to.1 - block.from.1);
        let highest = highest.fold(0.0, f32::max);
        let clear = over.iter().map(|block| berth.shut(block));
        let mut down: Vec<f32> = (clear.chain(shut.iter().copied()))
            .flat_map(|block| [block.from.1.floor(), block.to.1.ceil()])
            .collect();
        down.sort_by(f32::total_cmp);
        down.dedup();
        There {
            shut,
            over,
            highest,
            down,
        }
    }

    /// What it may lie over between two heights: from where to where across,
    /// and how high a part of each is between them.
    fn beside(&self, top: f32, bottom: f32) -> Vec<((f32, f32), f32)> {
        let first = (self.over).partition_point(|block| block.from.1 <= top - self.highest);
        let last = (self.over).partition_point(|block| block.from.1 < bottom);
        (self.over.get(first..last).unwrap_or_default().iter())
            .filter_map(|block| {
                let high = block.to.1.min(bottom) - block.from.1.max(top);
                (high > 0.0).then_some(((block.from.0, block.to.0), high))
            })
            .collect()
    }
}

/// How much is covered of what there is beside one, from the left up to a
/// place, which is asked for one place after another, each further on.
struct Covered<'a> {
    ends: &'a [(f32, f32)],
    at: f64,
    high: f64,
    sum: f64,
}

impl<'a> Covered<'a> {
    /// Where each thing begins and ends, from the left, and by how much what
    /// there is grows higher there, or lower.
    fn ends(over: &[((f32, f32), f32)]) -> Vec<(f32, f32)> {
        let ends = (over.iter()).flat_map(|((from, to), high)| [(*from, *high), (*to, -high)]);
        let mut ends: Vec<(f32, f32)> = ends.collect();
        ends.sort_by(|a, b| a.0.total_cmp(&b.0));
        ends
    }

    fn new(ends: &'a [(f32, f32)]) -> Covered<'a> {
        Covered {
            ends,
            at: 0.0,
            high: 0.0,
            sum: 0.0,
        }
    }

    fn upto(&mut self, x: f32) -> f64 {
        while let Some(((end, more), rest)) = self.ends.split_first()
            && *end <= x
        {
            self.sum += self.high * (f64::from(*end) - self.at);
            (self.at, self.high) = (f64::from(*end), self.high + f64::from(*more));
            self.ends = rest;
        }
        self.sum + self.high * (f64::from(x) - self.at)
    }
}

/// The way of one that floats: tossed up a little from the pile, or as high
/// as it takes to come down to where it stops, and from there down, slowly,
/// swaying to either side and slower and slower, until it stops. It goes on
/// the sleigh's way as it left it, less and less; or a little, and then slowly
/// back, where it stops behind that. In physical pixels and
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
        let on = if to.0 >= from.0 {
            2.0 * (to.0 - from.0) / (GOES_ON * scale)
        } else {
            1.5 * (from.0 - to.0) / (COMES_BACK * scale)
        };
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
        let far = self.to.0 - self.from.0;
        let x = if far >= 0.0 {
            self.from.0 + far * (1.0 - (1.0 - part).powi(2))
        } else {
            // (The most of what it is carried is at a third of its way.)
            let carried = CARRIED * self.pixel * 6.75 * part * (1.0 - part).powi(2);
            self.from.0 + carried + far * part * part * (3.0 - 2.0 * part)
        };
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
pub(super) mod tests;
