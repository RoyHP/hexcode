//! Two kinds of small visitor come to the windows in the months it snows,
//! with the snow turned on. A bird (a robin or a cardinal, as chance has
//! it) flies in at one side of the window, over the labels above the
//! windows, flares and drops onto the top edge of a session's window where
//! there is room for it, and stays a while: it hops along the edge now and
//! then, turns about, pecks at the snow there and cocks its head, and after
//! half a minute or so springs up and flies away out of the other side or
//! the same. It does not like to be crowded: it lands out of the pointer's
//! way, and the pointer coming near sends it off at once, away from the
//! pointer. Nor does it like its edge to move under it: when its window
//! moves or changes all at once, a panel opens over the windows, or
//! something comes to be on its seat, it starts up and flies off (a window
//! resized by hand carries it along). And an elf peeks out from behind a
//! window: from
//! behind its side, where there is empty space beside it, or up from behind
//! its top edge. He leans out, looks one way and then the other, blinks,
//! perhaps waves, and is gone again in a few seconds. From the side he lies
//! over, his body along behind the window and only his head out past its
//! edge, as from the top only his head is out over it.
//!
//! Both are only pictures. Nothing can be done to them, and a click where
//! they are goes to whatever is under them. The elf is drawn behind
//! everything, with the falling snow, so that the window he is behind
//! covers all of him but what peeks out; and he only peeks out where there
//! is nothing beside the edge that is read or clicked, so nothing can be
//! seen through or over him. The bird is drawn in front of the windows,
//! with the snow that has settled on them, and under a panel: it never sits
//! under one, as a panel opening sends it off, and it flies off under it.
//! It only passes over a label for a moment, as it flies, and never rests
//! on one.
//!
//! When they fall due is worked out from a seed and the hour, and nothing
//! else: about twice an hour a bird and three times an hour the elf, each
//! in a five minutes of the hour of its own. Neither knows of the other,
//! nor of the sleigh: one that falls due sets out when it is its turn (see
//! `turns`), at once if nothing else is on, and otherwise half a minute to
//! a minute after what was on has ended. The elf has his turn until he is
//! gone; a bird only until it has landed and settled: while it sits, and
//! when it flies off later, others may come, and keep clear of where it
//! sits. One that cannot set out when it is let go (there is nowhere to
//! land or to peek from, a bird is still here) does not come, and a moment
//! the window was not seen at is missed: neither is made up later. Where a
//! bird lands and where the elf peeks are found again whenever they are
//! drawn, from where the windows are then; a bird whose window is closed
//! or hidden is gone with it.
//!
//! While nothing moves nothing is asked for: a bird sitting still between
//! one hop and the next asks for a frame when it next does something, and
//! between visits there is only one wake-up, at the moment the next is due.
//!
//! After dark a third comes, a snowy owl, as a bird does: see `owl`.

mod art;
mod owl;

use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::santa::{
    Grounded, Next, Wall,
    present::{Block, Ground, Home, Ledge},
};
use crate::turns::{Act as Turn, Facts, Turns, Word};

pub use art::{BIRD_HEIGHT, BIRD_WIDTH, ELF_HEIGHT, ELF_WIDTH};
#[cfg(test)]
pub use owl::owl_moment;
pub use owl::owl_picture;

/// What the visits of the app are worked out from: the same every time it
/// is opened, as the sleigh's flights are.
pub const SEED: u64 = 0x0b1d_ca2d_e1f5_9e6a;
/// How large one of their pixels is, in points: as the pet's.
const POINTS: f32 = 2.0;

/// Each hour is so many stretches of so many seconds, and a visit is at
/// most one in a stretch, anywhere in it.
const SLOT: f64 = 300.0;
const SLOTS: usize = 12;
/// How late a visit may fall due, in seconds; later, it is missed. And
/// how long one let go may wait for the window to be looked over for it.
const LATE: f64 = 2.0;

/// How long a bird stays: between the two of these, in seconds.
const STAYS: (f32, f32) = (20.0, 40.0);
/// How far it hops, and how high, in art pixels.
const HOP: f32 = 3.0;
const HOP_HIGH: f32 = 2.5;
/// How near the pointer may come before it flies off, in widths of its
/// picture from its middle.
const SHY: f32 = 2.5;
/// How long may pass between two looks at a visit. A bird sitting still
/// is looked at every few seconds at the least; more than this, and the
/// app stood still or the Mac slept: the visit is over, and nothing
/// carries on from the middle of it.
const STALL: f64 = 6.0;
/// How much more the clock on the wall may say has passed than the app's
/// own time before it is taken that the Mac slept.
const SLEPT: f64 = 1.5;

/// How long each part of the elf's peek takes, in seconds: out, a look one
/// way and the other (each between the two of `LOOKS`), a blink, a moment
/// still, a wave if he waves, and back. So a peek is some four to five
/// seconds, and six or so with a wave.
const SLIDES_OUT: f32 = 0.45;
const LOOKS: (f32, f32) = (1.1, 1.6);
const BLINKS: f32 = 0.15;
const RESTS: f32 = 1.0;
const WAVES: f32 = 1.4;
/// How long his hand is one way, waving, before it is the other: four
/// times this way and that.
const WAGS: f32 = 0.175;
const DUCKS: f32 = 0.4;
/// How much of him there must be room to show, and how much of him shows
/// at the most, in art pixels: from behind a top edge, his hat down to his
/// eyes at the least, and to his chin at the most; from the side, lying
/// over, the same turned: his hat out to his eyes at the least (whichever
/// way he looks), out to his chin at the most, never his collar. Where
/// there is a choice he peeks where there is room for a good deal of him
/// (`AMPLE`): from behind a top edge a little below his eyes, from the side
/// a little past them.
const SIDE_LEAST: usize = art::ELF_SIDEWAYS_WIDTH - art::ELF_SIDEWAYS_EYES;
const SIDE_AMPLE: usize = 16;
const SIDE_MOST: usize = 17;
const TOP_LEAST: usize = art::ELF_EYES;
const TOP_AMPLE: usize = art::ELF_EYES + 2;
const TOP_MOST: usize = 17;

/// A number from 0 to 1 that looks like chance but is always the same for
/// a seed, an hour and what it is for.
fn chance(seed: u64, hour: i64, salt: u64) -> f64 {
    let mut n = (hour as u64)
        .wrapping_add(1)
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (seed.rotate_left(29) ^ salt).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ (n >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ (n >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((n ^ (n >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

/// The same, for one visit: from the seed it was given.
fn draw(seed: u64, salt: u64) -> f32 {
    chance(seed, 0, salt) as f32
}

/// How many physical pixels each of their pixels is.
pub fn pixel(scale: f32) -> u32 {
    (POINTS * scale).round().max(1.0) as u32
}

/// Which visitor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    Bird,
    Elf,
    Owl,
}

/// Which bird: one or the other, an even chance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Robin,
    Cardinal,
}

impl Kind {
    /// The bird a visit's seed gives.
    pub fn of(seed: u64) -> Kind {
        if draw(seed, 1) < 0.5 {
            Kind::Robin
        } else {
            Kind::Cardinal
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Robin => "robin",
            Kind::Cardinal => "cardinal",
        }
    }

    fn frames(self) -> &'static [art::Bird; 9] {
        match self {
            Kind::Robin => &art::ROBIN,
            Kind::Cardinal => &art::CARDINAL,
        }
    }

    fn palette(self) -> &'static [(char, [u8; 3])] {
        match self {
            Kind::Robin => art::ROBIN_PALETTE,
            Kind::Cardinal => art::CARDINAL_PALETTE,
        }
    }
}

/// A frame as a picture, RGBA, see-through around it, turned over if it is
/// to face the other way.
fn picture(rows: &[&str], palette: &[(char, [u8; 3])], mirrored: bool) -> Vec<u8> {
    let mut rgba = Vec::new();
    for row in rows {
        let mut put = |c: char| {
            let colour = palette.iter().find(|(key, _)| *key == c);
            rgba.extend(match colour {
                Some((_, [r, g, b])) => [*r, *g, *b, 0xff],
                None => [0; 4],
            });
        };
        if mirrored {
            row.chars().rev().for_each(&mut put);
        } else {
            row.chars().for_each(&mut put);
        }
    }
    rgba
}

/// How many frames a visitor has.
pub fn frames(who: Who) -> usize {
    match who {
        Who::Bird => art::ROBIN.len(),
        Who::Elf => art::ELF.len() + art::ELF_SIDEWAYS.len(),
        Who::Owl => owl::FRAMES,
    }
}

/// The size of a visitor's pictures, in art pixels. (The owl's are not
/// all one size: this is its size sitting; nor the elf's: this is his size
/// upright. See `frame_size`.)
pub fn size(who: Who) -> (usize, usize) {
    match who {
        Who::Bird => (BIRD_WIDTH, BIRD_HEIGHT),
        Who::Elf => (ELF_WIDTH, ELF_HEIGHT),
        Who::Owl => owl::frame_size(0),
    }
}

/// The size of one of a visitor's pictures, in art pixels.
pub fn frame_size(who: Who, frame: usize) -> (usize, usize) {
    match who {
        Who::Owl => owl::frame_size(frame),
        Who::Elf if frame % frames(who) >= art::SIDEWAYS => {
            (art::ELF_SIDEWAYS_WIDTH, art::ELF_SIDEWAYS_HEIGHT)
        }
        _ => size(who),
    }
}

/// A bird's frame as a picture, facing right or turned over.
pub fn bird_picture(kind: Kind, frame: usize, mirrored: bool) -> Vec<u8> {
    let frames = kind.frames();
    picture(&frames[frame % frames.len()], kind.palette(), mirrored)
}

/// One of the elf's frames as a picture, or turned over: upright, or from
/// `art::SIDEWAYS` on, lying over on his side.
pub fn elf_picture(frame: usize, mirrored: bool) -> Vec<u8> {
    let frame = frame % frames(Who::Elf);
    let rows: &[&str] = match frame.checked_sub(art::SIDEWAYS) {
        Some(sideways) => &art::ELF_SIDEWAYS[sideways],
        None => &art::ELF[frame],
    };
    picture(rows, art::ELF_PALETTE, mirrored)
}

// ---- when they come ---------------------------------------------------

/// A visit as the clock has it: how far into its hour, in seconds, which
/// visitor, and which stretch of the hour it is in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    pub at: f64,
    pub who: Who,
    pub slot: usize,
}

impl Moment {
    /// What the rest of a visit is worked out from: which bird, where it
    /// lands, how long it stays; where the elf peeks and what he does.
    fn seed(&self, seed: u64, hour: i64) -> u64 {
        let n = chance(seed, hour, 200 + self.slot as u64);
        (n * (1u64 << 53) as f64) as u64 ^ (hour as u64).rotate_left(17)
    }
}

/// The visits of an hour, the earliest first. A bird comes once, twice or
/// three times (twice as often as either of those), and the elf two, three
/// or four times; each in a stretch of the hour of its own, at a time in
/// it that chance gives. Nothing keeps one clear of another, or of
/// anything else: what is on when it falls due is the queue's to see to
/// (`turns`).
pub fn moments(seed: u64, hour: i64) -> Vec<Moment> {
    let coin = |salt: u64| usize::from(chance(seed, hour, salt) < 0.5);
    let birds = 1 + coin(1) + coin(2);
    let elves = 2 + coin(3) + coin(4);
    let mut free: Vec<usize> = (0..SLOTS).collect();
    let wanted = birds + elves;
    for index in 0..wanted {
        let left = free.len() - index;
        let pick =
            index + ((chance(seed, hour, 10 + index as u64) * left as f64) as usize).min(left - 1);
        free.swap(index, pick);
    }
    let mut chosen: Vec<(usize, Who)> = free[..wanted]
        .iter()
        .enumerate()
        .map(|(index, slot)| (*slot, if index < birds { Who::Bird } else { Who::Elf }))
        .collect();
    chosen.sort_by_key(|(slot, _)| *slot);
    chosen
        .into_iter()
        .map(|(slot, who)| Moment {
            at: SLOT * (slot as f64 + chance(seed, hour, 30 + slot as u64)),
            who,
            slot,
        })
        .collect()
}

/// The longest a visitor is on, for the queue, in seconds: a bird from
/// when it is let go until it has flown in and settled, the elf until he
/// is gone again; each with the moment it may wait for the window to be
/// looked over.
pub fn longest(who: Who) -> f64 {
    LATE + f64::from(match who {
        Who::Bird => CRUISE.1 + DROPS + SETTLES,
        Who::Elf => SLIDES_OUT + 2.0 * LOOKS.1 + BLINKS + RESTS + WAVES + DUCKS,
        Who::Owl => owl::LANDS,
    })
}

/// What the clock says of the visits: one is due now, the next is so
/// many seconds off (and whose it is), or none is due for a day and more.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Due {
    Now { hour: i64, moment: Moment },
    In(f64, Who),
    Never,
}

/// The time on the clock put so many seconds forward.
fn shifted(wall: Wall, by: f64) -> Wall {
    let into = wall.into + by;
    let hours = (into / 3600.0).floor();
    Wall {
        hour: wall.hour + hours as i64 * 3600,
        into: into - hours * 3600.0,
    }
}

// ---- what there is around them ----------------------------------------

/// Whose a window is that the elf can hide behind: a session's window, or
/// its preview in the stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Owner {
    Window(u64),
    Preview(u64),
}

/// Which edge of it he peeks from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Left,
    Right,
    Top,
}

impl Side {
    pub fn named(name: &str) -> Option<Side> {
        match name {
            "left" => Some(Side::Left),
            "right" => Some(Side::Right),
            "top" => Some(Side::Top),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
            Side::Top => "top",
        }
    }
}

/// A window nothing can be seen through, which hides what is behind it:
/// where it is, in physical pixels, and how round its corners are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cover {
    pub owner: Owner,
    pub from: (f32, f32),
    pub to: (f32, f32),
    pub radius: f32,
}

/// The window as the visitors find it: the edges a bird can land on and
/// all it and the elf keep clear of (every tile there is, and the presents
/// too, which may lie over those), the windows the elf can hide
/// behind, and how large the app's window is. Empty while a panel is open
/// over the windows: then there is nowhere for either. What only passes
/// over the window, as the pet's word bubble does, is `passing`: a visitor
/// keeps clear of it where it comes down, but one sitting minds it no more
/// than the pointer's shadow. It is words, not a thing that moves the
/// window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Around {
    pub ground: Ground,
    pub passing: Vec<Block>,
    pub covers: Vec<Cover>,
    pub viewport: (u32, u32),
}

impl Around {
    fn ledge(&self, home: Home) -> Option<&Ledge> {
        self.ground.ledges.iter().find(|ledge| ledge.home == home)
    }

    fn cover(&self, owner: Owner) -> Option<&Cover> {
        self.covers.iter().find(|cover| cover.owner == owner)
    }

    /// All that is taken: what the ground says, what is lain on, and what
    /// passes over it.
    fn taken(&self) -> impl Iterator<Item = &Block> {
        self.staying().chain(&self.passing)
    }

    /// What is taken and stays: all but what passes over the window. What
    /// one already sitting on an edge keeps clear of.
    fn staying(&self) -> impl Iterator<Item = &Block> {
        self.ground.taken.iter().chain(&self.ground.lain_on)
    }

    /// The stretch of an edge a bird standing at `x` (its picture's left
    /// side) has to itself: from where to where its picture's left side
    /// may go, keeping all of its picture clear of whatever is taken, at
    /// the top of a hop as well. If `x` itself is not clear, the stretch
    /// nearest it. None if there is no room on the edge at all.
    /// `sitting`, it is one already on the edge: what passes over the
    /// window is nothing to it.
    fn stretch(&self, ledge: &Ledge, pixel: u32, x: f32, sitting: bool) -> Option<(f32, f32)> {
        let size = pixel as f32;
        let high = BIRD_HEIGHT as f32 + HOP_HIGH.ceil();
        let room = (BIRD_WIDTH as f32 * size, high * size);
        self.stretch_for(ledge, pixel, room, x, sitting)
    }

    /// The same for anything that sits on an edge and is so wide and so
    /// high, in physical pixels.
    fn stretch_for(
        &self,
        ledge: &Ledge,
        pixel: u32,
        (wide, high): (f32, f32),
        x: f32,
        sitting: bool,
    ) -> Option<(f32, f32)> {
        let size = pixel as f32;
        let top = ledge.y - high;
        let (least, most) = (ledge.from.ceil(), (ledge.to - wide).floor());
        if !(most >= least && top >= 0.0 && x.is_finite()) {
            return None;
        }
        // (An art pixel of slack: an edge is the top of a window that is
        // itself taken, and the two meet, or as good as: the edge is where
        // the window is headed, and it may be drawn a point or two from it.)
        let passing = self.passing.iter().filter(|_| !sitting);
        let mut shut: Vec<(f32, f32)> = (self.staying().chain(passing))
            .filter(|block| block.to.1 > top + 0.5 && block.from.1 < ledge.y - size)
            .map(|block| (block.from.0 - wide, block.to.0))
            .filter(|(from, to)| *to > least && *from < most)
            .collect();
        shut.sort_by(|a, b| a.0.total_cmp(&b.0));
        // The open stretches between what is shut, left to right.
        let mut open = Vec::new();
        let mut at = least;
        for (from, to) in shut {
            if from > at {
                open.push((at, from.floor()));
            }
            at = at.max(to.ceil());
        }
        if most >= at {
            open.push((at, most));
        }
        open.into_iter()
            .filter(|(from, to)| to >= from)
            .min_by(|a, b| {
                let off = |(from, to): &(f32, f32)| (x - x.clamp(*from, *to)).abs();
                off(a).total_cmp(&off(b))
            })
    }

    /// How much room there is beside an edge of a window for the elf to
    /// show in, in physical pixels: from the edge to the nearest thing
    /// taken (or the app's window's own edge) in the band he would show
    /// in, which is `at` to `at + band` along the edge. Nothing taken that
    /// lies wholly on the window's side of the edge counts: there he is
    /// behind the window. `also` is taken besides.
    fn room(&self, cover: &Cover, side: Side, at: f32, band: f32, also: &[Block]) -> f32 {
        let across = |block: &Block| match side {
            Side::Left | Side::Right => block.to.1 > at && block.from.1 < at + band,
            Side::Top => block.to.0 > at && block.from.0 < at + band,
        };
        let (width, _) = (self.viewport.0 as f32, self.viewport.1 as f32);
        let edge = match side {
            Side::Left => cover.from.0,
            Side::Right => cover.to.0,
            Side::Top => cover.from.1,
        };
        let mut room = match side {
            Side::Left => edge,
            Side::Right => width - edge,
            Side::Top => edge,
        };
        for block in self.taken().chain(also).filter(|block| across(block)) {
            let reach = match side {
                Side::Left if block.from.0 < edge - 0.5 => edge - block.to.0,
                Side::Right if block.to.0 > edge + 0.5 => block.from.0 - edge,
                Side::Top if block.from.1 < edge - 0.5 => edge - block.to.1,
                _ => continue,
            };
            room = room.min(reach);
        }
        room.max(0.0)
    }
}

// ---- the bird -----------------------------------------------------------

/// What a bird does while it sits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Hop,
    Turn,
    Peck,
    Cock,
}

impl Act {
    const ALL: [Act; 4] = [Act::Hop, Act::Turn, Act::Peck, Act::Cock];

    fn lasts(self) -> f32 {
        match self {
            Act::Hop => 0.36,
            Act::Turn => 0.5,
            Act::Peck => PECKS * 4.0,
            Act::Cock => 1.4,
        }
    }
}

/// How long each dip of a bird's head, or each lift of it, lasts as it
/// pecks: its picture changes only that often.
const PECKS: f32 = 0.24;
/// How long, turning about, it faces out of the window, with a little hop,
/// before it faces the other way.
const TURNS: f32 = 0.16;

/// How fast a bird flies, in its own pixels a second, and how much faster
/// when it is startled.
const SPEED: f32 = 230.0;
const STARTLED: f32 = 1.7;
/// How long it flies in before it comes down, at the least and the most;
/// how long the end of that is, as it flares (wings up, its body tipped
/// back); and how long it then takes to drop onto its seat, and to settle.
const CRUISE: (f32, f32) = (0.8, 2.4);
const FLARES: f32 = 0.24;
const DROPS: f32 = 0.22;
const SETTLES: f32 = 0.22;
/// How long it takes to spring up off its seat, clear of the labels beside
/// it (less, startled), and then to fly away out of the window, at the
/// least and the most.
const SPRINGS: f32 = 0.24;
const AWAY: (f32, f32) = (0.6, 2.2);
/// How far its edge may move from one frame to the next, in its own
/// pixels, for it to stay where it is, as when a window is resized by hand.
/// More (the layout changed), and it is startled.
const JOLT: f32 = 3.0;

/// How it leaves: when (seconds into its visit), from where (its picture's
/// corner), which way (1 to the right, -1 to the left), whether it was
/// startled, and how long its spring up and its flight away take.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Off {
    at: f32,
    from: (f32, f32),
    dir: f32,
    startled: bool,
    springs: f32,
    away: f32,
}

impl Off {
    /// One leaving at `at` from `from`, out of the window as `around` has
    /// it.
    fn new(
        at: f32,
        from: (f32, f32),
        dir: f32,
        startled: bool,
        around: &Around,
        pixel: u32,
    ) -> Off {
        let path = away(from, dir, around, pixel);
        let speed = SPEED * pixel as f32 * if startled { STARTLED } else { 1.0 };
        let span = distance(path.rise, path.over) + distance(path.over, path.out);
        Off {
            at,
            from,
            dir,
            startled,
            springs: if startled {
                (distance(from, path.rise) / speed).clamp(0.06, SPRINGS)
            } else {
                SPRINGS
            },
            away: (span / speed).clamp(AWAY.0, AWAY.1),
        }
    }

    fn length(&self) -> f32 {
        self.springs + self.away
    }
}

/// Where a bird is in its visit.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    /// Flying in and landing, so many seconds into its visit.
    In(f32),
    /// On its edge, so many seconds after it landed (past its stay, and
    /// not yet sent off, it is as good as gone: see `Bird::leaving`).
    Sitting(f32),
    /// Flying off, so many seconds after it set off.
    Off(f32, Off),
    Over,
}

/// How a visit is kept: when it began, when it was last looked at (by the
/// app's time and the clock on the wall), and for a still, how far into
/// it (in seconds) it is kept.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Kept {
    began: Instant,
    looked: (Instant, Option<f64>),
    held: Option<f32>,
    /// The wake-up it last asked for, if it asked for one rather than
    /// frames: a stall is counted from then, not from the last look.
    asked: Option<Instant>,
}

impl Kept {
    fn new(now: Instant, wall: Option<f64>) -> Kept {
        Kept {
            began: now,
            looked: (now, wall),
            held: None,
            asked: None,
        }
    }

    /// How far into the visit it is, in seconds.
    fn time(&self, now: Instant) -> f32 {
        self.held
            .unwrap_or_else(|| now.saturating_duration_since(self.began).as_secs_f32())
    }

    /// The moment so far into the visit.
    fn when(&self, secs: f32) -> Instant {
        self.began + Duration::from_secs_f32(secs.max(0.0))
    }

    /// Whether it has been looked at lately enough to be carried on with,
    /// and take this look.
    fn kept_up(&mut self, now: Instant, wall: Option<f64>) -> bool {
        let app = now.saturating_duration_since(self.looked.0).as_secs_f64();
        let clock = wall
            .zip(self.looked.1)
            .map_or(app, |(wall, looked)| wall - looked);
        let since = self
            .asked
            .take()
            .map_or(self.looked.0, |asked| asked.max(self.looked.0));
        let late = now.saturating_duration_since(since).as_secs_f64();
        let up = self.held.is_some() || (late <= STALL && clock - app <= SLEPT);
        self.looked = (now, wall);
        up
    }

    /// Kept no more: it goes on from where it was kept.
    fn let_go(&mut self, now: Instant) {
        if let Some(held) = self.held.take() {
            self.began = now - Duration::from_secs_f32(held);
        }
    }
}

/// A window's top edge as a bird last found it: how high it is, and from
/// where to where along.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Edge {
    y: f32,
    from: f32,
    to: f32,
}

impl Edge {
    fn of(ledge: &Ledge) -> Edge {
        Edge {
            y: ledge.y,
            from: ledge.from,
            to: ledge.to,
        }
    }
}

/// How a bird's edge is now: as it was (or moved no more than a window
/// resized by hand moves it), with its seat still its own; moved or
/// changed under it all at once, gone from sight a moment (a panel over
/// it, its window on its way somewhere), or something come to be on its
/// seat, so that it starts up; or its window gone altogether.
enum Footing<'a> {
    Firm(&'a Ledge),
    Shaken,
    Gone,
}

#[derive(Clone, Debug, PartialEq)]
struct Bird {
    kind: Kind,
    home: Home,
    /// Where on its edge it sits, before any hops: its picture's left side,
    /// in physical pixels. It keeps to that place for as long as its edge
    /// is firm (see `Footing`).
    place: f32,
    edge: Edge,
    /// Which side of the app's window it comes in at, and how high above
    /// the labels by its edge it flies in (0 to 1, of its own height).
    from_left: bool,
    loft: f32,
    /// How long its flight in takes, landing and all, in seconds.
    flies_in: f32,
    stays: f32,
    /// What it does while it sits, and when: in seconds after it landed.
    acts: Vec<(f32, Act)>,
    kept: Kept,
    off: Option<Off>,
}

/// What a bird looks like at a moment of its sitting: which way it faces,
/// how far it has hopped along and how high it is off the edge (in art
/// pixels), its frame, and what it is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sat {
    right: bool,
    along: f32,
    lift: f32,
    frame: usize,
    act: Option<Act>,
}

/// The way a bird flies in to land at `seat`: from `start`, a few of its
/// pixels inside the side of the window it comes in at, curving toward
/// `over` to `flare`, above the labels by its seat, and then down. How
/// long the curve takes is the bird's to say.
struct Approach {
    start: (f32, f32),
    over: (f32, f32),
    flare: (f32, f32),
    seat: (f32, f32),
}

/// The way a bird flies off: straight up to `rise`, clear of the labels
/// beside where it was, and then curving toward `over` and out of the side
/// of the window at `out`.
struct Away {
    rise: (f32, f32),
    over: (f32, f32),
    out: (f32, f32),
}

fn distance(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn between(a: (f32, f32), b: (f32, f32), part: f32) -> (f32, f32) {
    (a.0 + (b.0 - a.0) * part, a.1 + (b.1 - a.1) * part)
}

/// Its wings as they beat, so many seconds in, a beat taking `ms` for
/// each picture.
fn beat(secs: f32, ms: f32) -> usize {
    art::BEAT[(secs * 1000.0 / ms) as usize % art::BEAT.len()]
}

fn away(from: (f32, f32), dir: f32, around: &Around, pixel: u32) -> Away {
    let size = pixel as f32;
    let (wide, high) = (BIRD_WIDTH as f32 * size, BIRD_HEIGHT as f32 * size);
    let width = around.viewport.0 as f32;
    let top = clear_above(around, from, pixel).min(from.1);
    let rise = (from.0, top);
    let out_y = (top - 1.5 * high).max(-0.3 * high).min(top);
    let out = (if dir > 0.0 { width } else { -wide }, out_y);
    let over = (rise.0 + dir * 0.3 * (out.0 - rise.0).abs(), out_y);
    Away { rise, over, out }
}

impl Bird {
    /// One that lands on `ledge` with its picture's left side at `place`,
    /// in the window as `around` has it, as a seed has it otherwise.
    #[allow(clippy::too_many_arguments)]
    fn new(
        seed: u64,
        kind: Kind,
        ledge: &Ledge,
        place: f32,
        now: Instant,
        wall: Option<f64>,
        around: &Around,
        pixel: u32,
    ) -> Bird {
        let stays = STAYS.0 + (STAYS.1 - STAYS.0) * draw(seed, 2);
        // Four things it does first, one of each in an order chance gives;
        // then any, until it is nearly time to go.
        let mut first = Act::ALL;
        for index in 0..first.len() {
            let pick =
                index + (draw(seed, 10 + index as u64) * (first.len() - index) as f32) as usize;
            first.swap(index, pick.min(Act::ALL.len() - 1));
        }
        let mut acts = Vec::new();
        let mut at = 0.8;
        for count in 0.. {
            let act = first.get(count).copied().unwrap_or_else(|| {
                Act::ALL[((draw(seed, 100 + count as u64) * 4.0) as usize).min(3)]
            });
            if at + act.lasts() > stays - 0.6 {
                break;
            }
            acts.push((at, act));
            at += act.lasts() + 1.0 + 2.2 * draw(seed, 300 + count as u64);
        }
        // It comes in at the side from which its way passes over least
        // of what is in the window (a label, the pet's word bubble); where
        // that is the same, at either side, as chance has it, but not one so
        // near where it lands that there would be no flight to see.
        let width = around.viewport.0 as f32;
        let wide = BIRD_WIDTH as f32 * pixel as f32;
        let middle = (place + wide / 2.0) / width.max(1.0);
        let chosen = draw(seed, 3) < 0.5;
        let near = |from_left: bool| {
            if from_left {
                middle < 0.25
            } else {
                middle > 0.75
            }
        };
        let mut bird = Bird {
            kind,
            home: ledge.home,
            place,
            edge: Edge::of(ledge),
            from_left: chosen,
            loft: draw(seed, 4),
            flies_in: 0.0,
            stays,
            acts,
            kept: Kept::new(now, wall),
            off: None,
        };
        bird.from_left = [chosen, !chosen]
            .into_iter()
            .min_by_key(|from_left| {
                bird.from_left = *from_left;
                let path = bird.approach(around, pixel);
                let over = crossings(around, pixel, |part| {
                    bezier(path.start, path.over, path.flare, part)
                });
                (over, near(*from_left))
            })
            .unwrap_or(chosen);
        let path = bird.approach(around, pixel);
        let span = distance(path.start, path.over) + distance(path.over, path.flare);
        let cruise = (span / (SPEED * pixel as f32)).clamp(CRUISE.0, CRUISE.1);
        bird.flies_in = cruise + DROPS + SETTLES;
        bird
    }

    /// How long its flight in takes before it comes down.
    fn cruise(&self) -> f32 {
        self.flies_in - DROPS - SETTLES
    }

    /// How long all of its visit takes, if it leaves when it means to.
    fn length(&self, around: &Around, pixel: u32) -> f32 {
        let off = self
            .off
            .unwrap_or_else(|| self.leaving(around, pixel, self.footing(around, pixel)));
        off.at + off.length()
    }

    fn stage(&self, time: f32) -> Stage {
        if let Some(off) = self.off.filter(|off| time >= off.at) {
            let since = time - off.at;
            return if since < off.length() {
                Stage::Off(since, off)
            } else {
                Stage::Over
            };
        }
        if time < self.flies_in {
            Stage::In(time.max(0.0))
        } else {
            Stage::Sitting(time - self.flies_in)
        }
    }

    /// What it is like so long after it landed.
    fn sat(&self, after: f32) -> Sat {
        let mut sat = Sat {
            right: self.from_left,
            along: 0.0,
            lift: 0.0,
            frame: art::STAND,
            act: None,
        };
        for (at, act) in &self.acts {
            if *at > after {
                break;
            }
            let into = after - at;
            let done = into >= act.lasts();
            let dir = if sat.right { 1.0 } else { -1.0 };
            match act {
                Act::Turn if into < TURNS => {
                    sat.frame = art::FRONT_ON;
                    sat.lift = (std::f32::consts::PI * into / TURNS).sin() * 1.5;
                }
                Act::Turn => sat.right = !sat.right,
                Act::Hop if done => sat.along += dir * HOP,
                Act::Hop => {
                    let part = into / act.lasts();
                    sat.along += dir * HOP * part;
                    sat.lift = 4.0 * HOP_HIGH * part * (1.0 - part);
                    sat.frame = art::HOP;
                }
                Act::Peck if !done => {
                    sat.frame = [art::PECK, art::STAND][(into / PECKS) as usize % 2];
                }
                Act::Cock if !done => sat.frame = art::COCK,
                _ => {}
            }
            if !done {
                sat.act = Some(*act);
            }
        }
        sat
    }

    /// How its edge is in the window as `around` has it.
    fn footing<'a>(&self, around: &'a Around, pixel: u32) -> Footing<'a> {
        let Home::Window(session) = self.home else {
            return Footing::Gone;
        };
        if !around.ground.sessions.contains(&session) {
            return Footing::Gone;
        }
        let Some(ledge) = around.ledge(self.home) else {
            return Footing::Shaken;
        };
        let moved = [
            ledge.y - self.edge.y,
            ledge.from - self.edge.from,
            ledge.to - self.edge.to,
        ]
        .iter()
        .fold(0.0f32, |most, by| most.max(by.abs()));
        let clear = around
            .stretch(ledge, pixel, self.place, true)
            .is_some_and(|(from, to)| self.place >= from - 1.0 && self.place <= to + 1.0);
        if moved > JOLT * pixel as f32 || !clear {
            Footing::Shaken
        } else {
            Footing::Firm(ledge)
        }
    }

    /// Where its picture's corner is while it sits, `after` landing, on
    /// its edge as it is now: at its place, and as far along as it has
    /// hopped within the stretch it has to itself.
    fn seat(&self, around: &Around, ledge: &Ledge, pixel: u32, after: f32) -> ((f32, f32), Sat) {
        let size = pixel as f32;
        let (from, to) = around
            .stretch(ledge, pixel, self.place, true)
            .unwrap_or((self.place, self.place));
        let sat = self.sat(after.max(0.0));
        let x = (self.place.clamp(from, to) + sat.along * size).clamp(from, to);
        let y = ledge.y - (BIRD_HEIGHT as f32 + sat.lift) * size;
        ((x.round(), y.round()), sat)
    }

    /// The same on its edge as it last found it: where it was a moment
    /// ago, for the one frame it is drawn there before it starts up.
    fn seat_was(&self, pixel: u32, after: f32) -> ((f32, f32), Sat) {
        let size = pixel as f32;
        let wide = BIRD_WIDTH as f32 * size;
        let sat = self.sat(after.max(0.0));
        let x = (self.place + sat.along * size)
            .clamp(self.edge.from, (self.edge.to - wide).max(self.edge.from));
        let y = self.edge.y - (BIRD_HEIGHT as f32 + sat.lift) * size;
        ((x.round(), y.round()), sat)
    }

    /// Its flight in, in the window as `around` has it, to its place on its
    /// edge as it last found it.
    fn approach(&self, around: &Around, pixel: u32) -> Approach {
        let size = pixel as f32;
        let (wide, high) = (BIRD_WIDTH as f32 * size, BIRD_HEIGHT as f32 * size);
        let width = around.viewport.0 as f32;
        let seat = (self.place, self.edge.y - high);
        let top = clear_above(around, seat, pixel).min(seat.1);
        let dir = if self.from_left { 1.0 } else { -1.0 };
        // It flares a little short of its seat, over the stretch of its
        // edge it has to itself, so that it comes down over nothing.
        let ledge = Ledge {
            home: self.home,
            y: self.edge.y,
            from: self.edge.from,
            to: self.edge.to,
        };
        let flare_x = around
            .stretch(&ledge, pixel, self.place, false)
            .map_or(seat.0, |(from, to)| {
                (seat.0 - dir * 0.6 * wide).clamp(from.min(seat.0), to.max(seat.0))
            });
        let flare = (flare_x, top);
        let cruise = (top - self.loft * high).max(top.min(0.0));
        let start = (
            if self.from_left {
                -wide + 2.0 * size
            } else {
                width - 2.0 * size
            },
            cruise,
        );
        let span = (flare.0 - start.0).abs();
        let over = (
            (start.0 + flare.0) / 2.0,
            (start.1.min(flare.1) - (0.08 * span).min(high)).max(-0.5 * high),
        );
        Approach {
            start,
            over,
            flare,
            seat,
        }
    }

    /// Where it is, which picture, and what it is doing, so many seconds
    /// into its flight in.
    fn coming(&self, path: &Approach, time: f32, pixel: u32) -> ((f32, f32), usize, &'static str) {
        let cruise = self.cruise();
        if time < cruise {
            let part = time / cruise;
            let eased = 1.0 - (1.0 - part).powf(1.6);
            let at = bezier(path.start, path.over, path.flare, eased);
            let left = cruise - time;
            return if left < FLARES / 2.0 {
                (at, art::FLARE, "coming down")
            } else if left < FLARES {
                (at, art::WINGS_UP, "coming down")
            } else {
                (at, beat(time, art::BEAT_MS as f32), "flying in")
            };
        }
        if time < cruise + DROPS {
            let part = (time - cruise) / DROPS;
            let eased = part * part * (3.0 - 2.0 * part);
            let at = between(path.flare, path.seat, eased);
            let frame = if part < 0.7 {
                art::FLARE
            } else {
                art::WINGS_OUT
            };
            return (at, frame, "landing");
        }
        // Down: a little bounce as it settles.
        let part = ((time - cruise - DROPS) / SETTLES).min(1.0);
        let lift = ((std::f32::consts::PI * part).sin() * 1.5).round() * pixel as f32;
        let frame = if part < 0.3 {
            art::WINGS_OUT
        } else {
            art::STAND
        };
        ((path.seat.0, path.seat.1 - lift), frame, "settling")
    }

    /// How it leaves when its time is up: from where it sits, the way it
    /// faces.
    fn leaving(&self, around: &Around, pixel: u32, footing: Footing) -> Off {
        let (from, sat) = match footing {
            Footing::Firm(ledge) => self.seat(around, ledge, pixel, self.stays),
            _ => self.seat_was(pixel, self.stays),
        };
        // The way it faces, unless the other way passes over less of what
        // is in the window.
        let facing = if sat.right { 1.0 } else { -1.0 };
        let dir = [facing, -facing]
            .into_iter()
            .min_by_key(|dir| {
                let path = away(from, *dir, around, pixel);
                crossings(around, pixel, |part| {
                    bezier(path.rise, path.over, path.out, part)
                })
            })
            .unwrap_or(facing);
        Off::new(self.flies_in + self.stays, from, dir, false, around, pixel)
    }

    /// Where it is and what it looks like at a moment of its visit.
    fn look(&self, now: Instant, around: &Around, pixel: u32) -> Option<Look> {
        let time = self.kept.time(now);
        let look = |(x, y): (f32, f32), frame: usize, right: bool, pose: &'static str| Look {
            who: Who::Bird,
            kind: Some(self.kind),
            x: x.round(),
            y: y.round(),
            pixel,
            frame,
            mirrored: !right,
            pose,
        };
        let footing = self.footing(around, pixel);
        let gone = matches!(footing, Footing::Gone);
        match self.stage(time) {
            Stage::In(_) if gone => None,
            Stage::In(time) => {
                let (at, frame, pose) = self.coming(&self.approach(around, pixel), time, pixel);
                Some(look(at, frame, self.from_left, pose))
            }
            Stage::Sitting(_) if gone => None,
            Stage::Sitting(after) if after < self.stays => {
                let (at, sat) = match footing {
                    Footing::Firm(ledge) => self.seat(around, ledge, pixel, after),
                    _ => self.seat_was(pixel, after),
                };
                let pose = match sat.act {
                    None => "sitting",
                    Some(Act::Hop) => "hopping",
                    Some(Act::Turn) => "turning about",
                    Some(Act::Peck) => "pecking",
                    Some(Act::Cock) => "cocking its head",
                };
                Some(look(at, sat.frame, sat.right, pose))
            }
            Stage::Sitting(after) => {
                let off = self.leaving(around, pixel, footing);
                off_look(off, after - self.stays, around, pixel, self.kind)
            }
            Stage::Off(since, off) => off_look(off, since, around, pixel, self.kind),
            Stage::Over => None,
        }
    }
}

/// Where a bird flying off is so many seconds after it set off, and how it
/// looks: a quick spring up, then away to the side with its wings beating.
/// None once it is out of the window.
fn off_look(off: Off, since: f32, around: &Around, pixel: u32, kind: Kind) -> Option<Look> {
    let path = away(off.from, off.dir, around, pixel);
    let ms = if off.startled {
        50.0
    } else {
        art::BEAT_MS as f32
    };
    let (at, frame, doing) = if since < off.springs {
        let part = since / off.springs;
        let eased = 1.0 - (1.0 - part) * (1.0 - part);
        let frame = if part < 0.35 {
            art::WINGS_UP
        } else {
            beat(since, ms)
        };
        (between(off.from, path.rise, eased), frame, "taking off")
    } else {
        let part = (since - off.springs) / off.away;
        if part >= 1.0 {
            return None;
        }
        let eased = if off.startled {
            1.0 - (1.0 - part).powf(1.5)
        } else {
            part * part * (3.0 - 2.0 * part)
        };
        let at = bezier(path.rise, path.over, path.out, eased);
        (at, beat(since, ms), "flying off")
    };
    Some(Look {
        who: Who::Bird,
        kind: Some(kind),
        x: at.0.round(),
        y: at.1.round(),
        pixel,
        frame,
        mirrored: off.dir < 0.0,
        pose: match (doing, off.startled) {
            ("taking off", true) => "taking off, startled",
            ("flying off", true) => "flying off, startled",
            (doing, _) => doing,
        },
    })
}

/// How much of a bird's way passes over what is taken in the window: at
/// how many of two dozen points along it (`at` gives where it is so far
/// along, from 0 to 1) its picture is over something.
fn crossings(around: &Around, pixel: u32, at: impl Fn(f32) -> (f32, f32)) -> usize {
    let size = pixel as f32;
    let (wide, high) = (BIRD_WIDTH as f32 * size, BIRD_HEIGHT as f32 * size);
    (0..=24)
        .map(|step| at(step as f32 / 24.0))
        .filter(|(x, y)| {
            let bird = Block {
                from: (*x, *y),
                to: (x + wide, y + high),
            };
            around.taken().any(|block| {
                block.from.0 < bird.to.0
                    && bird.from.0 < block.to.0
                    && block.from.1 < bird.to.1
                    && bird.from.1 < block.to.1
            })
        })
        .count()
}

/// Whether a bird whose picture covers `block` minds the pointer at a
/// point: it is within `SHY` widths of the bird's middle.
fn shy(block: &Block, pointer: (f32, f32), pixel: u32) -> bool {
    let middle = (
        (block.from.0 + block.to.0) / 2.0,
        (block.from.1 + block.to.1) / 2.0,
    );
    let (dx, dy) = (middle.0 - pointer.0, middle.1 - pointer.1);
    let reach = SHY * BIRD_WIDTH as f32 * pixel as f32;
    dx * dx + dy * dy < reach * reach
}

/// Where the corner of a bird's picture is when it is clear above the
/// labels beside where it sits at `seat` (a session's title, its tags, the
/// close button): all of it above the highest of those in the row it sits
/// in, within a width of it either side, and at least its own height above
/// its seat. What is further along, or higher (the window's own buttons in
/// the title bar), it may pass over the edge of on its way.
fn clear_above(around: &Around, seat: (f32, f32), pixel: u32) -> f32 {
    let size = pixel as f32;
    let (wide, high) = (BIRD_WIDTH as f32 * size, BIRD_HEIGHT as f32 * size);
    let feet = seat.1 + high;
    around
        .taken()
        .filter(|block| block.from.1 < feet - size && block.to.1 > seat.1)
        .filter(|block| block.from.1 > feet - 3.0 * high)
        .filter(|block| block.to.0 > seat.0 - wide && block.from.0 < seat.0 + 2.0 * wide)
        .map(|block| block.from.1)
        .fold(feet - high, f32::min)
        - high
}

/// A point along a curve from `from` to `to` that bends toward `over`.
fn bezier(from: (f32, f32), over: (f32, f32), to: (f32, f32), part: f32) -> (f32, f32) {
    let (a, b, c) = (
        (1.0 - part) * (1.0 - part),
        2.0 * (1.0 - part) * part,
        part * part,
    );
    (
        a * from.0 + b * over.0 + c * to.0,
        a * from.1 + b * over.1 + c * to.1,
    )
}

// ---- the elf ------------------------------------------------------------

/// What the elf is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Doing {
    Out,
    LooksOut,
    LooksBack,
    Blinks,
    Rests,
    Waves,
    Ducks,
}

#[derive(Clone, Debug, PartialEq)]
struct Elf {
    owner: Owner,
    side: Side,
    /// How far along the edge he peeks, from 0 to 1.
    share: f32,
    /// From behind a top edge, whether he looks right first.
    right_first: bool,
    looks: (f32, f32),
    waves: bool,
    kept: Kept,
}

impl Elf {
    fn new(
        seed: u64,
        owner: Owner,
        side: Side,
        share: f32,
        now: Instant,
        wall: Option<f64>,
    ) -> Elf {
        let look = |salt: u64| LOOKS.0 + (LOOKS.1 - LOOKS.0) * draw(seed, salt);
        Elf {
            owner,
            side,
            share,
            right_first: draw(seed, 22) < 0.5,
            looks: (look(23), look(24)),
            waves: draw(seed, 25) < 0.5,
            kept: Kept::new(now, wall),
        }
    }

    /// What he does, one after the other, and for how long.
    fn steps(&self) -> Vec<(Doing, f32)> {
        let mut steps = vec![
            (Doing::Out, SLIDES_OUT),
            (Doing::LooksOut, self.looks.0),
            (Doing::LooksBack, self.looks.1),
            (Doing::Blinks, BLINKS),
            (Doing::Rests, RESTS),
        ];
        if self.waves {
            steps.push((Doing::Waves, WAVES));
        }
        steps.push((Doing::Ducks, DUCKS));
        steps
    }

    fn length(&self) -> f32 {
        self.steps().iter().map(|(_, secs)| secs).sum()
    }

    /// What he is doing so far into his peek, how far into that (0 to 1),
    /// and when it ends; none once he is gone.
    fn doing(&self, time: f32) -> Option<(Doing, f32, f32)> {
        let mut at = 0.0;
        for (doing, secs) in self.steps() {
            if time < at + secs {
                return Some((doing, ((time - at) / secs).max(0.0), at + secs));
            }
            at += secs;
        }
        None
    }

    /// How much of him shows so far into his peek, from 0 to 1.
    fn shows(doing: Doing, part: f32) -> f32 {
        let ease = |part: f32| 1.0 - (1.0 - part) * (1.0 - part);
        match doing {
            Doing::Out => ease(part),
            Doing::Ducks => 1.0 - ease(part),
            _ => 1.0,
        }
    }

    fn look(&self, now: Instant, around: &Around, pixel: u32, also: &[Block]) -> Option<Look> {
        let (doing, part, _) = self.doing(self.kept.time(now))?;
        let place = place_elf(around, self.owner, self.side, self.share, pixel, also)?;
        let shown = (place.most * Self::shows(doing, part) / pixel as f32).round() * pixel as f32;
        let (x, y) = match self.side {
            Side::Left => (place.hidden.0 - shown, place.hidden.1),
            Side::Right => (place.hidden.0 + shown, place.hidden.1),
            Side::Top => (place.hidden.0, place.hidden.1 - shown),
        };
        // He looks out first, away from the window he is behind, and then
        // back; from behind a top edge, either way first. Turned over (from
        // behind a left edge) his right is the picture's left.
        let out = match self.side {
            Side::Top if !self.right_first => art::LEFT,
            _ => art::RIGHT,
        };
        let back = if out == art::RIGHT {
            art::LEFT
        } else {
            art::RIGHT
        };
        let (frame, pose) = match doing {
            Doing::Out => (art::FRONT, "sliding out"),
            Doing::LooksOut => (out, "looking one way"),
            Doing::LooksBack => (back, "looking the other way"),
            Doing::Blinks => (art::BLINK, "blinking"),
            Doing::Rests => (art::FRONT, "looking out"),
            Doing::Waves => {
                let wag = (part * WAVES / WAGS) as usize % 2;
                ([art::WAVE, art::WAVE_OVER][wag], "waving")
            }
            Doing::Ducks => (art::FRONT, "ducking back"),
        };
        // From the side he lies over: the same pose on his side.
        let frame = match self.side {
            Side::Left | Side::Right => art::SIDEWAYS + frame,
            Side::Top => frame,
        };
        Some(Look {
            who: Who::Elf,
            kind: None,
            x,
            y,
            pixel,
            frame,
            mirrored: self.side == Side::Left,
            pose,
        })
    }
}

/// Where the elf is when he is hidden behind a window's edge (his
/// picture's corner, every bit of him behind the window), and how far he
/// can come out from there (in physical pixels) and still show only over
/// empty stage.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Peek {
    hidden: (f32, f32),
    most: f32,
}

/// How large his picture is peeking from an edge, in physical pixels:
/// upright from behind a top edge, lying over from behind a side.
fn elf_size(side: Side, pixel: u32) -> (f32, f32) {
    let (wide, high) = match side {
        Side::Left | Side::Right => (art::ELF_SIDEWAYS_WIDTH, art::ELF_SIDEWAYS_HEIGHT),
        Side::Top => (ELF_WIDTH, ELF_HEIGHT),
    };
    (wide as f32 * pixel as f32, high as f32 * pixel as f32)
}

/// The least and the most of him that may show from an edge, in physical
/// pixels.
fn reach(side: Side, pixel: u32) -> (f32, f32) {
    let size = pixel as f32;
    match side {
        Side::Left | Side::Right => (SIDE_LEAST as f32 * size, SIDE_MOST as f32 * size),
        Side::Top => (TOP_LEAST as f32 * size, TOP_MOST as f32 * size),
    }
}

/// Where along an edge he can be: the range of his picture's corner along
/// it (from, to), straight edge only, with his whole picture behind the
/// window when hidden. None if the window is too small for him.
fn along(cover: &Cover, side: Side, pixel: u32) -> Option<(f32, f32)> {
    let (wide, high) = elf_size(side, pixel);
    let (span, across, start) = match side {
        Side::Left | Side::Right => (high, wide, (cover.from.1, cover.to.1)),
        Side::Top => (wide, high, (cover.from.0, cover.to.0)),
    };
    let depth = match side {
        Side::Left | Side::Right => cover.to.0 - cover.from.0,
        Side::Top => cover.to.1 - cover.from.1,
    };
    let (from, to) = (
        (start.0 + cover.radius).ceil(),
        (start.1 - cover.radius - span).floor(),
    );
    (to >= from && depth >= across).then_some((from, to))
}

/// Where the elf peeking from an edge so far along it is, if he can be
/// there: the window is there, the straight part of its edge has room
/// for him, and beside the edge there is room for the least of him.
fn place_elf(
    around: &Around,
    owner: Owner,
    side: Side,
    share: f32,
    pixel: u32,
    also: &[Block],
) -> Option<Peek> {
    let cover = around.cover(owner)?;
    let (from, to) = along(cover, side, pixel)?;
    let at = (from + share.clamp(0.0, 1.0) * (to - from)).round();
    peek_at(around, cover, side, at, pixel, also)
}

fn peek_at(
    around: &Around,
    cover: &Cover,
    side: Side,
    at: f32,
    pixel: u32,
    also: &[Block],
) -> Option<Peek> {
    let size = pixel as f32;
    let (wide, high) = elf_size(side, pixel);
    let band = match side {
        Side::Left | Side::Right => high,
        Side::Top => wide,
    };
    // (A pixel clear of whatever is beside him.)
    let room = around.room(cover, side, at, band, also) - size;
    let (least, most) = reach(side, pixel);
    if room < least {
        return None;
    }
    let hidden = match side {
        Side::Left => (cover.from.0, at),
        Side::Right => (cover.to.0 - wide, at),
        Side::Top => (at, cover.from.1),
    };
    Some(Peek {
        hidden,
        most: (room.min(most) / size).floor() * size,
    })
}

/// Of all the places along one edge he could peek from, the one nearest
/// `share` of the way along it, as a share; none if there is none.
/// With `ample`, only places where all of him that may show can.
fn nearest_place(
    around: &Around,
    cover: &Cover,
    side: Side,
    share: f32,
    pixel: u32,
    also: &[Block],
    ample: bool,
) -> Option<f32> {
    let (from, to) = along(cover, side, pixel)?;
    let wanted = from + share * (to - from);
    let step = pixel as f32;
    let count = ((to - from) / step).floor() as usize;
    let enough = match side {
        Side::Left | Side::Right => SIDE_AMPLE,
        Side::Top => TOP_AMPLE,
    } as f32
        * step;
    let room = |peek: Peek| !ample || peek.most >= enough;
    (0..=count)
        .map(|index| from + index as f32 * step)
        .filter(|at| peek_at(around, cover, side, *at, pixel, also).is_some_and(room))
        .min_by(|a, b| (a - wanted).abs().total_cmp(&(b - wanted).abs()))
        .map(|at| {
            if to > from {
                (at - from) / (to - from)
            } else {
                0.0
            }
        })
}

// ---- what is drawn --------------------------------------------------------

/// What a visitor looks like now: where its picture's top-left corner is
/// and how large each of its pixels is (in physical pixels), which bird
/// (for the elf, nothing), which frame, whether turned over, and in a word
/// or two what it is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub who: Who,
    pub kind: Option<Kind>,
    pub x: f32,
    pub y: f32,
    pub pixel: u32,
    pub frame: usize,
    pub mirrored: bool,
    pub pose: &'static str,
}

impl Look {
    /// The part of the window its picture covers.
    pub fn bounds(&self) -> Block {
        let (wide, high) = frame_size(self.who, self.frame);
        let size = self.pixel as f32;
        Block {
            from: (self.x, self.y),
            to: (self.x + wide as f32 * size, self.y + high as f32 * size),
        }
    }
}

// ---- the visits -----------------------------------------------------------

/// A visit that has fallen due and waits for its turn: which, and what
/// the rest of it is worked out from.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Booked {
    who: Who,
    seed: u64,
}

/// A visit that has been let go, waiting for a frame that has looked the
/// window over (see `Perching::wants_survey`): which, its seed, and when
/// it was let go, by the clock (seconds since 1970).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pending {
    who: Who,
    seed: u64,
    due: f64,
}

/// What the bird, the elf and the owl look like now, those that are here.
pub type Looks = (Option<Look>, Option<Look>, Option<Look>);

/// How many hours on the next visit is looked for, before it is said that
/// none is due.
const LOOKS_AHEAD: i64 = 24;

/// The visitors: the bird and the elf there are, if any, what is due, and
/// the window as the last frame that looked it over found it.
pub struct Perching {
    seed: u64,
    /// For tests: visits by the clock even offscreen, and the clock put so
    /// far forward.
    clocked: bool,
    shift: f64,
    /// Whether Christmas is on still: the elf comes until it is over.
    christmas: bool,
    /// The moment of the last visit by the clock (set out or missed), in
    /// seconds since 1970: a moment has one visit, and an earlier none.
    done: Option<f64>,
    /// Those that have fallen due and wait for their turn: one of a kind
    /// at the most.
    booked: Vec<Booked>,
    pending: Option<Pending>,
    /// Whether `around` was looked over since the visit pending was let
    /// go.
    fresh: bool,
    bird: Option<Bird>,
    elf: Option<Elf>,
    owl: Option<owl::Owl>,
    /// Which hour of the day it is taken to be, for the owl: by the clock,
    /// or (for tests) always one hour.
    night: Night,
    around: Around,
    /// Where the pointer was when last looked, if it was over the window:
    /// a bird does not land near it.
    pointer: Option<(f32, f32)>,
    /// For tests: a frame is to look the window over.
    asked: bool,
    /// Which came last, for a step that keeps it at a point of its visit.
    last: Option<Who>,
    /// The visits of the hours last asked about, as `moments` has them:
    /// they are asked about on every frame, and an hour's never change.
    known: RefCell<Vec<(i64, Rc<[Moment]>)>>,
}

impl Default for Perching {
    fn default() -> Self {
        Self::new(SEED)
    }
}

/// Which hour of the day it is, as far as the owl goes: the clock's, or
/// one a test has said it always is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Night {
    Clock,
    Told(u32),
}

/// Of two things asked of the next frame, the more pressing.
fn sooner(a: Next, b: Next) -> Next {
    match (a, b) {
        (Next::Flying, _) | (_, Next::Flying) => Next::Flying,
        (Next::At(a), Next::At(b)) => Next::At(a.min(b)),
        (Next::At(at), Next::Nothing) | (Next::Nothing, Next::At(at)) => Next::At(at),
        (Next::Nothing, Next::Nothing) => Next::Nothing,
    }
}

/// The window as a bird finds it: with the room the owl takes, if it is
/// here, among what is taken. A bird that comes while the owl sits lands
/// clear of it, and hops no nearer.
fn for_bird<'a>(owl: Option<&owl::Owl>, around: &'a Around, pixel: u32) -> Cow<'a, Around> {
    match owl.and_then(|owl| owl.keeps(around, pixel)) {
        Some(room) => {
            let mut around = around.clone();
            around.ground.taken.push(room);
            Cow::Owned(around)
        }
        None => Cow::Borrowed(around),
    }
}

/// Whether any of a picture is in the app's window.
fn in_view(look: &Look, viewport: (u32, u32)) -> bool {
    let Block { from, to } = look.bounds();
    to.0 > 0.0 && to.1 > 0.0 && from.0 < viewport.0 as f32 && from.1 < viewport.1 as f32
}

impl Perching {
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            clocked: false,
            shift: 0.0,
            christmas: true,
            done: None,
            booked: Vec::new(),
            pending: None,
            fresh: false,
            bird: None,
            elf: None,
            owl: None,
            // (Tests must not depend on when they run: for them it is
            // always noon, unless a test says otherwise.)
            night: if cfg!(test) {
                Night::Told(12)
            } else {
                Night::Clock
            },
            around: Around::default(),
            pointer: None,
            asked: false,
            last: None,
            known: RefCell::default(),
        }
    }

    /// Say whether Christmas is on still.
    pub fn keep_christmas(&mut self, on: bool) {
        self.christmas = on;
    }

    /// Whether one may come at all, as the year goes.
    pub fn comes(&self, who: Who) -> bool {
        self.christmas || !Turn::of_visitor(who).of_christmas()
    }

    /// The visits of an hour (see `moments`), kept once worked out.
    fn moments_in(&self, hour: i64) -> Rc<[Moment]> {
        let mut known = self.known.borrow_mut();
        if let Some((_, visits)) = known.iter().find(|(known, _)| *known == hour) {
            return visits.clone();
        }
        let mut visits = moments(self.seed, hour);
        let owl = match (self.night, owl::told_hour()) {
            (Night::Told(told), _) | (Night::Clock, Some(told)) => {
                owl::owl_moment_told(self.seed, hour, told)
            }
            (Night::Clock, None) => owl::owl_moment_here(self.seed, hour),
        };
        if let Some(owl) = owl {
            visits.push(owl);
            visits.sort_by(|a, b| a.at.total_cmp(&b.at));
        }
        let visits: Rc<[Moment]> = visits.into();
        if known.len() >= LOOKS_AHEAD as usize + 2 {
            known.remove(0);
        }
        known.push((hour, visits.clone()));
        visits
    }

    /// Whether a visitor is on, for the queue (see `turns`): the elf from
    /// when he is let go until he is gone; a bird from when it is let go
    /// until it has flown in, landed and settled. A bird sitting on its
    /// edge is not, nor one flying off: others may come meanwhile, and
    /// keep clear of where it sits (`sits`).
    pub fn on(&self, now: Instant, who: Who) -> bool {
        let let_go = self.pending.is_some_and(|pending| pending.who == who);
        let here = match who {
            Who::Bird => self
                .bird
                .as_ref()
                .is_some_and(|bird| matches!(bird.stage(bird.kept.time(now)), Stage::In(_))),
            Who::Elf => self.elf.is_some(),
            Who::Owl => self.owl.as_ref().is_some_and(|owl| owl.arriving(now)),
        };
        let_go || here
    }

    /// Whether one of a kind was let go and waits for a frame to look
    /// the window over for it: it has not set out yet, and does not if
    /// there is nowhere for it.
    pub fn finding(&self, who: Who) -> bool {
        self.pending.is_some_and(|pending| pending.who == who)
    }

    /// Tell the queue which of them is on, and which was let go and is
    /// still finding its place (see `turns::Facts`).
    pub fn tell(&self, now: Instant, facts: &mut Facts) {
        for who in [Who::Bird, Who::Elf, Who::Owl] {
            let index = Turn::of_visitor(who).index();
            facts.pending[index] = self.finding(who);
            facts.on[index] = self.on(now, who) && !self.finding(who);
        }
    }

    /// Whether one of a kind is here, or about to be: then another of it
    /// does not come. Nor does the owl while a bird is here.
    fn here(&self, who: Who) -> bool {
        let let_go = self.pending.is_some_and(|pending| pending.who == who);
        let_go
            || match who {
                Who::Bird => self.bird.is_some(),
                Who::Elf => self.elf.is_some(),
                Who::Owl => self.owl.is_some() || self.bird.is_some(),
            }
    }

    /// Where a bird sits now, if one does, and the owl, on the window as
    /// the last frame found it: a bird's picture and the room above it
    /// that it hops into, the room the owl takes. Nothing else is to come
    /// there. Not one that flies, or is about to start up from where it
    /// was.
    pub fn sits(&self, now: Instant, pixel: u32) -> Vec<Block> {
        self.sitting(now, &self.around, pixel)
    }

    fn sitting(&self, now: Instant, around: &Around, pixel: u32) -> Vec<Block> {
        let owl = self.owl.as_ref();
        let bird = self.bird_sits(now, &for_bird(owl, around, pixel), pixel);
        bird.into_iter()
            .chain(owl.and_then(|owl| owl.sits(now, around, pixel)))
            .collect()
    }

    fn bird_sits(&self, now: Instant, around: &Around, pixel: u32) -> Option<Block> {
        let bird = self.bird.as_ref()?;
        let Stage::Sitting(after) = bird.stage(bird.kept.time(now)) else {
            return None;
        };
        let Footing::Firm(ledge) = bird.footing(around, pixel) else {
            return None;
        };
        if after >= bird.stays {
            return None;
        }
        let ((x, _), _) = bird.seat(around, ledge, pixel, after);
        let size = pixel as f32;
        Some(Block {
            from: (x, ledge.y - (BIRD_HEIGHT as f32 + HOP_HIGH.ceil()) * size),
            to: (x + BIRD_WIDTH as f32 * size, ledge.y),
        })
    }

    /// Whether a frame is to look the window over for them: only while
    /// one is here or due, or a test has asked. On every other frame
    /// nothing of the kind is worked out.
    pub fn wants_survey(&self) -> bool {
        self.bird.is_some()
            || self.elf.is_some()
            || self.owl.is_some()
            || self.pending.is_some()
            || self.asked
    }

    /// For tests: have the next frame look the window over.
    pub fn ask_survey(&mut self) {
        self.asked = true;
    }

    /// What the last frame that looked found. A bird whose edge is firm
    /// takes it as it is now, so that a window resized by hand carries it
    /// along; one whose edge was shaken keeps it as it was, to start up
    /// from there.
    pub fn saw(&mut self, around: Around, pixel: u32) {
        if self.bird.is_some() {
            let seen = for_bird(self.owl.as_ref(), &around, pixel);
            if let Some(bird) = &mut self.bird
                && let Footing::Firm(ledge) = bird.footing(&seen, pixel)
            {
                bird.edge = Edge::of(ledge);
            }
        }
        if let Some(owl) = &mut self.owl {
            owl.saw(&around, pixel);
        }
        self.around = around;
        self.fresh = true;
        self.asked = false;
    }

    /// Which bird is here, if one is.
    pub fn bird_kind(&self) -> Option<Kind> {
        self.bird.as_ref().map(|bird| bird.kind)
    }

    /// Whether the owl is here.
    pub fn owl_here(&self) -> bool {
        self.owl.is_some()
    }

    /// Whether the owl has just landed, the first time this is asked since
    /// it did; and then whether the pet is to say something of it.
    pub fn owl_landed(&mut self, now: Instant) -> Option<bool> {
        self.owl.as_mut()?.landed(now)
    }

    /// For tests: take it always to be this hour of the day, as far as the
    /// owl goes (or, with none, go by the clock).
    #[cfg(test)]
    pub fn tell_hour(&mut self, hour: Option<u32>) {
        self.night = hour.map_or(Night::Clock, Night::Told);
        self.known.borrow_mut().clear();
    }

    /// Whether the elf is here.
    #[cfg(test)]
    pub fn elf_here(&self) -> bool {
        self.elf.is_some()
    }

    /// If the elf is here, whether his pictures are turned over: he faces
    /// the one way all his peek.
    pub fn elf_turned(&self) -> Option<bool> {
        self.elf.as_ref().map(|elf| elf.side == Side::Left)
    }

    /// Whether the pointer at a point is near enough a sitting bird to send
    /// it off. (Only a sitting one: one in the air is going anyway.)
    pub fn shy_of(&self, now: Instant, pointer: (f32, f32), pixel: u32) -> bool {
        self.sits(now, pixel)
            .iter()
            .any(|block| shy(block, pointer, pixel))
    }

    /// What the clock says is due: a moment that has come in the last
    /// second or two and has had no visit; otherwise how long until the
    /// next, and whose it is; or that there is none in the next day.
    fn due(&self, wall: Wall) -> Due {
        let now = wall.hour as f64 + wall.into;
        let visits = self.moments_in(wall.hour);
        let undone = |at: f64| self.done.is_none_or(|done| wall.hour as f64 + at > done);
        let due = visits
            .iter()
            .find(|moment| (-0.001..LATE).contains(&(wall.into - moment.at)) && undone(moment.at));
        if let Some(moment) = due {
            return Due::Now {
                hour: wall.hour,
                moment: *moment,
            };
        }
        (0..=LOOKS_AHEAD)
            .map(|ahead| wall.hour + ahead * 3600)
            .find_map(|hour| {
                let visits = self.moments_in(hour);
                let next = visits.iter().find(|moment| hour as f64 + moment.at > now)?;
                Some(Due::In(hour as f64 + next.at - now, next.who))
            })
            .unwrap_or(Due::Never)
    }

    /// Let time pass. `grounded` is why there can be none now, if there
    /// cannot (out of season, the snow off, the window not seen): then
    /// whatever is here is gone at once, what waited is missed, and
    /// nothing is asked for. `hourly` is whether they come by the clock;
    /// `pointer` where the pointer is, if it is over the window; `pixel`
    /// how large their pixels are; and `turns` says when one that has
    /// fallen due may set out: at once, if nothing else is on.
    #[allow(clippy::too_many_arguments)]
    pub fn tend(
        &mut self,
        now: Instant,
        wall: Option<Wall>,
        grounded: Option<Grounded>,
        hourly: bool,
        pointer: Option<(f32, f32)>,
        pixel: u32,
        turns: &mut Turns,
    ) -> Next {
        if grounded.is_some() {
            self.bird = None;
            self.elf = None;
            self.owl = None;
            self.pending = None;
            self.forget(turns);
            return Next::Nothing;
        }
        self.pointer = pointer;
        let secs = wall.map(|wall| shifted(wall, self.shift));
        let clock = secs.map(|wall| wall.hour as f64 + wall.into);
        let bird = self.tend_bird(now, clock, pointer, pixel);
        let elf = self.tend_elf(now, clock, pixel);
        let owl = self.tend_owl(now, clock, pointer, pixel);
        let mut next = sooner(sooner(bird, elf), owl);
        let Some(wall) = secs else {
            self.pending = None;
            self.forget(turns);
            return next;
        };
        let clock = wall.hour as f64 + wall.into;
        // What waited and is let go now; what waits no more is missed.
        let mut go = None;
        self.booked
            .retain(|booked| match turns.word(Turn::of_visitor(booked.who)) {
                Word::Go => {
                    go = Some(*booked);
                    false
                }
                Word::Wait => true,
                Word::Gone => false,
            });
        // The moments that have come: each falls due, and is let go at
        // once if it is its turn.
        let by_clock = hourly || self.clocked;
        while by_clock && let Due::Now { hour, moment } = self.due(wall) {
            self.done = Some(hour as f64 + moment.at);
            // (Never two of a kind waiting; and while the one of its kind
            // is still here, none comes.)
            let waits = self.booked.iter().any(|booked| booked.who == moment.who);
            if waits || self.here(moment.who) || !self.comes(moment.who) {
                continue;
            }
            let booked = Booked {
                who: moment.who,
                seed: moment.seed(self.seed, hour),
            };
            match turns.due(Turn::of_visitor(moment.who), now) {
                Word::Go => go = Some(booked),
                _ => self.booked.push(booked),
            }
        }
        // Let go, it sets out as soon as a frame has looked the window
        // over. (Not if the one of its kind is still here: the queue sees
        // that it never set out.)
        let may = |booked: &Booked| !self.here(booked.who) && self.comes(booked.who);
        if let Some(booked) = go.filter(may) {
            self.pending = Some(Pending {
                who: booked.who,
                seed: booked.seed,
                due: clock,
            });
            self.fresh = false;
        }
        if let Some(pending) = self.pending {
            if self.fresh {
                self.pending = None;
                // (Nowhere to land or to peek from: missed.)
                let started = self.start(
                    now,
                    Some(clock),
                    pending.who,
                    pending.seed,
                    pixel,
                    (None, None),
                );
                if started.is_ok() {
                    next = Next::Flying;
                }
            } else if clock - pending.due > LATE {
                self.pending = None;
            } else {
                return Next::Flying;
            }
        }
        if !by_clock {
            return next;
        }
        let wait = match self.due(wall) {
            Due::In(wait, _) => wait,
            // (Nothing in the next day: a look again in an hour.)
            Due::Never => 3600.0 - wall.into,
            Due::Now { .. } => return Next::Flying,
        };
        sooner(next, Next::At(now + Duration::from_secs_f64(wait.max(0.0))))
    }

    /// What waited for its turn waits no more.
    fn forget(&mut self, turns: &mut Turns) {
        for booked in self.booked.drain(..) {
            turns.forget(Turn::of_visitor(booked.who));
        }
    }

    fn tend_bird(
        &mut self,
        now: Instant,
        clock: Option<f64>,
        pointer: Option<(f32, f32)>,
        pixel: u32,
    ) -> Next {
        if self.bird.is_none() {
            return Next::Nothing;
        }
        let around = &*for_bird(self.owl.as_ref(), &self.around, pixel);
        let Some(bird) = self.bird.as_mut() else {
            return Next::Nothing;
        };
        let (next, over) = 'tended: {
            if !bird.kept.kept_up(now, clock) {
                break 'tended (Next::Nothing, true);
            }
            let held = bird.kept.held.is_some();
            let flying = if held { Next::Nothing } else { Next::Flying };
            let time = bird.kept.time(now);
            let stage = bird.stage(time);
            let after = match stage {
                Stage::Over => break 'tended (Next::Nothing, true),
                // In the air on its way out: until it is out of sight.
                Stage::Off(..) => {
                    let seen = bird
                        .look(now, around, pixel)
                        .is_some_and(|look| in_view(&look, around.viewport));
                    let next = if seen { flying } else { Next::Nothing };
                    break 'tended (next, !seen);
                }
                Stage::In(_) => None,
                Stage::Sitting(after) => Some(after),
            };
            let footing = bird.footing(around, pixel);
            let ledge = match footing {
                // Its window is gone: so is it, there and then.
                Footing::Gone => break 'tended (Next::Nothing, true),
                // Its edge moved or changed all at once, went from sight, or
                // something came to be on its seat: it starts up from where
                // it was, and flies off.
                Footing::Shaken => {
                    let from = bird
                        .look(now, around, pixel)
                        .map_or(bird.seat_was(pixel, after.unwrap_or(0.0)).0, |look| {
                            (look.x, look.y)
                        });
                    let right = after.map_or(bird.from_left, |after| bird.sat(after).right);
                    let dir = if right { 1.0 } else { -1.0 };
                    bird.off = Some(Off::new(time, from, dir, true, around, pixel));
                    bird.kept.let_go(now);
                    break 'tended (Next::Flying, false);
                }
                Footing::Firm(ledge) => ledge,
            };
            let Some(after) = after else {
                break 'tended (flying, false);
            };
            if after >= bird.stays {
                bird.off = Some(bird.leaving(around, pixel, Footing::Firm(ledge)));
                break 'tended (flying, false);
            }
            let (at, sat) = bird.seat(around, ledge, pixel, after);
            // The pointer has come near: away from it, at once.
            if let Some(pointer) = pointer {
                let size = pixel as f32;
                let block = Block {
                    from: at,
                    to: (
                        at.0 + BIRD_WIDTH as f32 * size,
                        at.1 + BIRD_HEIGHT as f32 * size,
                    ),
                };
                if shy(&block, pointer, pixel) {
                    let dir = if (block.from.0 + block.to.0) / 2.0 >= pointer.0 {
                        1.0
                    } else {
                        -1.0
                    };
                    bird.off = Some(Off::new(time, at, dir, true, around, pixel));
                    bird.kept.let_go(now);
                    break 'tended (Next::Flying, false);
                }
            }
            if held {
                break 'tended (Next::Nothing, false);
            }
            // Sitting: a frame for each moment of a hop (and of the little
            // hop of turning about), one when its picture next changes as
            // it pecks, and otherwise one when it next does something.
            if sat.lift > 0.0 {
                break 'tended (Next::Flying, false);
            }
            let began = sat.act.and_then(|act| {
                let (at, _) = bird
                    .acts
                    .iter()
                    .rev()
                    .find(|(at, a)| *a == act && *at <= after)?;
                Some(*at)
            });
            let ends = sat.act.zip(began).map(|(act, at)| match act {
                Act::Peck => {
                    (at + PECKS * (((after - at) / PECKS).floor() + 1.0)).min(at + act.lasts())
                }
                Act::Turn if after - at < TURNS => at + TURNS,
                _ => at + act.lasts(),
            });
            let next = bird.acts.iter().map(|(at, _)| *at).find(|at| *at > after);
            let wake = ends.or(next).unwrap_or(bird.stays).min(bird.stays);
            let wake = bird.kept.when(bird.flies_in + wake);
            bird.kept.asked = Some(wake);
            (Next::At(wake), false)
        };
        if over {
            self.bird = None;
        }
        next
    }

    fn tend_owl(
        &mut self,
        now: Instant,
        clock: Option<f64>,
        pointer: Option<(f32, f32)>,
        pixel: u32,
    ) -> Next {
        let Some(owl) = self.owl.as_mut() else {
            return Next::Nothing;
        };
        let (next, over) = owl.tend(now, clock, &self.around, pointer, pixel);
        if over {
            self.owl = None;
        }
        next
    }

    fn tend_elf(&mut self, now: Instant, clock: Option<f64>, pixel: u32) -> Next {
        let also: Vec<Block> = self.sits(now, pixel).into_iter().collect();
        let Some(elf) = &mut self.elf else {
            return Next::Nothing;
        };
        let doing = elf.doing(elf.kept.time(now));
        let there = place_elf(&self.around, elf.owner, elf.side, elf.share, pixel, &also).is_some();
        if !elf.kept.kept_up(now, clock) || doing.is_none() || !there {
            self.elf = None;
            return Next::Nothing;
        }
        if elf.kept.held.is_some() {
            return Next::Nothing;
        }
        match doing {
            Some((Doing::Out | Doing::Ducks, ..)) => Next::Flying,
            // Waving, his hand goes this way and that.
            Some((Doing::Waves, part, ends)) => {
                let began = ends - WAVES;
                let wag = ((part * WAVES / WAGS).floor() + 1.0) * WAGS;
                Next::At(elf.kept.when((began + wag).min(ends)))
            }
            Some((_, _, ends)) => Next::At(elf.kept.when(ends)),
            None => Next::Nothing,
        }
    }

    /// Set a visit out now, as a seed has it, on the window as the last
    /// frame found it: a bird (of the kind given, or the seed's), on the
    /// edge of a session's window with room for it, out of the pointer's
    /// way; or the elf, from behind an edge with room beside it (from a
    /// side given, or any). Says why not, if it cannot.
    fn start(
        &mut self,
        now: Instant,
        wall: Option<f64>,
        who: Who,
        seed: u64,
        pixel: u32,
        (kind, side): (Option<Kind>, Option<Side>),
    ) -> Result<(), &'static str> {
        match who {
            Who::Bird => {
                let around = &*for_bird(self.owl.as_ref(), &self.around, pixel);
                let ledges: Vec<&Ledge> = around
                    .ground
                    .ledges
                    .iter()
                    .filter(|ledge| matches!(ledge.home, Home::Window(_)))
                    .collect();
                if ledges.is_empty() {
                    return Err("there is no session's window to land on");
                }
                let first = (draw(seed, 5) * ledges.len() as f32) as usize % ledges.len();
                let wanted = 0.1 + 0.8 * draw(seed, 6);
                let size = pixel as f32;
                let (wide, high) = (BIRD_WIDTH as f32 * size, BIRD_HEIGHT as f32 * size);
                // Of the places on an edge with room, the one nearest where
                // chance has it land; and, with `pointer`, out of its way.
                let spot = |pointer: Option<(f32, f32)>| {
                    (0..ledges.len()).find_map(|turn| {
                        let ledge = ledges[(first + turn) % ledges.len()];
                        let span = (ledge.to - ledge.from - wide).max(0.0);
                        let aim = ledge.from + wanted * span;
                        let step = 2.0 * size;
                        let places = (span / step).floor() as usize;
                        (0..=places)
                            .filter_map(|index| {
                                let x = ledge.from + index as f32 * step;
                                let (from, to) = around.stretch(ledge, pixel, x, false)?;
                                Some(x.clamp(from, to))
                            })
                            .filter(|x| {
                                let block = Block {
                                    from: (*x, ledge.y - high),
                                    to: (x + wide, ledge.y),
                                };
                                pointer.is_none_or(|pointer| !shy(&block, pointer, pixel))
                            })
                            .min_by(|a, b| (a - aim).abs().total_cmp(&(b - aim).abs()))
                            .map(|x| (ledge, x))
                    })
                };
                let Some((ledge, place)) = spot(self.pointer) else {
                    return Err(if spot(None).is_some() {
                        "the pointer is near every place there is room to land"
                    } else {
                        "there is no room on a window's edge to land on"
                    });
                };
                let kind = kind.unwrap_or_else(|| Kind::of(seed));
                self.bird = Some(Bird::new(
                    seed, kind, ledge, place, now, wall, around, pixel,
                ));
            }
            Who::Elf => {
                let also: Vec<Block> = self.sits(now, pixel).into_iter().collect();
                let around = &self.around;
                let wanted = draw(seed, 21);
                // Where all of him can show, if there is such a place;
                // otherwise where the least of him can.
                let find = |ample: bool| {
                    let mut places = Vec::new();
                    for cover in &around.covers {
                        let sides: &[Side] = match cover.owner {
                            Owner::Window(_) => &[Side::Left, Side::Right, Side::Top],
                            Owner::Preview(_) => &[Side::Left, Side::Right],
                        };
                        let wanted_side = |each: &&Side| side.is_none_or(|side| side == **each);
                        for each in sides.iter().filter(wanted_side) {
                            let place =
                                nearest_place(around, cover, *each, wanted, pixel, &also, ample);
                            places.extend(place.map(|share| (cover.owner, *each, share)));
                        }
                    }
                    places
                };
                let mut places = find(true);
                if places.is_empty() {
                    places = find(false);
                }
                if places.is_empty() {
                    return Err("there is no edge with room beside it to peek from");
                }
                let (owner, side, share) =
                    places[(draw(seed, 20) * places.len() as f32) as usize % places.len()];
                self.elf = Some(Elf::new(seed, owner, side, share, now, wall));
            }
            Who::Owl => {
                // (Only a step sends it while a bird is here: then it keeps
                // clear of the bird, as the bird would of it.)
                let mut clear = Cow::Borrowed(&self.around);
                let sits = self.bird_sits(now, &for_bird(None, &self.around, pixel), pixel);
                if let Some(bird) = sits {
                    clear.to_mut().ground.taken.push(bird);
                }
                let (ledge, place) = owl::spot(&clear, seed, pixel, self.pointer)?;
                let around = &self.around;
                self.owl = Some(owl::Owl::new(seed, &ledge, place, now, wall, around, pixel));
            }
        }
        self.last = Some(who);
        Ok(())
    }

    /// For tests: a bird now (of a kind, or the one its seed gives), or the
    /// elf (from a side, or any), as a seed has the rest.
    pub fn send(
        &mut self,
        now: Instant,
        who: Who,
        seed: u64,
        pixel: u32,
        given: (Option<Kind>, Option<Side>),
    ) -> Result<(), &'static str> {
        let wall = Wall::now()
            .map(|wall| shifted(wall, self.shift))
            .map(|wall| wall.hour as f64 + wall.into);
        self.start(now, wall, who, seed, pixel, given)
    }

    /// For tests: a visit falls due now, as a seed has it, and sets out
    /// when it is its turn. (Not if one of its kind waits already, or is
    /// here.)
    pub fn book(&mut self, now: Instant, who: Who, seed: u64, turns: &mut Turns) {
        if self.booked.iter().any(|booked| booked.who == who) || self.here(who) {
            return;
        }
        if turns.due(Turn::of_visitor(who), now) != Word::Go {
            self.booked.push(Booked { who, seed });
            return;
        }
        let wall = Wall::now().map(|wall| shifted(wall, self.shift));
        self.pending = Some(Pending {
            who,
            seed,
            due: wall.map_or(0.0, |wall| wall.hour as f64 + wall.into),
        });
        self.fresh = false;
    }

    /// For tests: keep the one that came last at a point of its visit, from
    /// 0 (it has just set out) to 1 (it has just gone), for a picture.
    /// Returns whether there was one.
    pub fn hold(&mut self, part: f32, pixel: u32) -> bool {
        let part = if part.is_nan() {
            0.0
        } else {
            part.clamp(0.0, 1.0)
        };
        let around = &*for_bird(self.owl.as_ref(), &self.around, pixel);
        let kept = match self.last {
            Some(Who::Owl) => self.owl.as_mut().map(|owl| {
                let length = owl.length(&self.around, pixel);
                (&mut owl.kept, length)
            }),
            Some(Who::Bird) => self.bird.as_mut().map(|bird| {
                let length = bird.length(around, pixel);
                (&mut bird.kept, length)
            }),
            Some(Who::Elf) => self.elf.as_mut().map(|elf| {
                let length = elf.length();
                (&mut elf.kept, length)
            }),
            None => None,
        };
        let Some((kept, length)) = kept else {
            return false;
        };
        // (Not quite at the very end: there it is gone.)
        kept.held = Some((part * length).min(length - 0.001));
        true
    }

    /// For tests, and when the window is hidden: send them away, and have
    /// nothing due.
    pub fn clear(&mut self) {
        self.bird = None;
        self.elf = None;
        self.owl = None;
        self.pending = None;
        self.booked.clear();
    }

    /// For tests: come by the clock from now on, even offscreen, with the
    /// clock put forward so that the next visit is due in `secs` seconds.
    /// Returns which it is, if any is due in the next day.
    pub fn due_in(&mut self, wall: Wall, secs: f64) -> Option<Who> {
        self.clocked = true;
        let secs = secs.clamp(0.0, 3600.0);
        let now = shifted(wall, self.shift);
        let at = now.hour as f64 + now.into;
        // The first moment far enough on to be `secs` away, and not one
        // already had.
        let after = (at + secs).max(self.done.map_or(f64::MIN, |done| done + 1.0)) - secs;
        let next = (0..=LOOKS_AHEAD).find_map(|ahead| {
            let hour = now.hour + ahead * 3600;
            let visits = self.moments_in(hour);
            let moment = visits
                .iter()
                .find(|moment| hour as f64 + moment.at > after)?;
            Some((hour as f64 + moment.at, moment.who))
        })?;
        let by = next.0 - at - secs;
        self.shift += by;
        if let Some(pending) = &mut self.pending {
            pending.due += by;
        }
        // A visit under way is not taken for the Mac having slept.
        for kept in [
            self.bird.as_mut().map(|bird| &mut bird.kept),
            self.elf.as_mut().map(|elf| &mut elf.kept),
            self.owl.as_mut().map(|owl| &mut owl.kept),
        ]
        .into_iter()
        .flatten()
        {
            kept.looked.1 = kept.looked.1.map(|looked| looked + by);
        }
        Some(next.1)
    }

    /// When the next visit falls due by the clock, in seconds from now,
    /// and whose it is. None if they do not come by the clock, or none
    /// comes in the next day.
    pub fn next(&self, wall: Option<Wall>, hourly: bool) -> Option<(f64, &'static str)> {
        let wall = wall.filter(|_| hourly || self.clocked)?;
        match self.due(shifted(wall, self.shift)) {
            Due::Now { moment, .. } => Some((0.0, who_name(moment.who))),
            Due::In(wait, who) => Some((wait, who_name(who))),
            Due::Never => None,
        }
    }

    /// What the bird, the elf and the owl look like now, if they are here,
    /// in the window as `around` has it. The elf keeps clear of a sitting
    /// bird or owl, as he does when he is tended, and a bird of the owl.
    pub fn looks(&self, now: Instant, around: &Around, pixel: u32) -> Looks {
        let bird = self.bird.as_ref().and_then(|bird| {
            let around = for_bird(self.owl.as_ref(), around, pixel);
            bird.look(now, &around, pixel)
        });
        let also = self.sitting(now, around, pixel);
        let elf = self
            .elf
            .as_ref()
            .and_then(|elf| elf.look(now, around, pixel, &also));
        let owl = self
            .owl
            .as_ref()
            .and_then(|owl| owl.look(now, around, pixel));
        (bird, elf, owl)
    }

    /// Where they are or when they next come, or why they do not, in a
    /// line, for diagnostics. Places and sizes are in points.
    #[allow(clippy::too_many_arguments)]
    pub fn describe(
        &self,
        now: Instant,
        wall: Option<Wall>,
        grounded: Option<Grounded>,
        hourly: bool,
        pixel: u32,
        scale: f32,
    ) -> String {
        if let Some(grounded) = grounded {
            return format!("perch: none: {}", grounded.why());
        }
        let (bird, elf, owl) = self.looks(now, &self.around, pixel);
        let at = |look: &Look| {
            let Block { from, to } = look.bounds();
            format!(
                "at={:.0},{:.0} size={:.0}x{:.0}",
                from.0 / scale,
                from.1 / scale,
                (to.0 - from.0) / scale,
                (to.1 - from.1) / scale
            )
        };
        let held = |kept: &Kept| if kept.held.is_some() { " (held)" } else { "" };
        let bird = match (&self.bird, bird) {
            (Some(state), Some(look)) => {
                let on = match state.home {
                    Home::Window(session) => format!("session {session}"),
                    _ => "nothing".to_owned(),
                };
                format!(
                    "{} on={on} {} pose={} facing={}{}",
                    state.kind.name(),
                    at(&look),
                    look.pose,
                    if look.mirrored { "left" } else { "right" },
                    held(&state.kept),
                )
            }
            (Some(state), None) => format!("{} out of sight", state.kind.name()),
            _ => "none".to_owned(),
        };
        let elf = match (&self.elf, elf) {
            (Some(state), Some(look)) => {
                let behind = match state.owner {
                    Owner::Window(session) => format!("session {session}'s window"),
                    Owner::Preview(session) => format!("session {session}'s preview"),
                };
                format!(
                    "behind {behind} from the {} {} pose={}{}",
                    state.side.name(),
                    at(&look),
                    look.pose,
                    held(&state.kept),
                )
            }
            (Some(_), None) => "out of sight".to_owned(),
            _ => "none".to_owned(),
        };
        let owl = match (&self.owl, owl) {
            (Some(state), Some(look)) => {
                let on = state
                    .on()
                    .map_or("nothing".to_owned(), |session| format!("session {session}"));
                let held = match state.kept.held {
                    Some(secs) => format!(
                        " (held {secs:.1}s into a visit of {:.1}s)",
                        state.length(&self.around, pixel)
                    ),
                    None => String::new(),
                };
                format!(
                    "on={on} {} pose={} facing={}{held}",
                    at(&look),
                    look.pose,
                    if look.mirrored { "left" } else { "right" },
                )
            }
            (Some(_), None) => "out of sight".to_owned(),
            _ => "none".to_owned(),
        };
        let due = wall
            .filter(|_| hourly || self.clocked)
            .map(|wall| self.due(shifted(wall, self.shift)));
        let next = match due {
            _ if self.pending.is_some() => "next now".to_owned(),
            Some(Due::Now { moment, .. }) => format!("next now ({})", who_name(moment.who)),
            Some(Due::In(wait, who)) => format!("next {} in {wait:.0}s", who_name(who)),
            Some(Due::Never) => format!("none due by the clock in the next {LOOKS_AHEAD} hours"),
            None => "none by the clock".to_owned(),
        };
        let waiting: Vec<&str> = self
            .booked
            .iter()
            .map(|booked| who_name(booked.who))
            .collect();
        if waiting.is_empty() {
            format!("perch: bird={bird}; elf={elf}; owl={owl}; {next}")
        } else {
            format!(
                "perch: bird={bird}; elf={elf}; owl={owl}; {next}; waiting for a turn: {}",
                waiting.join(", ")
            )
        }
    }
}

fn who_name(who: Who) -> &'static str {
    match who {
        Who::Bird => "bird",
        Who::Elf => "elf",
        Who::Owl => "owl",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::turns;
    use std::collections::HashSet;

    /// A window of 1300 by 800 points at two pixels to a point, where
    /// their pixels are four of the screen's.
    const VIEW: (u32, u32) = (2600, 1600);
    const PIXEL: u32 = 4;
    /// An hour of the clock, some time in 2027.
    const HOUR: i64 = 1_800_000_000;

    fn block(from: (f32, f32), to: (f32, f32)) -> Block {
        Block { from, to }
    }

    fn meet(a: &Block, b: &Block) -> bool {
        a.from.0 < b.to.0 && b.from.0 < a.to.0 && a.from.1 < b.to.1 && b.from.1 < a.to.1
    }

    fn secs(secs: f32) -> Duration {
        Duration::from_secs_f32(secs)
    }

    fn visits(hour: i64) -> Vec<Moment> {
        moments(SEED, hour)
    }

    /// Whether either of them is on, for the queue.
    fn on_stage(perching: &Perching, now: Instant) -> bool {
        perching.on(now, Who::Bird) || perching.on(now, Who::Elf)
    }

    /// What they tell the queue: which of them is on.
    fn facts(perching: &Perching, now: Instant) -> Facts {
        let mut facts = Facts::default();
        perching.tell(now, &mut facts);
        facts
    }

    const WINDOW: Cover = Cover {
        owner: Owner::Window(1),
        from: (400.0, 118.0),
        to: (2560.0, 1536.0),
        radius: 20.0,
    };
    const PREVIEW: Cover = Cover {
        owner: Owner::Preview(1),
        from: (64.0, 180.0),
        to: (380.0, 400.0),
        radius: 10.0,
    };

    /// The window as it is with one session up, as a frame finds it: the
    /// window's own buttons in the title bar, the stack's column at the
    /// left with a preview and the button under it, and the session's
    /// window with its title at the left above it, the tags at the right
    /// and its close button on its corner.
    fn one_window() -> Around {
        Around {
            ground: Ground {
                ledges: vec![
                    Ledge {
                        home: Home::Window(1),
                        y: 118.0,
                        from: 420.0,
                        to: 2540.0,
                    },
                    Ledge {
                        home: Home::Floor,
                        y: 1600.0,
                        from: 20.0,
                        to: 2580.0,
                    },
                ],
                taken: vec![
                    block((0.0, 0.0), (144.0, 56.0)),
                    block((64.0, 180.0), (380.0, 400.0)),
                    block((64.0, 480.0), (380.0, 548.0)),
                    block((400.0, 118.0), (2560.0, 1536.0)),
                    block((410.0, 74.0), (620.0, 104.0)),
                    block((2538.0, 96.0), (2582.0, 140.0)),
                    block((1900.0, 74.0), (2510.0, 104.0)),
                ],
                lain_on: vec![],
                sessions: vec![1],
                ..Default::default()
            },
            passing: vec![],
            covers: vec![WINDOW, PREVIEW],
            viewport: VIEW,
        }
    }

    /// A session's window in the app's window at so many points and a
    /// scale, much as a frame finds it: the window's own buttons at the top
    /// left, the stack's column empty, and the session's window with its
    /// title at the left above it, its tags at the right and its close
    /// button on its corner; and how large the visitors' pixels are there.
    /// The title, the tags and the close button are `LABELS` of what is
    /// taken.
    fn layout((width, height): (f32, f32), scale: f32) -> (Around, u32) {
        let s = scale;
        let column = (0.2 * width).min(200.0);
        let (left, right) = (column * s, (width - 10.0) * s);
        let (top, bottom) = (59.0 * s, (height - 32.0) * s);
        let tags = (0.3 * (right - left)).min(305.0 * s);
        let around = Around {
            ground: Ground {
                ledges: vec![Ledge {
                    home: Home::Window(1),
                    y: top,
                    from: left + 10.0 * s,
                    to: right - 10.0 * s,
                }],
                taken: vec![
                    block((0.0, 0.0), (72.0 * s, 38.0 * s)),
                    block((left, top), (right, bottom)),
                    block((left + 5.0 * s, 37.0 * s), (left + 110.0 * s, 52.0 * s)),
                    block(
                        (right - tags - 5.0 * s, 37.0 * s),
                        (right - 5.0 * s, 52.0 * s),
                    ),
                    block(
                        (right - 11.0 * s, top - 11.0 * s),
                        (right + 11.0 * s, top + 11.0 * s),
                    ),
                ],
                lain_on: vec![],
                sessions: vec![1],
                ..Default::default()
            },
            passing: vec![],
            covers: vec![Cover {
                owner: Owner::Window(1),
                from: (left, top),
                to: (right, bottom),
                radius: 10.0 * s,
            }],
            viewport: ((width * s) as u32, (height * s) as u32),
        };
        (around, pixel(s))
    }

    const LABELS: std::ops::Range<usize> = 2..5;

    /// The sizes the birds' flights are tried at: the usual, a small window,
    /// and a very wide and low one.
    const SIZES: [((f32, f32), f32); 3] = [
        ((1300.0, 800.0), 2.0),
        ((640.0, 420.0), 1.0),
        ((2600.0, 700.0), 1.0),
    ];

    fn perching(around: Around) -> Perching {
        let mut perching = Perching::new(SEED);
        perching.saw(around, PIXEL);
        perching
    }

    /// Let time pass as a frame does, with no clock and nothing else to
    /// take turns with.
    fn tend(
        perching: &mut Perching,
        now: Instant,
        pointer: Option<(f32, f32)>,
        pixel: u32,
    ) -> Next {
        perching.tend(
            now,
            None,
            None,
            false,
            pointer,
            pixel,
            &mut Turns::default(),
        )
    }

    // ---- when they come ----

    #[test]
    fn the_visits_are_always_the_same_each_in_a_five_minutes_of_the_hour_of_its_own() {
        let mut slots = [0usize; SLOTS];
        let mut close = 0;
        let mut last = f64::MIN;
        for count in 0..5000 {
            let hour = HOUR + count * 3600;
            let got = visits(hour);
            assert_eq!(got, visits(hour));
            // The earliest first, each anywhere in a stretch of its own.
            assert!(got.windows(2).all(|pair| pair[0].slot < pair[1].slot));
            for visit in &got {
                let from = SLOT * visit.slot as f64;
                assert!((from..from + SLOT).contains(&visit.at), "{visit:?}");
                slots[visit.slot] += 1;
                let at = (count * 3600) as f64 + visit.at;
                close += usize::from(at - last < 60.0);
                last = at;
            }
        }
        // Every stretch of the hour has as many as another, about.
        let each = slots.iter().sum::<usize>() as f64 / SLOTS as f64;
        for count in slots {
            assert!((count as f64 / each - 1.0).abs() < 0.1, "{slots:?}");
        }
        // Nothing keeps two apart, or clear of anything else: now and
        // then two fall due within a minute, and then they take turns
        // (see `turns`).
        assert!(close > 0);
        assert_ne!(visits(HOUR), moments(SEED + 1, HOUR));
    }

    /// How many birds and elves come an hour, over so many hours.
    fn rates(hours: i64) -> (f64, f64) {
        let (mut birds, mut elves) = (0, 0);
        for count in 0..hours {
            for visit in visits(HOUR + count * 3600) {
                match visit.who {
                    Who::Bird => birds += 1,
                    Who::Elf => elves += 1,
                    Who::Owl => unreachable!("the owl is not among these"),
                }
            }
        }
        (birds as f64 / hours as f64, elves as f64 / hours as f64)
    }

    #[test]
    fn about_twice_an_hour_a_bird_comes_and_three_times_the_elf() {
        let (birds, elves) = rates(20_000);
        assert!((1.9..=2.05).contains(&birds), "{birds}");
        assert!((2.85..=3.05).contains(&elves), "{elves}");
        // Spread over the hour: every five minutes has some, and none has
        // more than twice its share.
        let mut minutes = [0usize; 60];
        for count in 0..20_000 {
            for visit in visits(HOUR + count * 3600) {
                minutes[(visit.at / 60.0) as usize] += 1;
            }
        }
        for five in minutes.chunks(5) {
            let share = five.iter().sum::<usize>() as f64 / ((birds + elves) * 20_000.0 / 12.0);
            assert!((0.4..=2.0).contains(&share), "{share}");
        }
    }

    #[test]
    fn a_bird_is_a_robin_or_a_cardinal_as_often_as_not_and_always_the_same_for_a_seed() {
        let robins = (0..20_000u64)
            .filter(|seed| Kind::of(*seed) == Kind::Robin)
            .count();
        assert!((9_600..=10_400).contains(&robins), "{robins}");
        for seed in 0..1000 {
            assert_eq!(Kind::of(seed), Kind::of(seed));
        }
        let kinds: Vec<Kind> = (0..4000)
            .flat_map(|count| {
                let hour = HOUR + count * 3600;
                visits(hour)
                    .into_iter()
                    .filter(|visit| visit.who == Who::Bird)
                    .map(move |visit| Kind::of(visit.seed(SEED, hour)))
            })
            .collect();
        let robins = kinds.iter().filter(|kind| **kind == Kind::Robin).count() as f64;
        let share = robins / kinds.len() as f64;
        assert!((0.47..=0.53).contains(&share), "{share}");
    }

    /// The first hour from `HOUR` on whose first visit is of `who`, and it.
    fn an_hour_with(who: Who) -> (i64, Moment) {
        (0..)
            .map(|count| HOUR + count * 3600)
            .find_map(|hour| {
                let first = *visits(hour).first()?;
                (first.who == who).then_some((hour, first))
            })
            .unwrap()
    }

    fn wall(hour: i64, into: f64) -> Option<Wall> {
        Some(Wall { hour, into })
    }

    #[test]
    fn a_visit_sets_out_at_its_moment_once_and_one_missed_is_not_made_up() {
        let start = Instant::now();
        let (hour, first) = an_hour_with(Who::Bird);
        let by_clock = |perching: &mut Perching, at: Instant, into: f64, hourly: bool| {
            perching.tend(
                at,
                wall(hour, into),
                None,
                hourly,
                None,
                PIXEL,
                &mut Turns::default(),
            )
        };
        let mut perching = perching(one_window());
        // Before its moment, one wake-up at it, and nothing else.
        let next = by_clock(&mut perching, start, first.at - 100.0, true);
        assert_eq!(next, Next::At(start + Duration::from_secs(100)));
        assert!(!perching.wants_survey());
        // At its moment: a frame, to look the window over, and then it
        // comes.
        let at = start + Duration::from_secs(100);
        assert_eq!(by_clock(&mut perching, at, first.at, true), Next::Flying);
        assert!(perching.wants_survey() && on_stage(&perching, at));
        perching.saw(one_window(), PIXEL);
        let at = at + secs(0.016);
        assert_eq!(
            by_clock(&mut perching, at, first.at + 0.016, true),
            Next::Flying
        );
        assert!(perching.bird_kind().is_some());
        // Not again at the same moment.
        perching.clear();
        assert_ne!(
            by_clock(&mut perching, at, first.at + 0.5, true),
            Next::Flying
        );
        assert!(perching.bird_kind().is_none());
        // Nor with nowhere to land: no session is up.
        let mut perching = self::perching(Around::default());
        by_clock(&mut perching, start, first.at, true);
        perching.saw(Around::default(), PIXEL);
        by_clock(&mut perching, start, first.at + 0.1, true);
        assert!(perching.bird_kind().is_none() && !on_stage(&perching, start));
        // A moment some seconds gone (the app was not open) is missed.
        let mut perching = self::perching(one_window());
        let next = by_clock(&mut perching, start, first.at + 3.0, true);
        assert!(matches!(next, Next::At(_)), "{next:?}");
        // Offscreen, none by the clock.
        let mut perching = self::perching(one_window());
        assert_eq!(
            by_clock(&mut perching, start, first.at, false),
            Next::Nothing
        );
    }

    #[test]
    fn once_christmas_is_over_the_elf_comes_no_more_and_the_birds_do() {
        let start = Instant::now();
        for who in [Who::Elf, Who::Bird] {
            let (hour, first) = an_hour_with(who);
            for christmas in [true, false] {
                let mut turns = Turns::default();
                let mut perching = perching(one_window());
                perching.keep_christmas(christmas);
                let wall = wall(hour, first.at);
                perching.tend(start, wall, None, true, None, PIXEL, &mut turns);
                let comes = christmas || who == Who::Bird;
                assert_eq!(perching.wants_survey(), comes, "{who:?} {christmas}");
                assert!(!turns.waits(Turn::of_visitor(who)));
            }
        }
        // Nor one that waited for his turn as it ended.
        let mut turns = Turns::default();
        let mut perching = perching(one_window());
        let mut reindeer = Facts::default();
        reindeer.on[Turn::Reindeer.index()] = true;
        turns.tend(start, &reindeer);
        let (hour, first) = an_hour_with(Who::Elf);
        let at = wall(hour, first.at);
        perching.tend(start, at, None, true, None, PIXEL, &mut turns);
        assert!(turns.waits(Turn::Elf));
        perching.keep_christmas(false);
        for secs in 1..120 {
            let now = start + Duration::from_secs(secs);
            turns.tend(now, &Facts::default());
            let wall = wall(hour, first.at + secs as f64);
            perching.tend(now, wall, None, true, None, PIXEL, &mut turns);
            assert!(!perching.wants_survey() && !perching.elf_here(), "{secs}");
        }
    }

    #[test]
    fn a_visit_due_while_something_else_is_on_waits_its_turn_and_comes_after_the_pause() {
        let start = Instant::now();
        let (hour, first) = an_hour_with(Who::Elf);
        let after = |secs: f64| start + Duration::from_secs_f64(secs);
        let mut turns = Turns::default();
        let mut perching = perching(one_window());
        // A reindeer is crossing the bottom at its moment.
        let mut reindeer = Facts::default();
        reindeer.on[Turn::Reindeer.index()] = true;
        turns.tend(start, &reindeer);
        let tend = |perching: &mut Perching, turns: &mut Turns, secs: f64| {
            let wall = wall(hour, first.at + secs);
            perching.tend(after(secs), wall, None, true, None, PIXEL, turns)
        };
        let next = tend(&mut perching, &mut turns, 0.0);
        assert!(matches!(next, Next::At(_)), "{next:?}");
        assert!(turns.waits(Turn::Elf) && !perching.wants_survey());
        let says = |perching: &Perching, secs: f64| {
            let wall = wall(hour, first.at + secs);
            perching.describe(after(secs), wall, None, true, PIXEL, 2.0)
        };
        let line = says(&perching, 1.0);
        assert!(line.ends_with("; waiting for a turn: elf"), "{line}");
        // His moment long gone, he waits: he is not missed, and asks for
        // no frame of his own meanwhile.
        for secs in [1.0, 3.0, 10.0] {
            turns.tend(after(secs), &reindeer);
            let next = tend(&mut perching, &mut turns, secs);
            assert!(matches!(next, Next::At(_)), "{next:?}");
            assert!(!perching.elf_here() && turns.waits(Turn::Elf), "{secs}");
        }
        // The reindeer has gone: the pause, and then he is let go, and
        // peeks as soon as a frame has looked the window over.
        let wake = match turns.settle(after(15.0), &Facts::default()) {
            Next::At(wake) => wake,
            next => panic!("{next:?}"),
        };
        let pause = wake.duration_since(after(15.0)).as_secs_f64();
        assert!(
            (turns::PAUSE.0..=turns::PAUSE.1).contains(&pause),
            "{pause}"
        );
        turns.tend(wake, &Facts::default());
        assert_eq!(tend(&mut perching, &mut turns, 15.0 + pause), Next::Flying);
        assert!(perching.wants_survey() && perching.on(wake, Who::Elf));
        assert_eq!(turns.settle(wake, &facts(&perching, wake)), Next::Nothing);
        perching.saw(one_window(), PIXEL);
        turns.tend(wake, &facts(&perching, wake));
        tend(&mut perching, &mut turns, 15.0 + pause + 0.016);
        assert!(perching.elf_here());
        assert!(says(&perching, 20.0 + pause).contains("; elf=behind "));
    }

    #[test]
    fn a_bird_holds_the_others_up_only_until_it_has_landed_and_a_second_does_not_come_to_it() {
        let start = Instant::now();
        let mut turns = Turns::default();
        let mut perching = perching(one_window());
        // One falls due, and comes at once.
        perching.book(start, Who::Bird, 6, &mut turns);
        assert!(perching.on(start, Who::Bird) && perching.wants_survey());
        perching.saw(one_window(), PIXEL);
        let tend = |perching: &mut Perching, turns: &mut Turns, now: Instant| {
            turns.tend(now, &facts(perching, now));
            // (The clock is the real one, which hardly goes on meanwhile:
            // they go by the app's own time.)
            let next = perching.tend(now, Wall::now(), None, false, None, PIXEL, turns);
            turns.settle(now, &facts(perching, now));
            next
        };
        let began = start + secs(0.016);
        tend(&mut perching, &mut turns, began);
        let state = self::state(&perching);
        // It is on while it flies in, and no longer: sitting, and flying
        // off later, it holds nothing up.
        let mut at = 0.0;
        let mut landed = None;
        while at < state.flies_in + state.stays + 4.0 {
            at += 0.05;
            let now = began + secs(at);
            tend(&mut perching, &mut turns, now);
            assert_eq!(perching.on(now, Who::Bird), at < state.flies_in, "{at}");
            if at >= state.flies_in && landed.is_none() {
                landed = Some(now);
                // The elf falls due as it lands: he waits out the pause
                // and peeks while the bird sits.
                perching.book(now, Who::Elf, 1, &mut turns);
                assert!(turns.waits(Turn::Elf));
                // And another bird: it does not come to one that is here.
                perching.book(now, Who::Bird, 2, &mut turns);
                assert!(!turns.waits(Turn::Bird));
            }
            if perching.elf_here() {
                break;
            }
            if perching.wants_survey() {
                perching.saw(one_window(), PIXEL);
            }
        }
        let waited = at - state.flies_in;
        assert!((29.9..=61.0).contains(&waited), "{waited}");
        assert!(perching.elf_here() && !perching.on(began + secs(at), Who::Bird));
    }

    #[test]
    fn nothing_comes_out_of_season_or_with_the_snow_off_or_unseen_and_whatever_is_here_goes() {
        let now = Instant::now();
        for grounded in [Grounded::Season, Grounded::Off, Grounded::Unseen] {
            let mut perching = perching(one_window());
            for count in 0..48 {
                let hour = HOUR + count * 3600;
                for visit in visits(hour) {
                    for into in [visit.at, visit.at + 0.5] {
                        let next = perching.tend(
                            now,
                            wall(hour, into),
                            Some(grounded),
                            true,
                            None,
                            PIXEL,
                            &mut Turns::default(),
                        );
                        assert_eq!(next, Next::Nothing);
                        assert!(!perching.wants_survey());
                    }
                }
            }
            // One that waits for its turn is missed with those that are
            // here.
            let mut turns = Turns::default();
            let mut busy = Facts::default();
            busy.on[Turn::Plow.index()] = true;
            turns.tend(now, &busy);
            perching.book(now, Who::Elf, 2, &mut turns);
            assert!(turns.waits(Turn::Elf));
            perching
                .send(now, Who::Bird, 1, PIXEL, (None, None))
                .unwrap();
            perching
                .send(now, Who::Elf, 1, PIXEL, (None, None))
                .unwrap();
            let next = perching.tend(now, None, Some(grounded), true, None, PIXEL, &mut turns);
            assert_eq!(next, Next::Nothing);
            assert!(perching.bird_kind().is_none() && !perching.elf_here());
            assert!(!turns.waits(Turn::Elf) && perching.booked.is_empty());
        }
    }

    // ---- the bird ----

    /// A bird sent now to the window as `around` has it.
    fn bird_in(around: &Around, pixel: u32, seed: u64, kind: Option<Kind>) -> Perching {
        let mut perching = Perching::new(SEED);
        perching.saw(around.clone(), pixel);
        perching
            .send(Instant::now(), Who::Bird, seed, pixel, (kind, None))
            .unwrap();
        perching
    }

    fn bird(seed: u64, kind: Option<Kind>) -> Perching {
        bird_in(&one_window(), PIXEL, seed, kind)
    }

    fn state(perching: &Perching) -> Bird {
        perching.bird.clone().unwrap()
    }

    /// How a bird looks so long into its visit.
    fn bird_at(perching: &Perching, around: &Around, pixel: u32, after: f32) -> Option<Look> {
        let began = state(perching).kept.began;
        perching.looks(began + secs(after), around, pixel).0
    }

    /// Its looks, a frame at a time at sixty frames a second, from one
    /// moment of its visit to another.
    fn film(
        perching: &Perching,
        around: &Around,
        pixel: u32,
        from: f32,
        to: f32,
    ) -> Vec<Option<Look>> {
        let frames = ((to - from) * 60.0).ceil() as usize;
        (0..frames)
            .map(|frame| bird_at(perching, around, pixel, from + frame as f32 / 60.0))
            .collect()
    }

    fn seen_share(looks: &[Option<Look>], viewport: (u32, u32)) -> f32 {
        let seen = looks
            .iter()
            .filter(|look| look.is_some_and(|look| in_view(&look, viewport)))
            .count();
        seen as f32 / looks.len().max(1) as f32
    }

    /// Its flight off as it leaves when its time is up, or startled by the
    /// pointer on one side or the other a second after it landed: the
    /// bird, and the moment it set off.
    fn sent_off(around: &Around, pixel: u32, seed: u64, how: usize) -> (Perching, f32) {
        let mut perching = bird_in(around, pixel, seed, None);
        let bird = state(&perching);
        let began = bird.kept.began;
        if how == 0 {
            let off = bird.leaving(around, pixel, bird.footing(around, pixel));
            return (perching, off.at);
        }
        let sitting = bird.flies_in + 1.0;
        tend(&mut perching, began + secs(sitting - 0.5), None, pixel);
        let look = bird_at(&perching, around, pixel, sitting).unwrap();
        let wide = BIRD_WIDTH as f32 * pixel as f32;
        let side = if how == 1 { -0.6 } else { 0.6 } * wide;
        let pointer = (look.x + wide / 2.0 + side, look.y);
        tend(&mut perching, began + secs(sitting), Some(pointer), pixel);
        assert!(state(&perching).off.is_some_and(|off| off.startled));
        (perching, sitting)
    }

    #[test]
    fn a_bird_flies_in_at_the_side_in_sight_lands_on_its_edge_and_flies_off_in_sight() {
        for (size, scale) in SIZES {
            let (around, pixel) = layout(size, scale);
            let wide = BIRD_WIDTH as f32 * pixel as f32;
            let width = around.viewport.0 as f32;
            let ledge = around.ground.ledges[0];
            for seed in 0..100 {
                let perching = bird_in(&around, pixel, seed, None);
                let bird = state(&perching);
                // It comes in at a side, a little of it in sight at once,
                // and is in sight all its flight in.
                let first = bird_at(&perching, &around, pixel, 0.0).unwrap();
                assert!(
                    in_view(&first, around.viewport),
                    "{size:?} {seed}: {first:?}"
                );
                assert!(first.x < 0.0 || first.x + wide > width, "{first:?}");
                let coming = film(&perching, &around, pixel, 0.0, bird.flies_in);
                assert_eq!(seen_share(&coming, around.viewport), 1.0, "{size:?} {seed}");
                // It lands on its edge.
                let landed = bird_at(&perching, &around, pixel, bird.flies_in + 0.01).unwrap();
                assert_eq!(landed.bounds().to.1, ledge.y, "{landed:?}");
                assert!(landed.x >= ledge.from && landed.x + wide <= ledge.to);
                // And off, however it goes, it is in sight nearly all the
                // way, and then gone.
                for how in 0..3 {
                    let (perching, off) = sent_off(&around, pixel, seed, how);
                    let going = film(&perching, &around, pixel, off, off + 3.0);
                    let flown: Vec<Option<Look>> =
                        going.iter().copied().take_while(Option::is_some).collect();
                    assert!(flown.len() < going.len(), "{size:?} {seed} {how}: not gone");
                    assert!(
                        seen_share(&flown, around.viewport) >= 0.95,
                        "{size:?} {seed} {how}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_bird_in_the_air_only_passes_over_a_label_and_never_rests_on_one() {
        for (size, scale) in SIZES {
            let (around, pixel) = layout(size, scale);
            let labels = &around.ground.taken[LABELS];
            for seed in 0..200 {
                for how in 0..3 {
                    let (perching, off) = sent_off(&around, pixel, seed, how);
                    let bird = state(&perching);
                    let mut looks = film(&perching, &around, pixel, 0.0, bird.flies_in + 0.5);
                    looks.extend(film(&perching, &around, pixel, off, off + 3.0));
                    for look in looks.into_iter().flatten() {
                        for label in labels {
                            assert!(
                                !meet(label, &look.bounds()),
                                "{size:?} {seed} {how}: {look:?} over {label:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_bird_beats_its_wings_flares_and_settles_and_never_slides_on_a_still_picture() {
        let (around, pixel) = layout((1300.0, 800.0), 2.0);
        for seed in 0..100 {
            let perching = bird_in(&around, pixel, seed, None);
            let bird = state(&perching);
            let looks: Vec<Look> = film(&perching, &around, pixel, 0.0, bird.flies_in + 0.02)
                .into_iter()
                .flatten()
                .collect();
            let frames: HashSet<usize> = looks.iter().map(|look| look.frame).collect();
            for frame in art::BEAT.into_iter().chain([art::FLARE, art::STAND]) {
                assert!(frames.contains(&frame), "{seed}: {frame}");
            }
            // Its picture never stays the same for long while it moves.
            let mut still = 0;
            for pair in looks.windows(2) {
                let moved = (pair[0].x, pair[0].y) != (pair[1].x, pair[1].y);
                if moved && pair[0].frame == pair[1].frame {
                    still += 1;
                    assert!(still <= 18, "{seed}: {pair:?}");
                } else {
                    still = 0;
                }
            }
            // It slows as it flares, and comes down onto its seat.
            assert_eq!(looks.last().unwrap().frame, art::STAND);
        }
    }

    #[test]
    fn a_bird_lands_out_of_the_pointers_reach_or_not_at_all() {
        let (around, pixel) = layout((1300.0, 800.0), 2.0);
        let ledge = around.ground.ledges[0];
        let wide = BIRD_WIDTH as f32 * pixel as f32;
        for seed in 0..50 {
            let pointer = (
                ledge.from + (ledge.to - ledge.from) * (seed as f32 / 50.0),
                ledge.y - 20.0,
            );
            let mut perching = Perching::new(SEED);
            perching.saw(around.clone(), pixel);
            tend(&mut perching, Instant::now(), Some(pointer), pixel);
            perching
                .send(Instant::now(), Who::Bird, seed, pixel, (None, None))
                .unwrap();
            let bird = state(&perching);
            let landed = bird_at(&perching, &around, pixel, bird.flies_in + 0.01).unwrap();
            assert!(
                !shy(&landed.bounds(), pointer, pixel),
                "{seed}: {landed:?} by {pointer:?}"
            );
        }
        // An edge short enough that the pointer is near all of it: none.
        let mut short = around.clone();
        short.ground.ledges[0].from = 1200.0;
        short.ground.ledges[0].to = 1200.0 + 3.0 * wide;
        let pointer = (short.ground.ledges[0].from + 1.5 * wide, ledge.y);
        let mut perching = Perching::new(SEED);
        perching.saw(short, pixel);
        tend(&mut perching, Instant::now(), Some(pointer), pixel);
        let sent = perching.send(Instant::now(), Who::Bird, 1, pixel, (None, None));
        assert_eq!(
            sent,
            Err("the pointer is near every place there is room to land")
        );
    }

    #[test]
    fn a_bird_keeps_its_place_as_its_window_is_resized_by_hand_and_starts_up_when_the_layout_changes()
     {
        let (around, pixel) = layout((1300.0, 800.0), 2.0);
        let mut perching = bird_in(&around, pixel, 4, None);
        let bird = state(&perching);
        let began = bird.kept.began;
        let sitting = bird.flies_in + 0.2;
        tend(&mut perching, began + secs(sitting), None, pixel);
        let here = bird_at(&perching, &around, pixel, sitting).unwrap();
        // The window's right side is drawn in two pixels a frame, and its
        // top moves down a pixel: the bird stays where it is on it.
        let mut resized = around.clone();
        for step in 1..=60 {
            resized.ground.ledges[0].to -= 2.0;
            resized.covers[0].to.0 -= 2.0;
            if step == 30 {
                resized.ground.ledges[0].y += 1.0;
            }
            perching.saw(resized.clone(), pixel);
            tend(
                &mut perching,
                began + secs(sitting + step as f32 / 600.0),
                None,
                pixel,
            );
        }
        let there = bird_at(&perching, &resized, pixel, sitting + 0.1).unwrap();
        assert_eq!((there.x, there.y), (here.x, here.y + 1.0));
        assert!(state(&perching).off.is_none());
        // The layout changes: its edge is somewhere else all at once. The
        // frame drawn with it shows the bird where it was; then it starts
        // up from there and flies off.
        let mut split = resized.clone();
        split.ground.ledges[0].to = split.ground.ledges[0].from
            + 0.45 * (split.ground.ledges[0].to - split.ground.ledges[0].from);
        let now = began + secs(sitting + 0.2);
        let drawn = perching.looks(now, &split, pixel).0.unwrap();
        assert_eq!((drawn.x, drawn.y), (there.x, there.y));
        perching.saw(split.clone(), pixel);
        assert_eq!(tend(&mut perching, now, None, pixel), Next::Flying);
        let off = state(&perching).off.unwrap();
        assert!(off.startled);
        assert_eq!(off.from, (there.x, there.y));
        let going = perching.looks(now + secs(0.1), &split, pixel).0.unwrap();
        assert!(
            going.y < there.y && going.pose.contains("startled"),
            "{going:?}"
        );
    }

    #[test]
    fn a_bird_starts_up_when_a_panel_opens_or_something_comes_onto_its_seat_and_is_gone_with_its_window()
     {
        let (around, pixel) = layout((1300.0, 800.0), 2.0);
        let start = |around: &Around| {
            let mut perching = bird_in(around, pixel, 2, None);
            let began = state(&perching).kept.began;
            let sitting = state(&perching).flies_in + 1.0;
            tend(&mut perching, began + secs(sitting), None, pixel);
            (perching, began + secs(sitting))
        };
        // A panel opens over the windows: there is no edge, but the session
        // is there all the same. It flies off (under the panel).
        let panel = Around {
            ground: Ground {
                sessions: vec![1],
                ..Ground::default()
            },
            viewport: around.viewport,
            ..Around::default()
        };
        // Something comes to be on its seat: a title grows, a present lands.
        let (perching, _) = start(&around);
        let look = bird_at(&perching, &around, pixel, state(&perching).flies_in + 1.0).unwrap();
        let mut covered = around.clone();
        covered.ground.taken.push(block(
            (look.x + 8.0, look.y + 8.0),
            (look.x + 40.0, look.y + 40.0),
        ));
        for changed in [panel, covered] {
            let (mut perching, now) = start(&around);
            perching.saw(changed.clone(), pixel);
            assert_eq!(tend(&mut perching, now, None, pixel), Next::Flying);
            assert!(state(&perching).off.is_some_and(|off| off.startled));
            let flying = perching.looks(now + secs(0.2), &changed, pixel).0;
            assert!(
                flying.is_some_and(|look| look.pose.contains("startled")),
                "{flying:?}"
            );
        }
        // Its session is closed: it is gone there and then.
        let (mut perching, now) = start(&around);
        let mut closed = around.clone();
        closed.ground.ledges.clear();
        closed.ground.sessions.clear();
        assert!(perching.looks(now, &closed, pixel).0.is_none());
        perching.saw(closed, pixel);
        tend(&mut perching, now, None, pixel);
        assert!(perching.bird_kind().is_none());
    }

    #[test]
    fn the_pointer_coming_near_sends_a_bird_off_at_once_away_from_it_bursting_away() {
        let (around, pixel) = layout((1300.0, 800.0), 2.0);
        for (side, away) in [(-1.0, 1.0), (1.0, -1.0)] {
            let mut perching = bird_in(&around, pixel, 2, None);
            let bird = state(&perching);
            let began = bird.kept.began;
            let sitting = bird.flies_in + 1.0;
            let now = began + secs(sitting);
            tend(&mut perching, began + secs(sitting - 0.5), None, pixel);
            let look = bird_at(&perching, &around, pixel, sitting).unwrap();
            let middle = ((look.bounds().from.0 + look.bounds().to.0) / 2.0, look.y);
            // Far off, it stays; and asks for no frame for the pointer.
            let far = (middle.0 + side * 400.0, middle.1);
            assert!(!perching.shy_of(now, far, pixel));
            tend(&mut perching, now, Some(far), pixel);
            assert!(state(&perching).off.is_none());
            // Near, it goes there and then, the other way, fast at first.
            let near = (middle.0 + side * 60.0, middle.1);
            assert!(perching.shy_of(now, near, pixel));
            assert_eq!(tend(&mut perching, now, Some(near), pixel), Next::Flying);
            let off = state(&perching).off.unwrap();
            assert!(off.startled && off.dir == away, "{off:?}");
            let at = |after: f32| perching.looks(now + secs(after), &around, pixel).0.unwrap();
            let gone = at(0.6);
            assert!(
                (gone.x - look.x) * away > 0.0 && gone.y < look.y,
                "{gone:?}"
            );
            assert_eq!(gone.mirrored, away < 0.0);
            let step = |a: Look, b: Look| (a.x - b.x).hypot(a.y - b.y);
            let (early, late) = (
                step(at(0.0), at(0.05)),
                step(at(off.length() - 0.1), at(off.length() - 0.05)),
            );
            assert!(early > late, "{early} {late}");
            // (Flying off, it holds nobody up: its turn was over when it
            // had landed.)
            assert!(!on_stage(&perching, now + secs(0.3)));
        }
    }

    #[test]
    fn a_bird_out_of_sight_asks_for_nothing_and_is_not_busy() {
        let (around, pixel) = layout((1300.0, 800.0), 2.0);
        let (mut perching, off) = sent_off(&around, pixel, 3, 1);
        let began = state(&perching).kept.began;
        let length = state(&perching).off.unwrap().length();
        let mut at = off;
        while at < off + length + 0.5 {
            let next = tend(&mut perching, began + secs(at), None, pixel);
            let seen = perching
                .looks(began + secs(at), &around, pixel)
                .0
                .is_some_and(|look| in_view(&look, around.viewport));
            if perching.bird_kind().is_some() {
                assert!(seen, "{at}");
                assert_eq!(next, Next::Flying);
            } else {
                assert_eq!(next, Next::Nothing);
                assert!(!on_stage(&perching, began + secs(at)));
            }
            at += 1.0 / 60.0;
        }
        assert!(perching.bird_kind().is_none());
    }

    #[test]
    fn a_sitting_bird_asks_only_for_its_next_movement_and_is_not_busy_and_says_where_it_sits() {
        let mut perching = bird(6, None);
        let state = self::state(&perching);
        let began = state.kept.began;
        // Flying in: frames, and busy, and sitting nowhere.
        assert_eq!(
            tend(&mut perching, began + secs(1.0), None, PIXEL),
            Next::Flying
        );
        assert!(on_stage(&perching, began + secs(1.0)));
        assert!(perching.sits(began + secs(1.0), PIXEL).is_empty());
        // Sitting: a wake-up when its picture next changes, no sooner, and
        // frames only while it is off its edge (a hop, the little hop of
        // turning about); not busy, so others may come; and where it sits
        // is its picture and the room it hops into.
        let mut at = 1.0;
        let mut waits = 0;
        while at < state.flies_in + state.stays - 0.1 {
            at += 0.05;
            let now = began + secs(at);
            let next = tend(&mut perching, now, None, PIXEL);
            let after = at - state.flies_in;
            if after <= 0.0 {
                continue;
            }
            let sat = state.sat(after);
            let look = bird_at(&perching, &one_window(), PIXEL, at).unwrap();
            let sits = perching.sits(now, PIXEL)[0];
            let bounds = look.bounds();
            assert!(
                sits.from.0 <= bounds.from.0 && sits.to.0 >= bounds.to.0,
                "{sits:?} {bounds:?}"
            );
            assert!(
                sits.from.1 <= bounds.from.1 && sits.to.1 >= bounds.to.1,
                "{sits:?} {bounds:?}"
            );
            assert!(!on_stage(&perching, now));
            match next {
                Next::At(when) => {
                    waits += 1;
                    assert_eq!(sat.lift, 0.0, "{at}");
                    let wake = when.duration_since(began).as_secs_f32() - state.flies_in;
                    assert!(wake > after, "{at} {wake}");
                    // Its picture is the same until then.
                    let until = wake - 0.01;
                    if until > after {
                        assert_eq!(state.sat(until).frame, sat.frame, "{at} {wake}");
                        assert_eq!(state.sat(until).right, sat.right, "{at} {wake}");
                    }
                }
                Next::Flying => assert!(sat.lift > 0.0, "{at} {sat:?}"),
                Next::Nothing => panic!("nothing asked at {at}"),
            }
        }
        assert!(waits > 100);
    }

    #[test]
    fn a_bird_does_all_it_does_while_it_sits_and_turns_about_facing_out_halfway() {
        for seed in 0..50 {
            let perching = bird(seed, None);
            let state = state(&perching);
            let acts: Vec<Act> = state.acts.iter().map(|(_, act)| *act).collect();
            for act in Act::ALL {
                assert!(acts.contains(&act), "{seed}: {acts:?}");
            }
            assert!((STAYS.0..=STAYS.1).contains(&state.stays));
            let mut frames = HashSet::new();
            let mut facing = HashSet::new();
            let mut after = 0.0;
            while after < state.stays {
                let sat = state.sat(after);
                frames.insert(sat.frame);
                facing.insert(sat.right);
                after += 0.02;
            }
            for frame in [art::STAND, art::PECK, art::COCK, art::HOP, art::FRONT_ON] {
                assert!(frames.contains(&frame), "{seed}: {frame}");
            }
            assert_eq!(facing.len(), 2);
        }
    }

    #[test]
    fn a_sitting_bird_late_for_its_wake_up_is_still_there() {
        let mut perching = bird(6, None);
        let state = state(&perching);
        let began = state.kept.began;
        let mut at = state.flies_in + 0.01;
        tend(&mut perching, began + secs(at), None, PIXEL);
        // Each wake-up comes a second late, however long it was.
        while at < state.flies_in + state.stays - 1.0 {
            let Next::At(wake) = tend(&mut perching, began + secs(at), None, PIXEL) else {
                at += 0.05;
                continue;
            };
            at = wake.duration_since(began).as_secs_f32() + 1.0;
            tend(&mut perching, began + secs(at), None, PIXEL);
            assert!(perching.bird_kind().is_some(), "{at}");
        }
    }

    // ---- the elf ----

    /// The part of the elf that is not behind the window he peeks from.
    fn shown(look: &Look, cover: &Cover) -> Option<Block> {
        let Block { from, to } = look.bounds();
        if to.0 > cover.to.0 {
            Some(block((cover.to.0, from.1), (to.0, to.1)))
        } else if from.0 < cover.from.0 {
            Some(block((from.0, from.1), (cover.from.0, to.1)))
        } else if from.1 < cover.from.1 {
            Some(block((from.0, from.1), (to.0, cover.from.1)))
        } else {
            None
        }
    }

    #[test]
    fn one_let_go_with_nowhere_to_come_to_does_not_come_and_costs_the_others_no_pause() {
        let start = Instant::now();
        let mut turns = Turns::default();
        // No session's window is up: there is no edge to land on.
        let mut perching = perching(Around::default());
        let look = |perching: &mut Perching, turns: &mut Turns, now: Instant| {
            turns.tend(now, &facts(perching, now));
            let next = perching.tend(now, None, None, false, None, PIXEL, turns);
            if perching.wants_survey() {
                perching.saw(Around::default(), PIXEL);
            }
            (next, turns.settle(now, &facts(perching, now)))
        };
        // A bird falls due and is let go: it asks for the window to be
        // looked over, and the queue keeps its turn meanwhile.
        perching.book(start, Who::Bird, 6, &mut turns);
        assert!(perching.finding(Who::Bird) && perching.wants_survey());
        let told = facts(&perching, start);
        assert!(told.pending[Turn::Bird.index()] && !told.on[Turn::Bird.index()]);
        perching.saw(Around::default(), PIXEL);
        turns.settle(start, &told);
        assert!(turns.describe(start).contains("on=bird for 0.0s"));
        // The next frame finds nowhere for it: it does not come, and the
        // queue is free at once, with no pause.
        let soon = start + secs(0.016);
        look(&mut perching, &mut turns, soon);
        assert!(perching.bird_kind().is_none() && !perching.finding(Who::Bird));
        assert_eq!(
            turns.describe(soon),
            "turns: on=nothing; waiting=none; no pause"
        );
        // So a reindeer due just then sets out without waiting.
        assert_eq!(turns.due(Turn::Reindeer, soon), Word::Go);
        // The elf with nowhere to peek from, the same.
        let mut turns = Turns::default();
        perching.book(start, Who::Elf, 2, &mut turns);
        assert!(perching.finding(Who::Elf));
        perching.saw(Around::default(), PIXEL);
        turns.settle(start, &facts(&perching, start));
        look(&mut perching, &mut turns, soon);
        assert!(!perching.elf_here());
        assert_eq!(
            turns.describe(soon),
            "turns: on=nothing; waiting=none; no pause"
        );
    }

    #[test]
    fn a_present_let_go_over_a_sitting_bird_comes_down_clear_of_it() {
        use crate::santa::present::{Aim, Leaving, Present};
        let around = one_window();
        let ground = &around.ground;
        let mut perching = bird(6, None);
        let state = self::state(&perching);
        let sitting = state.kept.began + secs(state.flies_in + 1.0);
        tend(&mut perching, sitting, None, PIXEL);
        let seat = perching.sits(sitting, PIXEL)[0];
        let sleigh = crate::santa::pixel(around.viewport, 2.0).unwrap();
        let pixel = crate::santa::present::pixel(2.0);
        let meets = |a: &Block, b: &Block| {
            a.from.0 < b.to.0 && b.from.0 < a.to.0 && a.from.1 < b.to.1 && b.from.1 < a.to.1
        };
        // Where one let go from so far along comes to rest: on the window
        // as it is, or as a present about to come down is to find it,
        // with the bird's seat taken.
        let lands = |from: f32, landing: &Ground| -> Option<Block> {
            let mut present = Present::default();
            let leaving = Leaving {
                design: 1,
                from: (from, 160.0),
                sleigh,
                at: sitting,
                sure: false,
                aim: Aim::LANDS,
                baked: None,
            };
            if !present.let_go(leaving, 0.0, landing, pixel, None) {
                return None;
            }
            // (Once it is down it is placed by the window alone, as it is
            // on every frame after.)
            let later = sitting + secs(6.0);
            present.tend(later, 6.0, None, ground, Some(pixel), 2.0);
            let looks = present.looks(later, 6.0, ground, Some(pixel), 2.0);
            looks.first().map(|look| look.bounds())
        };
        let mut onto = 0;
        let mut from = seat.from.0 - 600.0;
        while from < seat.to.0 {
            from += 8.0;
            let Some(plain) = lands(from, ground) else {
                continue;
            };
            if !meets(&plain, &seat) {
                continue;
            }
            // It would have come down on the bird: it does not.
            onto += 1;
            let clear = lands(from, &ground.clear_of(Some(seat)));
            let clear = clear.unwrap_or_else(|| panic!("none from {from}"));
            assert!(!meets(&clear, &seat), "{clear:?} on {seat:?}");
        }
        assert!(onto > 3, "{onto}");
        // And with no bird sitting, nothing is different.
        assert_eq!(ground.clear_of(None), *ground);
    }

    #[test]
    fn neither_is_on_for_longer_than_the_queue_is_told_it_can_be() {
        let around = one_window();
        let now = Instant::now();
        let (mut bird, mut elf): (f64, f64) = (0.0, 0.0);
        for seed in 0..3000 {
            let mut one = perching(around.clone());
            one.send(now, Who::Bird, seed, PIXEL, (None, None)).unwrap();
            bird = bird.max(f64::from(state(&one).flies_in));
            let mut other = perching(around.clone());
            other
                .send(now, Who::Elf, seed, PIXEL, (None, None))
                .unwrap();
            elf = elf.max(f64::from(other.elf.clone().unwrap().length()));
        }
        // No flight in and no peek is longer, with time to be a little
        // late; and the longest peek is as long as that, nearly. (A
        // flight in is as long as its way, which in this window is short.)
        for (who, most) in [(Who::Bird, bird), (Who::Elf, elf)] {
            let longest = longest(who) - LATE;
            assert!(most <= longest + 0.001, "{who:?}: {most}");
            assert!(most > longest - 0.5, "{who:?}: {most}");
        }
        assert!(elf > longest(Who::Elf) - LATE - 0.1, "{elf}");
    }

    #[test]
    fn the_elf_shows_only_over_empty_stage_and_is_wholly_hidden_at_the_start_and_the_end() {
        // With room for him at the window's right as well, lying over: the
        // window narrower, its close button and its tags with it.
        let mut around = one_window();
        around.covers[0].to.0 = 2400.0;
        around.ground.ledges[0].to = 2380.0;
        around.ground.taken[3].to.0 = 2400.0;
        around.ground.taken[5] = block((2378.0, 96.0), (2422.0, 140.0));
        around.ground.taken[6] = block((1740.0, 74.0), (2350.0, 104.0));
        let mut sides = HashSet::new();
        for seed in 0..300 {
            for side in [None, Some(Side::Left), Some(Side::Right), Some(Side::Top)] {
                let mut perching = perching(around.clone());
                let now = Instant::now();
                // (There is room from every side: from the window's right.)
                perching
                    .send(now, Who::Elf, seed, PIXEL, (None, side))
                    .unwrap();
                let elf = perching.elf.clone().unwrap();
                sides.insert((elf.owner, elf.side));
                let cover = *around.cover(elf.owner).unwrap();
                let look = |after: f32| {
                    perching
                        .looks(elf.kept.began + secs(after), &around, PIXEL)
                        .1
                };
                // Hidden whole at the start and at the end.
                for after in [0.0, elf.length() - 0.001] {
                    let b = look(after).unwrap().bounds();
                    assert!(
                        b.from.0 >= cover.from.0
                            && b.to.0 <= cover.to.0
                            && b.from.1 >= cover.from.1
                            && b.to.1 <= cover.to.1,
                        "{b:?}"
                    );
                }
                // In between, what shows of him is over nothing taken.
                let mut after = 0.0;
                let mut most: f32 = 0.0;
                while after < elf.length() {
                    let look = look(after).unwrap();
                    if let Some(out) = shown(&look, &cover) {
                        most = most.max((out.to.0 - out.from.0).min(out.to.1 - out.from.1));
                        for taken in &around.ground.taken {
                            assert!(!meet(taken, &out), "{look:?} over {taken:?}");
                        }
                        assert!(
                            out.from.0 >= 0.0 && out.to.0 <= VIEW.0 as f32 && out.from.1 >= 0.0
                        );
                    }
                    after += 0.02;
                }
                assert!(
                    most >= (SIDE_LEAST as u32 * PIXEL) as f32,
                    "{elf:?} showed {most}"
                );
                assert!(look(elf.length() + 0.01).is_none());
                // Four to five seconds, and a second and a half more
                // with a wave.
                let length = f64::from(elf.length());
                let range = if elf.waves { 5.59..=6.61 } else { 4.19..=5.21 };
                assert!(range.contains(&length), "{length}");
            }
        }
        // From behind the window's top and either side (on its left, below
        // the stack, where the column is empty); not from the preview's
        // right, where there is no room, nor its left, where there is room
        // for no more than the least of him lying over, while there is more
        // elsewhere.
        for (owner, side) in [
            (Owner::Window(1), Side::Top),
            (Owner::Window(1), Side::Right),
            (Owner::Window(1), Side::Left),
        ] {
            assert!(sides.contains(&(owner, side)), "{owner:?} {side:?}");
        }
        assert!(!sides.contains(&(Owner::Preview(1), Side::Right)));
        assert!(!sides.contains(&(Owner::Preview(1), Side::Left)));
    }

    #[test]
    fn from_the_side_he_lies_over_and_only_his_head_comes_out_past_the_edge() {
        // Room beside the window's top and sides is taken: only the
        // preview's left is left, room there for little more than the least
        // of him.
        let mut around = one_window();
        let taken = &mut around.ground.taken;
        taken.push(block((0.0, 0.0), (2600.0, 116.0)));
        taken.push(block((382.0, 116.0), (398.0, 1600.0)));
        taken.push(block((2562.0, 116.0), (2600.0, 1600.0)));
        for seed in 0..40 {
            let mut perching = perching(around.clone());
            perching
                .send(Instant::now(), Who::Elf, seed, PIXEL, (None, None))
                .unwrap();
            let elf = perching.elf.clone().unwrap();
            assert_eq!((elf.owner, elf.side), (Owner::Preview(1), Side::Left));
            let cover = *around.cover(elf.owner).unwrap();
            let mut after = 0.0;
            let mut most: f32 = 0.0;
            while after < elf.length() {
                let look = perching
                    .looks(elf.kept.began + secs(after), &around, PIXEL)
                    .1
                    .unwrap();
                // On his side, the frames turned over so that his head is
                // to the left, out of the window.
                assert!(look.frame >= art::SIDEWAYS && look.mirrored, "{look:?}");
                let b = look.bounds();
                assert!(b.from.1 >= cover.from.1 && b.to.1 <= cover.to.1);
                most = most.max(cover.from.0 - b.from.0);
                after += 0.02;
            }
            let size = PIXEL as f32;
            assert!(most >= SIDE_LEAST as f32 * size && most < SIDE_AMPLE as f32 * size);
        }
        // The gaps between the preview and the window, and right of the
        // window, are too narrow for him lying over: from a right side
        // there is nowhere.
        assert!(
            perching(one_window())
                .send(
                    Instant::now(),
                    Who::Elf,
                    1,
                    PIXEL,
                    (None, Some(Side::Right))
                )
                .is_err()
        );
        // From the right, the frames as drawn, and at the most all of his
        // face out, never his collar; from the top, upright.
        for (side, frames) in [
            (Side::Right, art::SIDEWAYS..frames(Who::Elf)),
            (Side::Top, 0..art::SIDEWAYS),
        ] {
            let mut around = one_window();
            around.covers[0].to.0 = 2400.0;
            around.ground.taken[3].to.0 = 2400.0;
            around.ground.taken[5] = block((2378.0, 96.0), (2422.0, 140.0));
            around.ground.taken[6] = block((1740.0, 74.0), (2350.0, 104.0));
            let mut perching = perching(around.clone());
            perching
                .send(Instant::now(), Who::Elf, 2, PIXEL, (None, Some(side)))
                .unwrap();
            let elf = perching.elf.clone().unwrap();
            let mut after = 0.0;
            let mut most: f32 = 0.0;
            while after < elf.length() {
                let look = perching
                    .looks(elf.kept.began + secs(after), &around, PIXEL)
                    .1
                    .unwrap();
                assert!(frames.contains(&look.frame) && !look.mirrored, "{look:?}");
                let b = look.bounds();
                most = most.max(match side {
                    Side::Right => b.to.0 - 2400.0,
                    _ => WINDOW.from.1 - b.from.1,
                });
                after += 0.02;
            }
            let shows = match side {
                Side::Top => TOP_MOST,
                _ => SIDE_MOST,
            };
            assert_eq!(most, (shows as u32 * PIXEL) as f32, "{side:?}");
        }
    }

    #[test]
    fn the_elf_does_not_come_where_there_is_no_room_and_is_gone_when_his_room_goes() {
        // Something beside every edge: no room anywhere.
        let mut around = one_window();
        around.ground.taken.push(block((0.0, 0.0), (2600.0, 116.0)));
        around
            .ground
            .taken
            .push(block((0.0, 116.0), (398.0, 1600.0)));
        around
            .ground
            .taken
            .push(block((2562.0, 116.0), (2600.0, 1600.0)));
        let mut perching = perching(around);
        assert!(
            perching
                .send(Instant::now(), Who::Elf, 1, PIXEL, (None, None))
                .is_err()
        );
        // Nowhere at all to hide.
        let mut perching = self::perching(Around::default());
        assert!(
            perching
                .send(Instant::now(), Who::Elf, 1, PIXEL, (None, None))
                .is_err()
        );
        // Peeking from the top, and a tag comes to be over where he shows:
        // he is gone.
        let mut perching = self::perching(one_window());
        perching
            .send(Instant::now(), Who::Elf, 3, PIXEL, (None, Some(Side::Top)))
            .unwrap();
        let began = perching.elf.as_ref().unwrap().kept.began;
        let look = perching
            .looks(began + secs(1.0), &one_window(), PIXEL)
            .1
            .unwrap();
        let mut taken = one_window();
        taken
            .ground
            .taken
            .push(block((look.x, 80.0), (look.x + 40.0, 110.0)));
        perching.saw(taken, PIXEL);
        tend(&mut perching, began + secs(1.0), None, PIXEL);
        assert!(!perching.elf_here());
    }

    #[test]
    fn the_elf_is_busy_and_asks_for_frames_only_while_he_moves_and_waves_this_way_and_that() {
        let seed = (0..).find(|seed| draw(*seed, 25) < 0.5).unwrap();
        let mut perching = perching(one_window());
        perching
            .send(
                Instant::now(),
                Who::Elf,
                seed,
                PIXEL,
                (None, Some(Side::Top)),
            )
            .unwrap();
        let elf = perching.elf.clone().unwrap();
        assert!(elf.waves);
        let began = elf.kept.began;
        let mut frames = HashSet::new();
        let mut at = 0.0;
        while at < elf.length() {
            let now = began + secs(at);
            let next = tend(&mut perching, now, None, PIXEL);
            let (doing, ..) = elf.doing(at).unwrap();
            let moves = matches!(doing, Doing::Out | Doing::Ducks);
            assert_eq!(next == Next::Flying, moves, "{at} {doing:?}");
            if let Next::At(when) = next {
                // A wake-up when his picture next changes.
                let look = perching.looks(now, &one_window(), PIXEL).1.unwrap();
                let then = perching
                    .looks(when - secs(0.005), &one_window(), PIXEL)
                    .1
                    .unwrap();
                assert_eq!(look.frame, then.frame, "{at}");
            }
            if doing == Doing::Waves {
                frames.insert(perching.looks(now, &one_window(), PIXEL).1.unwrap().frame);
            }
            assert!(on_stage(&perching, now));
            at += 0.02;
        }
        assert_eq!(frames, HashSet::from([art::WAVE, art::WAVE_OVER]));
        let after = began + secs(elf.length() + 0.05);
        tend(&mut perching, after, None, PIXEL);
        assert!(!perching.elf_here() && !on_stage(&perching, after));
    }

    // ---- the rest ----

    #[test]
    fn a_visit_kept_for_a_picture_stays_and_one_not_looked_at_for_long_is_over() {
        let mut perching = bird(1, Some(Kind::Cardinal));
        assert!(perching.hold(0.5, PIXEL));
        let late = Instant::now() + secs(600.0);
        assert_eq!(tend(&mut perching, late, None, PIXEL), Next::Nothing);
        assert_eq!(perching.bird_kind(), Some(Kind::Cardinal));
        // The app stood still: over.
        let mut perching = bird(1, None);
        let began = state(&perching).kept.began;
        tend(&mut perching, began + secs(10.0), None, PIXEL);
        assert!(perching.bird_kind().is_none());
        // The Mac slept: the app's time went on a tenth of a second, the
        // clock's a quarter of an hour.
        let mut perching = bird(1, None);
        let began = state(&perching).kept.began;
        let clock = |into: f64| Some(Wall { hour: HOUR, into });
        perching.bird.as_mut().unwrap().kept.looked.1 = Some(HOUR as f64 + 99.5);
        perching.tend(
            began + secs(0.5),
            clock(100.0),
            None,
            false,
            None,
            PIXEL,
            &mut Turns::default(),
        );
        assert!(perching.bird_kind().is_some());
        perching.tend(
            began + secs(0.6),
            clock(1000.0),
            None,
            false,
            None,
            PIXEL,
            &mut Turns::default(),
        );
        assert!(perching.bird_kind().is_none());
    }

    #[test]
    fn it_says_where_they_are_or_when_one_is_due_or_why_none_comes() {
        let now = Instant::now();
        let perching = perching(one_window());
        let says = |perching: &Perching, grounded| {
            perching.describe(now, None, grounded, true, PIXEL, 2.0)
        };
        assert_eq!(
            says(&perching, Some(Grounded::Off)),
            "perch: none: Snow is off"
        );
        assert_eq!(
            says(&perching, None),
            "perch: bird=none; elf=none; owl=none; none by the clock"
        );
        let (hour, first) = an_hour_with(Who::Elf);
        let line = perching.describe(now, wall(hour, first.at - 90.0), None, true, PIXEL, 2.0);
        assert_eq!(
            line,
            "perch: bird=none; elf=none; owl=none; next elf in 90s"
        );
        let mut perching = bird(3, Some(Kind::Robin));
        perching.hold(0.5, PIXEL);
        let line = says(&perching, None);
        assert!(
            line.starts_with("perch: bird=robin on=session 1 at="),
            "{line}"
        );
        assert!(
            line.contains(" size=36x28 pose=") && line.contains("(held)"),
            "{line}"
        );
    }

    #[test]
    fn every_frame_is_one_size_with_an_outline_and_turned_over_is_its_mirror() {
        let check = |name: &str,
                     frames: &[&[&str]],
                     palette: &[(char, [u8; 3])],
                     (wide, high): (usize, usize)| {
            for (index, frame) in frames.iter().enumerate() {
                assert_eq!(frame.len(), high, "{name} {index}");
                for row in *frame {
                    assert_eq!(row.len(), wide, "{name} {index}: {row}");
                    for c in row.chars() {
                        assert!(
                            c == '.' || palette.iter().any(|(key, _)| *key == c),
                            "{name} {index}: {c}"
                        );
                    }
                }
                // Outlined: of what is drawn next to nothing, most is the
                // outline (a beak, a foot, an ear or a hat's bell may poke
                // out of it). Below the bottom row is not nothing: there
                // a bird stands, and the elf goes on behind his window.
                let at = |x: i32, y: i32| -> char {
                    if y >= high as i32 {
                        'k'
                    } else if x < 0 || y < 0 || x >= wide as i32 {
                        '.'
                    } else {
                        frame[y as usize].as_bytes()[x as usize] as char
                    }
                };
                let (mut edge, mut outline) = (0, 0);
                for y in 0..high as i32 {
                    for x in 0..wide as i32 {
                        let c = at(x, y);
                        let open = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                            .iter()
                            .any(|(dx, dy)| at(x + dx, y + dy) == '.');
                        if c != '.' && open {
                            edge += 1;
                            outline += usize::from(c == 'k');
                        }
                    }
                }
                assert!(
                    outline * 100 >= edge * 75,
                    "{name} {index}: {outline} of {edge}"
                );
            }
            // No colour twice, and none unused.
            for (index, (key, _)) in palette.iter().enumerate() {
                assert!(palette[..index].iter().all(|(other, _)| other != key));
                assert!(
                    frames
                        .iter()
                        .any(|frame| frame.iter().any(|row| row.contains(*key))),
                    "{name}: {key}"
                );
            }
        };
        let robin: Vec<&[&str]> = art::ROBIN.iter().map(|frame| &frame[..]).collect();
        let cardinal: Vec<&[&str]> = art::CARDINAL.iter().map(|frame| &frame[..]).collect();
        let elf: Vec<&[&str]> = art::ELF.iter().map(|frame| &frame[..]).collect();
        check(
            "robin",
            &robin,
            art::ROBIN_PALETTE,
            (BIRD_WIDTH, BIRD_HEIGHT),
        );
        check(
            "cardinal",
            &cardinal,
            art::CARDINAL_PALETTE,
            (BIRD_WIDTH, BIRD_HEIGHT),
        );
        check("elf", &elf, art::ELF_PALETTE, (ELF_WIDTH, ELF_HEIGHT));
        // Lying over, he goes on behind his window to the left: turned a
        // quarter so that that is below, his frames are checked the same.
        let turned: Vec<Vec<String>> = art::ELF_SIDEWAYS
            .iter()
            .map(|frame| {
                (0..art::ELF_SIDEWAYS_WIDTH)
                    .map(|x| frame.iter().map(|row| row.as_bytes()[x] as char).collect())
                    .rev()
                    .collect()
            })
            .collect();
        let turned: Vec<Vec<&str>> = turned
            .iter()
            .map(|frame| frame.iter().map(String::as_str).collect())
            .collect();
        let sideways: Vec<&[&str]> = turned.iter().map(|frame| &frame[..]).collect();
        check(
            "elf lying over",
            &sideways,
            art::ELF_PALETTE,
            (art::ELF_SIDEWAYS_HEIGHT, art::ELF_SIDEWAYS_WIDTH),
        );
        assert_eq!(art::ELF_SIDEWAYS.len(), art::ELF.len());
        assert_eq!(art::SIDEWAYS, art::ELF.len());
        // Lying over, his coat and collar are all in the columns that never
        // show (his sleeve, waving, goes no further than his hand).
        let shows = art::ELF_SIDEWAYS_WIDTH - SIDE_MOST;
        for (index, frame) in art::ELF_SIDEWAYS.iter().enumerate() {
            let coat = |x: usize, y: usize| b"GghyY".contains(&frame[y].as_bytes()[x]);
            let mut seen = HashSet::new();
            let mut next: Vec<(usize, usize)> = (0..art::ELF_SIDEWAYS_HEIGHT)
                .filter(|y| coat(0, *y))
                .map(|y| (0, y))
                .collect();
            while let Some((x, y)) = next.pop() {
                if !seen.insert((x, y)) {
                    continue;
                }
                assert!(x < shows, "elf lying over {index}: his coat at {x},{y}");
                let near = [
                    (x + 1, y),
                    (x.wrapping_sub(1), y),
                    (x, y + 1),
                    (x, y.wrapping_sub(1)),
                ];
                next.extend(near.into_iter().filter(|(x, y)| {
                    *x < art::ELF_SIDEWAYS_WIDTH && *y < art::ELF_SIDEWAYS_HEIGHT && coat(*x, *y)
                }));
            }
        }
        // The cardinal has a frame for each of the robin's, and stands on
        // its feet in the same ones.
        assert_eq!(art::ROBIN.len(), art::CARDINAL.len());
        for (robin, cardinal) in art::ROBIN.iter().zip(&art::CARDINAL) {
            let feet = |frame: &art::Bird| frame[BIRD_HEIGHT - 1].contains('g');
            assert_eq!(feet(robin), feet(cardinal));
        }
        // Turned over, a picture is its mirror, row by row.
        let mirror = |rgba: &[u8], wide: usize| -> Vec<u8> {
            rgba.chunks(wide * 4)
                .flat_map(|row| row.chunks(4).rev().flatten().copied().collect::<Vec<u8>>())
                .collect()
        };
        for kind in [Kind::Robin, Kind::Cardinal] {
            for frame in 0..frames(Who::Bird) {
                let (right, left) = (
                    bird_picture(kind, frame, false),
                    bird_picture(kind, frame, true),
                );
                assert_eq!(right.len(), BIRD_WIDTH * BIRD_HEIGHT * 4);
                assert_eq!(mirror(&right, BIRD_WIDTH), left);
            }
        }
        for frame in 0..frames(Who::Elf) {
            let (drawn, turned) = (elf_picture(frame, false), elf_picture(frame, true));
            let (wide, high) = frame_size(Who::Elf, frame);
            assert_eq!(drawn.len(), wide * high * 4);
            assert_eq!(mirror(&drawn, wide), turned);
        }
        // A corner is see-through; a robin's breast is red, a cardinal's
        // mask black.
        let robin = bird_picture(Kind::Robin, art::STAND, false);
        assert_eq!(&robin[..4], &[0, 0, 0, 0]);
        let at = |rgba: &[u8], x: usize, y: usize| -> [u8; 4] {
            rgba[(y * BIRD_WIDTH + x) * 4..][..4].try_into().unwrap()
        };
        assert_eq!(at(&robin, 9, 7), [0xe2, 0x58, 0x2a, 0xff]);
        let cardinal = bird_picture(Kind::Cardinal, art::STAND, false);
        assert_eq!(at(&cardinal, 10, 6), [0x12, 0x0e, 0x12, 0xff]);
    }

    #[test]
    fn a_step_can_have_them_come_by_the_clock_with_the_next_due_soon() {
        let mut perching = perching(one_window());
        let now = Wall {
            hour: HOUR,
            into: 10.0,
        };
        let who = perching.due_in(now, 2.0).unwrap();
        let line = perching.describe(Instant::now(), Some(now), None, false, PIXEL, 2.0);
        assert!(
            line.ends_with(&format!("next {} in 2s", who_name(who))),
            "{line}"
        );
        // Asked again, longer than it is to the next, even after one has
        // come: one that has not been comes in that time.
        let start = Instant::now();
        let mut perching = self::perching(one_window());
        perching.due_in(now, 1.0);
        perching.tend(
            start,
            Some(now),
            None,
            false,
            None,
            PIXEL,
            &mut Turns::default(),
        );
        let later = Wall {
            hour: HOUR,
            into: 11.0,
        };
        assert_eq!(
            perching.tend(
                start,
                Some(later),
                None,
                false,
                None,
                PIXEL,
                &mut Turns::default()
            ),
            Next::Flying
        );
        perching.saw(one_window(), PIXEL);
        perching.tend(
            start,
            Some(later),
            None,
            false,
            None,
            PIXEL,
            &mut Turns::default(),
        );
        assert!(perching.bird_kind().is_some() || perching.elf_here());
        perching.clear();
        perching.due_in(later, 1000.0);
        let line = perching.describe(start, Some(later), None, false, PIXEL, 2.0);
        assert!(line.ends_with(" in 1000s"), "{line}");
        // Never so far that the clock cannot be worked out.
        perching.due_in(later, 1e20);
        perching.describe(start, Some(later), None, false, PIXEL, 2.0);
        // A visit under way stays when the clock is put forward.
        let mut perching = bird(1, None);
        let began = state(&perching).kept.began;
        let clock = |into: f64| Some(Wall { hour: HOUR, into });
        // (Sent by the real clock; these tests go by one of their own.)
        perching.bird.as_mut().unwrap().kept.looked.1 = None;
        perching.tend(
            began,
            clock(10.0),
            None,
            false,
            None,
            PIXEL,
            &mut Turns::default(),
        );
        assert!(perching.bird_kind().is_some());
        perching.due_in(
            Wall {
                hour: HOUR,
                into: 10.1,
            },
            500.0,
        );
        perching.tend(
            began + secs(0.1),
            clock(10.1),
            None,
            false,
            None,
            PIXEL,
            &mut Turns::default(),
        );
        assert!(perching.bird_kind().is_some());
    }
}
