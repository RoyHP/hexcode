//! On about one flight in two the sleigh lets go what it has, on Christmas
//! Eve and Christmas Day on every one, and whenever it is caught: clicked,
//! before it has let it go (see `santa::Santa::caught`). That is a present, or a
//! cookie in its place (see `cookie::instead`). Of the presents two in three
//! float: they drift down and hover in mid-air (see `air`). The third lands,
//! and what follows here is of that. It is tossed
//! from the pile behind the driver: it goes up in an arc and comes down on
//! the top edge of a session's window. (The sleigh flies lower than the
//! tops of the windows nearly all its way, so a present that only fell
//! would never land on one.) Or it is not tossed but drops, to the bottom
//! edge of the app's window, where that is the better place. Either way it
//! goes on the way the sleigh is going, so where it comes
//! to rest follows from where the sleigh was (and back only where there is
//! no place ahead for one that is sure to come: `Leaving::sure`); and it
//! grows as it comes,
//! from the size of those on the pile, further off, to its own.
//!
//! There it lies, or hovers, until it is clicked, when it opens and out comes
//! what is in it (see `gift`), or until its time is up. Up to `MOST` may be in the window at once,
//! the cookies counted with them, each
//! clear of the others; one let go while so many are there is not taken.
//! One that lies on the window of a session that is not shown just now
//! is kept, and is there again when its window is: it gives way to a new
//! one only when there would be more than `MOST` of them otherwise.
//!
//! Which flights let one go, how far along, which of the six presents
//! it is and whether it floats are worked out from the seed and the hour, as
//! everything else
//! about a flight is. Where it comes to rest is found again whenever it is
//! drawn, from where the windows are then: it stays with its window, or, if it
//! floats, at the same share of the app's.
//!
//! It may lie over most of what there is in the window (a title, a tag, a
//! button, the edge of a window): it is there to be clicked, a click on it
//! is its own, and once it has been opened what was under it is there
//! again. It lands where it covers least, though, one that floats stops where
//! it covers nothing if there is such a place, and there are a few
//! things neither is ever over: see `Ground`.
//!
//! The Christmas cookies the sleigh lets go (see `cookie`) are kept
//! here among the presents, and all that is said here of a present is so of a
//! cookie: a `design` past the presents' is a cookie's (see `Kind`). So it is of
//! the parcels that are let go at Valentine's, by others and never beside a
//! present (see `valentine::parcels`). But the
//! presents take no notice of them. A cookie goes where there is room beside
//! the presents, and one that is where a present is to come to rest moves over
//! for it (see `Present::make_way`).

mod air;
mod art;
mod wiggle;

use std::time::{Duration, Instant};

use super::cookie::{self, COOKIES};
use super::{Grounded, Moments, Next, chance, gift};
use crate::valentine::{
    self,
    parcels::{self, PARCELS, Parcel},
};

pub use air::{Aim, NO_SHADOW, SHADOW, Shadow};
pub use art::{DESIGNS, HEIGHT, WIDTH};
pub use wiggle::{GLOWS_UNDER, Move, Pose, picture as posed};

/// How many flights in each one let go what they have by themselves, but on
/// Christmas Eve and Christmas Day, when all do (see `eve`).
const SHARE: f64 = 0.5;
/// How many presents and cookies may be in the window at once, the two together:
/// in the air, at rest or opening. One let go while so many are there is not
/// taken. (On Christmas Eve and Christmas Day, when the sleigh comes every five
/// minutes and always lets something go (see `eve`), so many are there after a
/// quarter of an hour if none is opened, and it brings the next when one of them
/// is opened or gone.)
pub const MOST: usize = 3;
/// And how many of Valentine's parcels, which there are at another time of year.
pub const MOST_PARCELS: usize = 5;
/// How far along its way the sleigh is when it lets go: somewhere between
/// these, which is while the pile is over the middle half of the window.
pub(super) const LETS_GO: (f32, f32) = (0.4, 0.8);
/// How large a present's pixels are, in points: as the pet's are, and
/// all that comes by in the winter but the sleigh, whose own are larger
/// (and smaller in a small window, where a present's are not).
const POINTS: f32 = 2.0;
/// Where on the sleigh it leaves from: the middle of its foot, in the
/// sleigh's art pixels, for one on the top of the pile; and how high one
/// is that lies there, in the same. That is how large it is as it leaves.
const PILE: (f32, f32) = (20.0, 17.0);
const PILED: f32 = 8.0;
/// How far on it is carried the way the sleigh is going (which is always
/// to the right), in the sleigh's art pixels: where a plain toss brings it
/// down.
const CARRY: f32 = 20.0;
/// How much further on than that a place may be, in the same, and in the
/// present's own at the least (which is more in a small window, where the
/// sleigh is small and a present is not): room for the widest of them to
/// lie beyond two others. It is about as far as the sleigh goes itself
/// while the present is in the air. Only where there is no place at all
/// within that is one further on taken; and one behind where it left only for
/// a present that is `sure` to come, where there is none ahead either.
const REACH: f32 = 60.0;
const REACH_AT_LEAST: f32 = 3.0 * art::BOX_WIDTH as f32;
/// What a place costs, that the best may be taken: one for each present's
/// size of things that it covers there, this much for being at the end of
/// its reach and not where a plain toss brings it (and so in proportion),
/// and this much for being at the bottom and not on a window. So it lands
/// on a window's edge clear of the title and the tags where there is room
/// in reach, or over an end of one of them; and it drops to the bottom
/// where it would have to lie across the middle of them.
const COST_OF_REACHING: f32 = 0.15;
const COST_OF_THE_BOTTOM: f32 = 0.28;
/// How far two presents side by side keep from each other, in their
/// pixels: so that their glows do not run together.
const APART: f32 = 4.0;
/// How much of a thing it is never over a present may reach into all the
/// same, by its height, in its pixels: less than can be read any the worse
/// for. It does not go elsewhere for so little.
const LETS_BE: f32 = 1.5;
/// How much lower than the bottom edge one at the bottom may stand, in its
/// pixels, where it would otherwise reach up over what is written in a
/// session's window: its outline and a row of it are out of sight then.
/// (With small text the strip under the windows is lower than a present is
/// high, and at the bottom of a session is what is typed or asked there.)
const LOWERS: f32 = 2.0;
/// How far above the higher of where it leaves and where it lands one
/// goes that is tossed onto a window, in its art pixels, and how fast it
/// falls, in points a second each second.
const RISE: f32 = 9.0;
const GRAVITY: f32 = 450.0;
/// The hops it settles with when it lands: how high each is, in art
/// pixels, and how long it takes, in seconds.
const HOPS: [(f32, f32); 2] = [(4.0, 0.27), (2.0, 0.17)];
/// How long it lies if nobody opens it, the last of which it fades. That
/// is by the clock on the wall, so that one left when the Mac was put to
/// sleep is not there still in the morning, and by the app's own time as
/// well, so that a clock set back does not keep it for ever: whichever
/// says it has lain longer.
pub const STAYS: Duration = Duration::from_secs(32 * 60);
const FADES: Duration = Duration::from_millis(800);
/// How long may pass between two looks at one in the air, and how long
/// one is in the air at the most with nowhere to be drawn. After that it
/// is simply at rest: it does not carry on from the middle of its fall.
const STALL: Duration = Duration::from_secs(1);
const LONGEST_FALL: Duration = Duration::from_secs(2);
/// How many of the presents land on an edge; the rest float (see `air`).
pub(super) const LANDS: f64 = 1.0 / 3.0;
/// How many flights either side are looked through for the nearest that
/// lets a present go. (It is one in two: the next is never far.)
const FAR: usize = 200;

/// What can be let go. The designs from 0 to `DESIGNS` are the
/// presents, and those after them the cookies, in the order of `COOKIES`: the
/// sleigh's. After those are the parcels there are at Valentine's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Present,
    Cookie,
    Parcel,
}

/// How many designs there are of all of them.
const ALL: usize = DESIGNS + COOKIES.len() + PARCELS;

/// The design of a cookie, by its place in `COOKIES`.
pub fn of_cookie(cookie: usize) -> usize {
    DESIGNS + cookie % COOKIES.len()
}

/// Which cookie a design is, if it is one.
pub fn cookie_of(design: usize) -> Option<usize> {
    let cookie = (design % ALL).checked_sub(DESIGNS)?;
    (cookie < COOKIES.len()).then_some(cookie)
}

/// The design of a parcel.
pub fn of_parcel(parcel: Parcel) -> usize {
    DESIGNS + COOKIES.len() + parcel.place()
}

/// Which parcel a design is, if it is one.
pub fn parcel_of(design: usize) -> Option<Parcel> {
    let place = (design % ALL).checked_sub(DESIGNS + COOKIES.len())?;
    Parcel::ALL.get(place).copied()
}

/// The room a design is drawn in, in its pixels: across and up. (A parcel may
/// be taller than a present is, and its picture is as much higher.)
fn room_of(design: usize) -> (usize, usize) {
    match Kind::of(design) {
        Kind::Parcel => (parcels::WIDEST, parcels::TALLEST),
        Kind::Present | Kind::Cookie => (art::BOX_WIDTH, art::BOX_HEIGHT),
    }
}

/// Where that room begins in its picture.
fn inset(design: usize) -> (usize, usize) {
    ((WIDTH - room_of(design).0) / 2, art::INSET.1)
}

/// How high the picture of a design is, as it lies on an edge.
pub fn height(design: usize) -> usize {
    inset(design).1 + room_of(design).1
}

impl Kind {
    pub fn of(design: usize) -> Kind {
        match (cookie_of(design), parcel_of(design)) {
            (Some(_), _) => Kind::Cookie,
            (_, Some(_)) => Kind::Parcel,
            _ => Kind::Present,
        }
    }

    /// How many of them may be in the window at once.
    fn most(self) -> usize {
        match self {
            Kind::Present | Kind::Cookie => MOST,
            Kind::Parcel => MOST_PARCELS,
        }
    }

    /// Whether the two are counted together for that.
    fn shares(self, other: Kind) -> bool {
        (self == Kind::Parcel) == (other == Kind::Parcel)
    }

    /// What one is called.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Present => "present",
            Kind::Cookie => "cookie",
            Kind::Parcel => "parcel",
        }
    }
}

/// What a flight lets go, and when.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drop {
    /// How far along its way the sleigh is then, from 0 to 1.
    pub along: f32,
    /// Which present, from 0.
    pub design: usize,
    /// Whether it floats, and where it goes.
    pub aim: Aim,
}

/// One flight: its hour, and which of the hour's it is.
type Flight = (i64, usize);

/// A number from 0 to 1 for one thing about a flight's present.
fn drawn(seed: u64, (hour, which): Flight, of: u64) -> f64 {
    chance(seed, hour, 20 + 4 * which as u64 + of)
}

/// Whether a flight lets go by itself what it has, a present or a cookie.
pub(super) fn by_itself(seed: u64, flight: Flight) -> bool {
    drawn(seed, flight, 0) < SHARE
}

/// Whether a flight lets a present go.
fn lets_go(seed: u64, flight: Flight) -> bool {
    by_itself(seed, flight) && !cookie::instead(seed, flight)
}

/// The present chance gives a flight, whatever its neighbours have.
fn first_choice(seed: u64, flight: Flight) -> usize {
    ((drawn(seed, flight, 1) * DESIGNS as f64) as usize).min(DESIGNS - 1)
}

/// The flight before one, and the flight after.
fn before(seed: u64, (hour, which): Flight) -> Flight {
    if which > 0 {
        return (hour, which - 1);
    }
    let hour = hour - 3600;
    (hour, usize::from(Moments::of(seed, hour).second.is_some()))
}

fn after(seed: u64, (hour, which): Flight) -> Flight {
    if which == 0 && Moments::of(seed, hour).second.is_some() {
        (hour, 1)
    } else {
        (hour + 3600, 0)
    }
}

/// The nearest flight that lets a present go, going that way from one.
fn nearest(seed: u64, from: Flight, step: fn(u64, Flight) -> Flight) -> Option<Flight> {
    let mut at = from;
    (0..FAR).find_map(|_| {
        at = step(seed, at);
        lets_go(seed, at).then_some(at)
    })
}

/// Which present a flight has. It is the one chance gives it, unless the
/// flight with a present before it was given the same: of presents given
/// the same one after another, every second has another instead, which
/// is neither that one nor the one the next present is given. So no two
/// flights running that let a present go let the same one go, and each is
/// as likely as any other. (That is of flights, not of presents seen: a
/// flight whose present is not taken, because one lies there already or
/// there is nowhere for it to land, is passed over, and the one seen next
/// may be the same as the one seen last.)
fn design(seed: u64, flight: Flight) -> usize {
    let own = first_choice(seed, flight);
    let mut same = 0;
    let mut at = flight;
    while same < FAR
        && let Some(earlier) = nearest(seed, at, before)
        && first_choice(seed, earlier) == own
    {
        same += 1;
        at = earlier;
    }
    if same % 2 == 0 {
        return own;
    }
    let next = nearest(seed, flight, after).map(|later| first_choice(seed, later));
    let others: Vec<usize> = (0..DESIGNS)
        .filter(|other| *other != own && Some(*other) != next)
        .collect();
    others[((drawn(seed, flight, 3) * others.len() as f64) as usize).min(others.len() - 1)]
}

impl Drop {
    /// The present one of an hour's flights lets go, if it lets one go.
    pub fn of(seed: u64, hour: i64, which: usize) -> Option<Drop> {
        lets_go(seed, (hour, which)).then(|| Self::sure(seed, hour, which))
    }

    /// What it would let go, whether or not it does: for a flight that is
    /// caught, for the days when each lets one go, and for tests.
    pub fn sure(seed: u64, hour: i64, which: usize) -> Drop {
        let share = drawn(seed, (hour, which), 2) as f32;
        let aims = |of: u64| chance(seed, hour, 0xa1_0000 + 4 * which as u64 + of);
        Drop {
            along: LETS_GO.0 + (LETS_GO.1 - LETS_GO.0) * share,
            design: design(seed, (hour, which)),
            aim: Aim {
                floats: aims(0) >= LANDS,
                on: aims(1) as f32,
                down: aims(2) as f32,
            },
        }
    }
}

/// How many physical pixels each of a present's pixels is.
pub fn pixel(scale: f32) -> u32 {
    (POINTS * scale).round().max(1.0) as u32
}

/// A present as it leaves the sleigh: which one, where the middle of its
/// foot is then and how large the sleigh's pixels are (both in physical
/// pixels), and when that was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leaving {
    pub design: usize,
    pub from: (f32, f32),
    pub sleigh: u32,
    pub at: Instant,
    /// It is to come down somewhere, if anywhere at all: behind where it
    /// left, too, where there is no place ahead. (Somebody caught the
    /// sleigh; or it is a day when each flight has one.)
    pub sure: bool,
    /// Whether it is to float or to land, and where it aims.
    pub aim: Aim,
    /// Of a cookie, what which one it is, is drawn from (see `cookie::pick`):
    /// that is settled as it leaves.
    pub baked: Option<u64>,
}

impl Leaving {
    /// One let go by a sleigh whose own top-left corner is at `sleigh`,
    /// each of its pixels being `pixel` across: to land on an edge, unless
    /// it is given another aim.
    pub fn off(sleigh: (f32, f32), pixel: u32, design: usize, at: Instant) -> Leaving {
        let size = pixel as f32;
        Leaving {
            design,
            from: (sleigh.0 + PILE.0 * size, sleigh.1 + PILE.1 * size),
            sleigh: pixel,
            at,
            sure: false,
            aim: Aim::LANDS,
            baked: None,
        }
    }

    /// How large it is as it leaves, given how large its pixels are to be
    /// where it lands: a part of what it will be then.
    fn small(&self, pixel: u32) -> f32 {
        let own = (room_of(self.design).1 as u32 * pixel) as f32;
        (PILED * self.sleigh as f32 / own).min(1.0)
    }
}

/// A part of the window that something read or clicked is in: a title, a
/// button, a session's window. In physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Block {
    pub from: (f32, f32),
    pub to: (f32, f32),
}

/// What a present rests on: the top edge of a session's window, or the
/// bottom edge of the app's; or nothing, for one that floats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Home {
    Window(u64),
    Floor,
    /// In mid-air, so far across the window and down it, of as far as it can
    /// be with all of it in sight (0 to `u16::MAX`: see `air`).
    Air(u16, u16),
    /// For tests: nothing, with the middle of its foot at a point of the
    /// window (in physical pixels) whatever is there, to see who is given
    /// a click on a present that lies over something.
    Put(i32, i32),
}

/// An edge a present can rest on: how far down the window it is, and from
/// where to where it runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ledge {
    pub home: Home,
    pub y: f32,
    pub from: f32,
    pub to: f32,
}

/// The window as a present finds it: the edges there are to rest on, what
/// there is about them, and the sessions there are (a present on the
/// window of one that is no more is gone; on one that is only not up just
/// now, it waits out of sight).
///
/// What there is in the window is of two kinds. A few things a present never
/// comes to rest over: the other presents and the window's own buttons
/// (`taken`), and whatever of these there is as it is let go (`passing`): the
/// line being typed at in a session's window, a question
/// Claude is asking there, a dialog or a bar open over it, a gift that is out,
/// and whoever stands or sits there. Everything else it may lie over (`lain_on`), in front
/// of it; but it lands where it covers least of that. Once it has its place it
/// is not moved for anything that comes to be under it, a question or the line
/// typed at any more than a title: a click takes it off. Only the window's own
/// buttons and the other presents it stays clear of, in a window that has
/// become too small for them all as they were (see `Aside`). (Visitors, who are not to be clicked
/// away, keep clear of all of it.)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ground {
    pub ledges: Vec<Ledge>,
    pub taken: Vec<Block>,
    pub passing: Vec<Block>,
    pub lain_on: Vec<Block>,
    /// The part of each session's window that is written in, which counts
    /// among those whole for a present on an edge.
    pub written: Vec<Block>,
    /// And the words that are there, for one that floats, which goes where
    /// there are none. (Only as a present is let go: a frame that has one to
    /// place and no more does not look for them.)
    pub words: Vec<Block>,
    pub sessions: Vec<u64>,
    /// How large the window is.
    pub view: (f32, f32),
    /// How far below a window's top edge the foot of one on it may be: no
    /// further than the window's own empty border, where nothing is
    /// written. It stands on the edge itself wherever there is room for it
    /// above, and lower only by what is wanting (the app's window fills the
    /// screen and has no title bar).
    pub sinks: f32,
    /// How far down the window what is written in the sessions' windows
    /// goes: one at the bottom stands a little lower than the bottom edge
    /// if it would reach up over that (see `LOWERS`).
    pub written_to: f32,
}

/// How large one of the presents is, in physical pixels: half its width
/// (each is as wide either side of the middle of its foot, or a cookie nearly:
/// then the wider), its height, and each of its own pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Size {
    half: f32,
    high: f32,
    pixel: f32,
}

impl Size {
    fn of(design: usize, pixel: u32) -> Size {
        let (left, top, right, bottom) = drawn_in(design);
        let wider = (WIDTH / 2).abs_diff(left).max(right.abs_diff(WIDTH / 2));
        Size {
            half: (wider as u32 * pixel) as f32,
            high: ((bottom - top) as u32 * pixel) as f32,
            pixel: pixel as f32,
        }
    }
}

impl Ground {
    /// The same, with something more that a present about to come down keeps
    /// clear of: where a bird sits, say. (Once it has landed it is the bird
    /// that keeps clear of the present.)
    pub fn clear_of(&self, there: impl IntoIterator<Item = Block>) -> Ground {
        let mut ground = self.clone();
        ground.passing.extend(there);
        ground
    }

    /// All that a present that is let go now is not to come to rest over.
    fn never(&self) -> impl Iterator<Item = &Block> {
        self.taken.iter().chain(&self.passing)
    }

    /// How much room there is where one rests: how large the window is, for
    /// one that floats, and from where to where its edge runs, for any other.
    fn room(&self, home: Home) -> Option<(f32, f32)> {
        match home {
            Home::Air(..) => Some(self.view),
            home => self.ledge(home).map(|ledge| (ledge.from, ledge.to)),
        }
    }

    fn ledge(&self, home: Home) -> Option<&Ledge> {
        self.ledges.iter().find(|ledge| ledge.home == home)
    }

    /// Whether what a present rested on is no more.
    fn gone(&self, home: Home) -> bool {
        matches!(home, Home::Window(session) if !self.sessions.contains(&session))
    }

    /// All that one on an edge may lie over.
    fn lies_over(&self) -> impl Iterator<Item = &Block> {
        self.lain_on.iter().chain(&self.written)
    }

    /// How far down the foot of one so large is that stands on an edge: at
    /// the edge, or on a window as much lower as it takes to have all of it
    /// in sight, nowhere if that is too low (see `sinks`); or at the bottom
    /// as much lower as it takes to be clear of what is written over it, if
    /// that is no more than `LOWERS`.
    fn foot(&self, ledge: &Ledge, size: Size) -> Option<f32> {
        if ledge.home == Home::Floor {
            let over = self.written_to - (ledge.y - size.high);
            return Some(ledge.y + over.ceil().clamp(0.0, LOWERS * size.pixel));
        }
        let foot = ledge.y.max(size.high);
        (foot - ledge.y <= self.sinks).then_some(foot)
    }

    /// The things among `of` that one so large with its foot so far down
    /// may be over, and the height of each that it then covers.
    fn beside<'a>(
        of: impl IntoIterator<Item = &'a Block>,
        foot: f32,
        size: Size,
    ) -> impl Iterator<Item = (&'a Block, f32)> {
        let top = foot - size.high;
        // (Half a pixel of slack: two that only meet are clear.)
        of.into_iter().filter_map(move |block| {
            let high = block.to.1.min(foot) - block.from.1.max(top);
            (high > 0.5).then_some((block, high))
        })
    }

    /// Where along an edge the middle of a present's foot may be: from
    /// where to where, and between those the stretches (neither end of
    /// each in it) where it would be over something of `never`.
    fn open<'a>(
        ledge: &Ledge,
        foot: f32,
        size: Size,
        never: impl Iterator<Item = &'a Block>,
    ) -> Open {
        let within = (
            (ledge.from + size.half).ceil(),
            (ledge.to - size.half).floor(),
        );
        let shut = Self::beside(never, foot, size)
            .filter(|(_, high)| *high > LETS_BE * size.pixel)
            .map(|(block, _)| (block.from.0 - size.half, block.to.0 + size.half))
            .collect();
        Open { within, shut }
    }

    /// How much of what there is one would cover with the middle of its
    /// foot there, as a part of its own size.
    fn covers(&self, x: f32, foot: f32, size: Size) -> f32 {
        let area: f32 = Self::beside(self.lies_over(), foot, size)
            .map(|(block, high)| {
                let wide = block.to.0.min(x + size.half) - block.from.0.max(x - size.half);
                wide.max(0.0) * high
            })
            .sum();
        area / (2.0 * size.half * size.high)
    }

    /// Where a present that rests so far along its edge stands now: the
    /// top-left corner of its picture. That is where it came to rest, or if
    /// the window's own buttons or another present are there now, the window
    /// being smaller, the nearest place on its edge with room. Nowhere, if its edge is not there or has no room at all.
    /// Of one that floats it is where that hovers, at its lowest (see `air`).
    pub fn place(&self, home: Home, share: f32, design: usize, pixel: u32) -> Option<(f32, f32)> {
        match home {
            Home::Put(x, y) => return Some(corner_of(design, (x as f32, y as f32), pixel)),
            Home::Air(across, down) => {
                let (x, y) = self.hovers((across, down), design, pixel)?;
                return Some(corner_of(design, (x, y), pixel));
            }
            Home::Window(_) | Home::Floor => {}
        }
        let size = Size::of(design, pixel);
        let ledge = self.ledge(home)?;
        let foot = self.foot(ledge, size)?;
        let span = ledge.to - ledge.from - 2.0 * size.half;
        let wanted = ledge.from + size.half + share * span;
        let x = Self::open(ledge, foot, size, self.taken.iter()).nearest(wanted)?;
        Some(corner_of(design, (x, foot), pixel))
    }

    /// The nearest place to one, on what a cookie rests on there, that is clear
    /// of all it is never over: in the air, one near it that covers nothing, if
    /// there is one, and otherwise the best there is.
    fn moved_over(
        &self,
        home: Home,
        (x, y): (f32, f32),
        design: usize,
        pixel: u32,
    ) -> Option<(Home, f32)> {
        if let Home::Air(..) = home {
            return Some((self.air_beside((x, y), design, pixel)?, 0.0));
        }
        let size = Size::of(design, pixel);
        let ledge = self.ledge(home)?;
        let foot = self.foot(ledge, size)?;
        let x = Self::open(ledge, foot, size, self.never()).nearest(x)?;
        Some((home, Self::share(ledge, size, x)))
    }

    /// How far along an edge a present rests with the middle of its foot at
    /// `x`.
    fn share(ledge: &Ledge, size: Size, x: f32) -> f32 {
        let span = ledge.to - ledge.from - 2.0 * size.half;
        if span > 0.0 {
            ((x - ledge.from - size.half) / span).clamp(0.0, 1.0)
        } else {
            0.5
        }
    }

    /// Where a present comes to rest that the sleigh lets go there: what it
    /// rests on, and how far along. It floats or lands as its aim has it; if
    /// there is no place for that, one that is `sure` to come does the other. (It
    /// goes to an edge ahead rather than fly far back to float.)
    pub fn landing(&self, leaving: &Leaving, pixel: u32) -> Option<(Home, f32)> {
        let floats = |far| Some((self.in_the_air(leaving, pixel, far)?, 0.0));
        let lands = || self.on_an_edge(leaving, pixel);
        let sure = false;
        let lands_ahead = || self.on_an_edge(&Leaving { sure, ..*leaving }, pixel);
        match (leaving.aim.floats, leaving.sure) {
            (true, false) => floats(false),
            (true, true) => (floats(false).or_else(lands_ahead))
                .or_else(|| floats(true))
                .or_else(lands),
            (false, false) => lands(),
            (false, true) => lands().or_else(|| floats(true)),
        }
    }

    /// Where one lands.
    ///
    /// It goes on, the way the sleigh is going. A plain toss
    /// carries it `CARRY` on, and from where it left to `REACH` beyond that
    /// the best place there is is taken, on the top edge of a session's
    /// window or at the bottom of the app's: the one that covers least, near
    /// where a plain toss brings it, and rather on a window than at the
    /// bottom (see `COST_OF_REACHING`). Only if there is none within reach
    /// is it looked for further on. If there is none ahead at all, one that
    /// is `sure` to come has the nearest behind; any other is not let go.
    fn on_an_edge(&self, leaving: &Leaving, pixel: u32) -> Option<(Home, f32)> {
        let from = leaving.from.0;
        if !from.is_finite() {
            return None;
        }
        let size = Size::of(leaving.design, pixel);
        let plain = from + CARRY * leaving.sleigh as f32;
        let reach = (REACH * leaving.sleigh as f32).max(REACH_AT_LEAST * pixel as f32);
        let ahead = [(from, plain + reach), (from, f32::MAX)];
        let behind = leaving.sure.then_some((f32::MIN, f32::MAX));
        ahead.into_iter().chain(behind).find_map(|(from, to)| {
            let spots = self.ledges.iter().filter_map(|ledge| {
                let foot = self.foot(ledge, size)?;
                let open = Self::open(ledge, foot, size, self.never()).only((from, to));
                // (What it covers changes evenly from the end of one
                // thing to the end of the next, so the best place is at
                // one of those, or beside something it is never over, or
                // where a plain toss brings it.)
                let ends = Self::beside(self.lies_over(), foot, size).flat_map(|(block, _)| {
                    let (from, to) = (block.from.0, block.to.0);
                    [
                        from - size.half,
                        from + size.half,
                        to - size.half,
                        to + size.half,
                    ]
                });
                let bottom = if ledge.home == Home::Floor {
                    COST_OF_THE_BOTTOM
                } else {
                    0.0
                };
                let cost = |x: f32| {
                    let off = (x - plain).abs() / reach;
                    self.covers(x, foot, size) + COST_OF_REACHING * off + bottom
                };
                let beside = open.shut.iter().flat_map(|(from, to)| [*from, *to]);
                ends.chain(beside)
                    .chain([plain])
                    .filter_map(|wanted| open.nearest(wanted))
                    .map(|x| (cost(x), x))
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(cost, x)| (cost, ledge, x))
            });
            spots
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, ledge, x)| (ledge.home, Self::share(ledge, size, x)))
        })
    }
}

/// Where along an edge the middle of a present's foot may be (see
/// `Ground::open`).
struct Open {
    within: (f32, f32),
    shut: Vec<(f32, f32)>,
}

impl Open {
    /// The same, and no further back or on than that.
    fn only(mut self, (from, to): (f32, f32)) -> Open {
        self.within = (
            self.within.0.max(from.ceil()),
            self.within.1.min(to.floor()),
        );
        self
    }

    /// The nearest open place to one, on a whole pixel, if there is any.
    fn nearest(&self, wanted: f32) -> Option<f32> {
        let (least, most) = self.within;
        // (A place that is not a number is no place.)
        if !(most >= least && wanted.is_finite()) {
            return None;
        }
        let open = |x: f32| {
            (least..=most).contains(&x) && !self.shut.iter().any(|(from, to)| x > *from && x < *to)
        };
        let wanted = wanted.clamp(least, most).round();
        let either_side = self
            .shut
            .iter()
            .flat_map(|(from, to)| [from.floor(), to.ceil()]);
        std::iter::once(wanted)
            .chain(either_side)
            .filter(|x| open(*x))
            .min_by(|a, b| (a - wanted).abs().total_cmp(&(b - wanted).abs()))
    }
}

/// The top-left corner of a present's picture, at its own size, where the
/// middle of its foot is at a point: on a whole pixel.
fn corner(x: f32, foot: f32, pixel: u32) -> (f32, f32) {
    let (wide, high) = (
        (WIDTH as u32 * pixel) as f32,
        (HEIGHT as u32 * pixel) as f32,
    );
    ((x - wide / 2.0).round(), (foot - high).round())
}

/// And the other way about: where the middle of its foot is.
fn stands_at((x, y): (f32, f32), pixel: u32) -> (f32, f32) {
    let (wide, high) = (
        (WIDTH as u32 * pixel) as f32,
        (HEIGHT as u32 * pixel) as f32,
    );
    (x + wide / 2.0, y + high)
}

/// How much higher the picture of a design is than a present's.
fn taller(design: usize, pixel: u32) -> f32 {
    ((height(design) - HEIGHT) as u32 * pixel) as f32
}

/// The same two of any design.
fn corner_of(design: usize, (x, foot): (f32, f32), pixel: u32) -> (f32, f32) {
    let (x, top) = corner(x, foot, pixel);
    (x, top - taller(design, pixel))
}

fn foot_of(design: usize, corner: (f32, f32), pixel: u32) -> (f32, f32) {
    let (x, foot) = stands_at(corner, pixel);
    (x, foot + taller(design, pixel))
}

/// The way of a present through the air. One tossed onto a window goes up
/// from where it leaves to a little above the higher end and down to
/// where it lands; one that falls to the bottom only falls. Either grows
/// evenly to its own size on the way, and settles with a hop or two. In
/// physical pixels and seconds; its places are of the middle of its foot.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Path {
    from: (f32, f32),
    to: (f32, f32),
    top: f32,
    gravity: f32,
    up: f32,
    down: f32,
    pixel: f32,
    small: f32,
}

impl Path {
    fn new(leaving: &Leaving, to: (f32, f32), home: Home, pixel: u32, scale: f32) -> Path {
        let from = leaving.from;
        let size = Size::of(leaving.design, pixel);
        let rise = if home == Home::Floor { 0.0 } else { RISE };
        // (Never above the window: what is up there cannot be seen.)
        let top = (from.1.min(to.1) - rise * pixel as f32)
            .max(size.high)
            .min(from.1.min(to.1));
        let gravity = GRAVITY * scale.max(0.1);
        let time = |fall: f32| (2.0 * fall.max(0.0) / gravity).sqrt();
        Path {
            from,
            to,
            top,
            gravity,
            up: time(from.1 - top),
            down: time(to.1 - top),
            pixel: pixel as f32,
            small: leaving.small(pixel),
        }
    }

    /// How long until it has landed, and until it lies still.
    fn lands(&self) -> f32 {
        self.up + self.down
    }

    fn takes(&self) -> f32 {
        self.lands() + HOPS.iter().map(|(_, secs)| secs).sum::<f32>()
    }

    /// Where the middle of its foot is so long after it left, and how much
    /// of its own size it has.
    fn at(&self, after: f32) -> ((f32, f32), f32) {
        let after = after.max(0.0);
        let lands = self.lands();
        if after >= lands {
            // Each hop is a small arc of its own, straight up and down.
            let mut since = after - lands;
            for (high, secs) in HOPS {
                if since < secs {
                    let part = since / secs;
                    let hop = high * self.pixel * 4.0 * part * (1.0 - part);
                    return ((self.to.0, self.to.1 - hop), 1.0);
                }
                since -= secs;
            }
            return (self.to, 1.0);
        }
        let part = after / lands;
        let x = self.from.0 + (self.to.0 - self.from.0) * part;
        let from_top = (after - self.up).abs();
        let y = self.top + self.gravity * from_top * from_top / 2.0;
        ((x, y), self.small + (1.0 - self.small) * part)
    }
}

/// The way of a present from the sleigh to where it comes to rest: a fall
/// onto an edge, or a drift to where it floats.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Falls(Path),
    Drifts(air::Drift),
}

impl Way {
    /// How long until it lies still, or hovers.
    fn takes(&self) -> f32 {
        match self {
            Way::Falls(path) => path.takes(),
            Way::Drifts(drift) => drift.takes(),
        }
    }

    /// How it is so long after it left.
    fn at(&self, after: f32) -> On {
        match self {
            Way::Falls(path) => {
                let (at, grown) = path.at(after);
                On {
                    at,
                    grown,
                    lean: 0,
                    sinks: false,
                }
            }
            Way::Drifts(drift) => drift.at(after),
        }
    }
}

/// One on its way: where the middle of its foot is, how much of its own size
/// it has, how far its top leans, and whether it sinks to where it will
/// hover, and has its shadow there.
#[derive(Clone, Copy, Debug, PartialEq)]
struct On {
    at: (f32, f32),
    grown: f32,
    lean: i8,
    sinks: bool,
}

/// What of a present is shown: itself. (An opening one is drawn by what
/// opens it: see `gift::opening`.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    Whole,
}

/// How long one is opening, from the click, or is eaten: so long it keeps its
/// place, and draws nothing of its own.
fn opens(design: usize) -> Duration {
    match Kind::of(design) {
        Kind::Present | Kind::Parcel => gift::opening::OPENING,
        Kind::Cookie => cookie::eating::EATEN,
    }
}

fn colour(key: char) -> Option<[u8; 3]> {
    art::PALETTE
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, rgb)| *rgb)
}

/// What is at a place in the room a present is drawn in: a character of its
/// picture, '.' for nothing. (A cookie, which is smaller, stands in the middle
/// of that room.)
fn key_at(design: usize, x: usize, y: usize) -> char {
    let at = |rows: &[&str], x: usize, y: usize| {
        let key = rows.get(y).and_then(|row| row.as_bytes().get(x));
        key.map_or('.', |key| char::from(*key))
    };
    if let Some(parcel) = parcel_of(design) {
        let (rows, (wide, high)) = (parcel.rows(), room_of(design));
        let corner = ((wide - rows[0].len()) / 2, high - rows.len());
        let own = x.checked_sub(corner.0).zip(y.checked_sub(corner.1));
        return own.map_or('.', |(x, y)| at(rows, x, y));
    }
    let Some(cookie) = cookie_of(design) else {
        return at(&art::PRESENTS[design % ALL], x, y);
    };
    let rows = COOKIES[cookie].rows;
    let corner = cookie_corner(cookie);
    let own = x.checked_sub(corner.0).zip(y.checked_sub(corner.1));
    own.map_or('.', |(x, y)| at(rows, x, y))
}

/// Where in that room a cookie's own picture begins.
fn cookie_corner(cookie: usize) -> (usize, usize) {
    let rows = COOKIES[cookie].rows;
    let wide = rows.first().map_or(0, |row| row.len());
    ((art::BOX_WIDTH - wide) / 2, art::BOX_HEIGHT - rows.len())
}

/// Where a cookie's own picture begins in the picture it is drawn as while it
/// lies there.
pub fn cookie_inset(cookie: usize) -> (usize, usize) {
    let (x, y) = cookie_corner(cookie);
    (x + art::INSET.0, y + art::INSET.1)
}

/// The colour there, if there is anything.
fn colour_at(design: usize, x: usize, y: usize) -> Option<[u8; 3]> {
    let key = key_at(design, x, y);
    match Kind::of(design) {
        Kind::Present => colour(key),
        Kind::Cookie => gift::colour(key),
        Kind::Parcel => valentine::colour(key as u8),
    }
}

/// A present as a picture, `WIDTH` by `HEIGHT` RGBA pixels, see-through
/// around it.
pub fn picture(design: usize, Shown::Whole: Shown) -> Vec<u8> {
    let ((wide, high), (left, top)) = (room_of(design), inset(design));
    let mut rgba = vec![0u8; WIDTH * height(design) * 4];
    for (y, x) in (0..high).flat_map(|y| (0..wide).map(move |x| (y, x))) {
        if let Some([r, g, b]) = colour_at(design, x, y) {
            let at = (y + top) * WIDTH + x + left;
            rgba[at * 4..][..4].copy_from_slice(&[r, g, b, 0xff]);
        }
    }
    rgba
}

/// The light a cookie gives, a warm one.
const WARM: [u8; 3] = [0xff, 0xb8, 0x66];

/// The colour of a present's ribbon, which the burst it opens with takes and
/// the light it gives has; for a cookie, that of its light.
pub fn ribbon(design: usize) -> [u8; 3] {
    match Kind::of(design) {
        Kind::Present => colour(art::RIBBONS[design % ALL]).unwrap_or([0xff; 3]),
        Kind::Cookie => WARM,
        Kind::Parcel => parcel_of(design).map_or([0xff; 3], Parcel::glow),
    }
}

/// The rows of its picture a present's lid is in: the first of them, under
/// its bow, and the first of the box under it.
pub fn lid(design: usize) -> (usize, usize) {
    let (first, under) = art::LIDS[design % DESIGNS];
    (art::INSET.1 + first, art::INSET.1 + under)
}

/// The part of its picture a present is drawn in: the first column and
/// row of it, and those after the last, in art pixels.
fn drawn_in(design: usize) -> (usize, usize, usize, usize) {
    let solid = |x: usize, y: usize| key_at(design, x, y) != '.';
    let ((wide, high), inset) = (room_of(design), inset(design));
    let columns: Vec<usize> = (0..wide)
        .filter(|x| (0..high).any(|y| solid(*x, y)))
        .collect();
    let top = (0..high)
        .find(|y| (0..wide).any(|x| solid(x, *y)))
        .unwrap_or(0);
    let left = columns.first().copied().unwrap_or(0);
    let right = columns.last().map_or(wide, |last| last + 1);
    (
        inset.0 + left,
        inset.1 + top,
        inset.0 + right,
        inset.1 + high,
    )
}

/// What it looks like now: where the top-left corner of its picture is
/// and how large each of its pixels is once it lies there (in physical
/// pixels), how much of that size it has (less than all of it only in the
/// air), which present, what of it is shown and how strongly, and whether
/// it is still in the air or at rest in the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub x: f32,
    pub y: f32,
    pub pixel: u32,
    pub grown: f32,
    pub design: usize,
    pub shown: Shown,
    pub opacity: f32,
    pub over: bool,
    /// Which of the presents there are it is, and what it lies on, or is
    /// to land on.
    pub of: u64,
    pub home: Home,
    /// How it leans, hops and glows (see `wiggle`).
    pub pose: Pose,
    /// The shadow under one that floats, once it is low enough for one.
    pub shadow: Option<Shadow>,
}

impl Look {
    /// Whether it is a present, a cookie or a parcel.
    pub fn kind(&self) -> Kind {
        Kind::of(self.design)
    }

    /// Whether it floats: the snow on the edges and whoever comes by take no
    /// notice of it.
    pub fn floats(&self) -> bool {
        matches!(self.home, Home::Air(..))
    }

    /// Whether it is drawn over an open panel too: one that falls to an edge is,
    /// until it has landed. One that floats is under it all the way, as it is
    /// when it has stopped.
    pub fn over_panels(&self) -> bool {
        self.over && !self.floats()
    }

    /// How large the picture itself is drawn: with what there is of it under
    /// its foot, for one that floats.
    pub fn picture_size(&self) -> (f32, f32) {
        let (wide, high) = self.size();
        let (all, own) = (wiggle::rows_of(self.design, self.pose), height(self.design));
        (wide, high * all as f32 / own as f32)
    }

    /// How large its picture is drawn, across and down to its foot.
    pub fn size(&self) -> (f32, f32) {
        let pixel = self.pixel as f32 * self.grown;
        (WIDTH as f32 * pixel, height(self.design) as f32 * pixel)
    }

    /// The part of the window the present itself is drawn in, its glow
    /// aside, as it lies still.
    pub fn bounds(&self) -> Block {
        let (left, top, right, bottom) = drawn_in(self.design);
        let pixel = self.pixel as f32 * self.grown;
        let at = |x: usize, y: usize| (self.x + x as f32 * pixel, self.y + y as f32 * pixel);
        Block {
            from: at(left, top),
            to: at(right, bottom),
        }
    }

    /// Whether a click at a point is one on it: only one at rest takes
    /// clicks, and only where it is drawn.
    pub fn holds(&self, point: (f32, f32)) -> bool {
        let Block { from, to } = self.bounds();
        !self.over
            && self.shown == Shown::Whole
            && (from.0..to.0).contains(&point.0)
            && (from.1..to.1).contains(&point.1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    /// In the air: how it left the sleigh, and when by the clock on the
    /// wall (in seconds since 1970). For a still, how much of its fall it
    /// is kept at.
    Falling {
        leaving: Leaving,
        wall: f64,
        held: Option<f32>,
    },
    /// Lying there, since then by the app's time and by the clock.
    Resting { since: Instant, wall: f64 },
    /// Clicked: since when, and where its picture was. For a still, how
    /// far into its opening it is kept.
    /// (`up` is how high over its place it hovered just then.)
    Opening {
        since: Instant,
        at: (f32, f32),
        up: f32,
        held: Option<Duration>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Gift {
    /// Which it is of all there have been, to tell it from the others.
    serial: u64,
    design: usize,
    home: Home,
    /// How far along its edge it rests, from 0 to 1.
    share: f32,
    /// Where it is while another there before it is where it would be.
    aside: Option<Aside>,
    stage: Stage,
    /// When it was last looked at.
    looked: Instant,
    /// When it wiggles as it lies there.
    wiggle: wiggle::Wiggle,
    /// How it goes up and down, if it floats.
    hover: air::Hover,
    /// A cookie that moves over for a present: since when, and how far from
    /// its new place it was then.
    slides: Option<(Instant, (f32, f32))>,
}

/// How long a cookie takes to move over for a present.
const SLIDES: Duration = Duration::from_millis(700);
/// How near, in its pixels, a cookie that floats looks for a place to move
/// over to, before it looks anywhere.
const NEAR: f32 = 60.0;
/// What a cookie is known by among the presents (see `Look::of`): the presents
/// are counted as if there were none.
const COOKIES_FROM: u64 = 1 << 32;
/// And a parcel.
const PARCELS_FROM: u64 = 1 << 33;

/// Where one is that was pushed aside by one there before it, in a window
/// too small for both where they were, and stays when that one goes. But only for as long as there is as much room as there was
/// then (`Ground::room`): when the window has another size, or its edge is
/// another length, it is where it came to rest again, if it can be.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Aside {
    home: Home,
    share: f32,
    room: (f32, f32),
}

/// The presents there are, the oldest first; and after them the cookies, the
/// oldest first: none, or up to `MOST` of the two together. So a cookie gives
/// way to any present, wherever a later one does to an earlier.
#[derive(Default)]
pub struct Present {
    gifts: Vec<Gift>,
    /// How many presents there have been, how many cookies and how many
    /// parcels, to tell each from the others.
    given: u64,
    baked: u64,
    posted: u64,
    /// Whether the snow falls, and has moved in this frame (see
    /// `Present::snowed`).
    flakes: Option<bool>,
    /// Whether they are to hang still where they are (see `Present::hang`).
    hangs: bool,
    /// When the clock began that all that hover keep to (see `air`).
    began: Option<Instant>,
}

/// What the clock on the wall says: seconds since 1970.
pub fn wall() -> f64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.map_or(0.0, |since| since.as_secs_f64())
}

/// How long one has lain there that came to rest then: by the clock on
/// the wall or by the app's own time, whichever says longer. The clock
/// goes on while the Mac sleeps, which the app's time does not; and the
/// app's time goes on when the clock is set back.
fn lain(since: Instant, wall_then: f64, now: Instant, wall: f64) -> Duration {
    let own = now.saturating_duration_since(since);
    // (The two never agree to the last moment, and it is the app's time
    // that frames are counted by: the clock is heeded where it says a
    // good deal more.)
    if passed(wall_then, wall) > own + STALL {
        passed(wall_then, wall)
    } else {
        own
    }
}

/// How long it is by the clock on the wall since it said `then`. A clock
/// that says less than it did, or nothing sensible, says no time has
/// passed; one that says an age has says long enough.
fn passed(then: f64, wall: f64) -> Duration {
    Duration::from_secs_f64((wall - then).max(0.0).min(STAYS.as_secs_f64() * 2.0))
}

impl Present {
    /// A session has been started again and is another session now, in
    /// the same window: a present on that window is on it still.
    pub fn follow(&mut self, old: u64, new: u64) {
        for gift in &mut self.gifts {
            let aside = gift.aside.as_mut().map(|aside| &mut aside.home);
            for home in [&mut gift.home].into_iter().chain(aside) {
                if *home == Home::Window(old) {
                    *home = Home::Window(new);
                }
            }
        }
    }

    /// Whether there is one: in the air, lying there, or opening.
    pub fn lies(&self) -> bool {
        !self.gifts.is_empty()
    }

    /// Which presents there are (see `Look::of`), the oldest first.
    pub fn each(&self) -> impl Iterator<Item = u64> + '_ {
        self.gifts.iter().map(|gift| gift.serial)
    }

    /// How high the picture of one is, in its pixels.
    pub fn height_of(&self, of: u64) -> usize {
        let mut gifts = self.gifts.iter();
        gifts
            .find(|gift| gift.serial == of)
            .map_or(HEIGHT, |gift| height(gift.design))
    }

    /// The same, of those that float.
    pub fn floating(&self) -> impl Iterator<Item = u64> + '_ {
        let floats = |gift: &&Gift| matches!(gift.home, Home::Air(..));
        self.gifts.iter().filter(floats).map(|gift| gift.serial)
    }

    /// Where each present stands now, oldest first: its picture's
    /// top-left corner, as `Ground::place` finds it for one at rest or in
    /// the air (where it is to land), clear of those before it; where it was clicked, for one opening. None for
    /// one whose window is not up, or has no room left on its edge. So the
    /// first stays where it came to rest, and a later one gives way to an
    /// earlier where both cannot be (the windows were laid out again).
    fn places(&self, ground: &Ground, pixel: u32) -> Vec<Option<(f32, f32)>> {
        let mut around: Option<Ground> = None;
        let mut places = Vec::with_capacity(self.gifts.len());
        for gift in &self.gifts {
            // (What one that opens keeps clear is what it kept as it hovered:
            // none beside it is to stir for its opening.)
            let (place, keeps_at) = match gift.stage {
                Stage::Opening { at, up, .. } => (Some(at), Some((at.0, at.1 + up))),
                _ => {
                    let place = gift.place(around.as_ref().unwrap_or(ground), pixel);
                    (place, place)
                }
            };
            if let Some(kept) = keeps_at
                && self.gifts.len() > 1
            {
                around
                    .get_or_insert_with(|| ground.clone())
                    .taken
                    .push(keeps(kept, gift, pixel));
            }
            places.push(place);
        }
        places
    }

    /// The part of the window each keeps, at rest or where it is to come to
    /// rest, of those that lie there or are on their way. (Not of one that is
    /// opening.)
    pub fn rooms(&self, ground: &Ground, pixel: u32) -> Vec<Block> {
        let places = self.places(ground, pixel).into_iter();
        let there = self.gifts.iter().zip(places);
        let there = there.filter(|(gift, _)| !matches!(gift.stage, Stage::Opening { .. }));
        there
            .filter_map(|(gift, place)| Some(keeps(place?, gift, pixel)))
            .collect()
    }

    /// How many stand in the way of another: one in the air or opening
    /// does, and one at rest that has somewhere to be drawn. One at rest
    /// out of sight (its window is not up, or has no room left on its
    /// edge) does not: the next is taken all the same, and has its place
    /// if there would be more than `MOST` otherwise (see `let_go`).
    fn in_the_way(&self, places: &[Option<(f32, f32)>]) -> Vec<bool> {
        self.gifts
            .iter()
            .zip(places)
            .map(|(gift, place)| !matches!(gift.stage, Stage::Resting { .. }) || place.is_some())
            .collect()
    }

    /// How many of a kind there are.
    fn count(&self, kind: Kind) -> usize {
        self.gifts.iter().filter(|gift| gift.kind() == kind).count()
    }

    /// How many there are that are counted with one of a kind (see `Kind::most`).
    fn among(&self, kind: Kind) -> usize {
        let shares = |gift: &&Gift| gift.kind().shares(kind);
        self.gifts.iter().filter(shares).count()
    }

    /// Of those counted with a kind, the one that has lain there the longest
    /// out of sight, `seen` being whether each is to be seen: a present or a
    /// cookie, whichever came first.
    fn oldest(&self, kind: Kind, seen: &[bool]) -> Option<usize> {
        let hidden = self.gifts.iter().zip(seen).enumerate();
        let since = hidden.filter_map(|(at, (gift, seen))| match gift.stage {
            Stage::Resting { wall, .. } if !seen && gift.kind().shares(kind) => Some((at, wall)),
            _ => None,
        });
        since
            .min_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(at, _)| at)
    }

    /// Keep one more: a present after the presents there are and before the
    /// cookies, a cookie last. Returns where it is among them.
    /// (`wall` is what its wiggles are worked out from, with which it is.)
    fn take(&mut self, mut gift: Gift, wall: f64) -> usize {
        let kind = gift.kind();
        gift.serial = match kind {
            Kind::Present => {
                self.given += 1;
                self.given
            }
            Kind::Cookie => {
                self.baked += 1;
                COOKIES_FROM + self.baked
            }
            Kind::Parcel => {
                self.posted += 1;
                PARCELS_FROM + self.posted
            }
        };
        gift.wiggle = wiggle::Wiggle::new(gift.serial, wall);
        gift.hover = air::Hover::new(gift.serial);
        let at = match kind {
            Kind::Present => self.count(Kind::Present),
            Kind::Cookie | Kind::Parcel => self.gifts.len(),
        };
        self.gifts.insert(at, gift);
        at
    }

    /// The sleigh lets one go, at `wall` by the clock, whose pixels are to
    /// be `pixel` across. It is not taken if `MOST` are to be seen already
    /// (see `Kind::most`), or if there is nowhere for it to land (see `Ground::landing`) clear of
    /// the others and of all else it is never over (which hardly ever is so): then there
    /// is none this flight. The cookies are no such others to a present: they
    /// make way for it. One that lies out of sight stays for
    /// it, unless there are `MOST` already: then the oldest of those out
    /// of sight gives way. `held` keeps it at that much of its fall, for
    /// a picture. Returns whether it was taken.
    pub fn let_go(
        &mut self,
        leaving: Leaving,
        wall: f64,
        ground: &Ground,
        pixel: u32,
        held: Option<f32>,
    ) -> bool {
        let leaving = Leaving {
            design: leaving.design % ALL,
            ..leaving
        };
        let kind = Kind::of(leaving.design);
        let places = self.places(ground, pixel);
        let in_the_way = self.in_the_way(&places);
        let own = self.gifts.iter().map(|gift| gift.kind().shares(kind));
        if own
            .zip(&in_the_way)
            .filter(|(own, seen)| *own && **seen)
            .count()
            >= kind.most()
        {
            return false;
        }
        let mut around = ground.clone();
        around.taken.extend(
            self.gifts
                .iter()
                .zip(&places)
                .filter(|(gift, _)| kind == Kind::Cookie || gift.kind() == kind)
                .filter_map(|(gift, place)| Some(keeps((*place)?, gift, pixel))),
        );
        let Some((home, share)) = around.landing(&leaving, pixel) else {
            return false;
        };
        // (Fewer than there may be are to be seen, so where there are as many
        // as that one of them is out of sight.)
        let (mut seen, mut stood) = (in_the_way, places);
        while self.among(kind) >= kind.most()
            && let Some(oldest) = self.oldest(kind, &seen)
        {
            self.gifts.remove(oldest);
            seen.remove(oldest);
            stood.remove(oldest);
        }
        let one = Gift {
            serial: 0,
            design: leaving.design,
            home,
            share,
            aside: None,
            stage: Stage::Falling {
                leaving,
                wall,
                held: held.map(|part| part.clamp(0.0, 1.0)),
            },
            looked: leaving.at,
            wiggle: wiggle::Wiggle::new(0, wall),
            hover: air::Hover::new(0),
            slides: None,
        };
        let at = self.take(one, wall);
        if kind == Kind::Present {
            stood.insert(at, None);
            self.make_way(ground, pixel, leaving.at, &stood);
        }
        true
    }

    /// A present has been let go: each cookie that is where it will come to
    /// rest, or was itself to come to rest there, moves over, to the nearest
    /// place that is clear of the presents, of the cookies there before it and
    /// of all that nothing comes to rest over (see `Ground::never`), and that
    /// covers nothing if there is one near. `stood` is where each was.
    fn make_way(
        &mut self,
        ground: &Ground,
        pixel: u32,
        now: Instant,
        stood: &[Option<(f32, f32)>],
    ) {
        let mut around = ground.clone();
        for index in 0..self.gifts.len() {
            let gift = &self.gifts[index];
            // (One that is being eaten stays, and is soon gone.)
            let (mut place, stays) = match gift.stage {
                Stage::Opening { at, up, .. } => (Some((at.0, at.1 + up)), true),
                _ => (gift.place(&around, pixel), gift.kind() == Kind::Present),
            };
            if let Some(was) = stood[index].filter(|_| !stays)
                && place != Some(was)
            {
                let (home, _) = gift.rests(ground);
                let aside = around
                    .moved_over(home, foot_of(gift.design, was, pixel), gift.design, pixel)
                    .zip(ground.room(gift.home));
                let gift = &mut self.gifts[index];
                if let Some(((home, share), room)) = aside {
                    gift.aside = Some(Aside { home, share, room });
                    place = gift.place(&around, pixel);
                }
                if let Some(place) = place {
                    gift.slide(now, was, place, pixel);
                }
            }
            if let Some(place) = place {
                around.taken.push(keeps(place, &self.gifts[index], pixel));
            }
        }
    }

    /// For tests: one lying there from now, so far along its edge (or the
    /// nearest place to that with room), in place of any of its kind there are.
    pub fn rest(&mut self, now: Instant, wall: f64, design: usize, home: Home, share: f32) {
        self.clear(Kind::of(design));
        self.lay(now, wall, design, home, share);
    }

    /// For tests: one more lying there from now, as `rest` puts one, beside
    /// those there are, if there is room for it there clear of them (the
    /// oldest gives way to it if `MOST` are there). Returns whether there
    /// was.
    pub fn rest_another(
        &mut self,
        now: Instant,
        wall: f64,
        (design, home, share): (usize, Home, f32),
        ground: &Ground,
        pixel: u32,
    ) -> bool {
        let before = self.gifts.clone();
        let kind = Kind::of(design);
        if self.among(kind) >= kind.most()
            && let Some(oldest) = (self.gifts.iter()).position(|gift| gift.kind().shares(kind))
        {
            self.gifts.remove(oldest);
        }
        let at = self.lay(now, wall, design, home, share);
        let placed = self.places(ground, pixel)[at];
        if placed.is_none() {
            self.gifts = before;
        }
        placed.is_some()
    }

    fn lay(&mut self, now: Instant, wall: f64, design: usize, home: Home, share: f32) -> usize {
        let one = Gift {
            serial: 0,
            design: design % ALL,
            home,
            share: share.clamp(0.0, 1.0),
            aside: None,
            stage: Stage::Resting { since: now, wall },
            looked: now,
            wiggle: wiggle::Wiggle::new(0, 0.0),
            hover: air::Hover::new(0),
            slides: None,
        };
        // (Put there by a test: its wiggles are the same each run.)
        self.take(one, 0.0)
    }

    /// For tests: have those of a kind lain there that much longer than they
    /// have.
    pub fn age(&mut self, kind: Kind, by: Duration) {
        for gift in self.gifts.iter_mut().filter(|gift| gift.kind() == kind) {
            if let Stage::Resting { wall, .. } = &mut gift.stage {
                *wall -= by.as_secs_f64();
            }
        }
    }

    /// Whether there is one of a design.
    pub fn has(&self, design: usize) -> bool {
        self.gifts.iter().any(|gift| gift.design == design)
    }

    /// Take all away but those of a design.
    pub fn clear_but(&mut self, design: usize) {
        self.gifts.retain(|gift| gift.design == design);
    }

    /// Take those of a kind away.
    pub fn clear(&mut self, kind: Kind) {
        self.gifts.retain(|gift| gift.kind() != kind);
    }

    /// How long the fall of the one of a kind last let go takes from leaving to
    /// lying still, while it is in the air and has somewhere to land.
    pub fn falls_for(
        &self,
        kind: Kind,
        ground: &Ground,
        pixel: u32,
        scale: f32,
    ) -> Option<Duration> {
        let places = self.places(ground, pixel);
        let mut own = self.gifts.iter().zip(places);
        let (gift, place) = own.rfind(|(gift, _)| gift.kind() == kind)?;
        let Stage::Falling { leaving, .. } = &gift.stage else {
            return None;
        };
        let way = gift.way(leaving, place?, pixel, scale);
        Some(Duration::from_secs_f32(way.takes()))
    }

    /// Let time pass. `grounded` is why the sleigh cannot fly now, if it
    /// cannot, and what keeps it down does for the presents too: out of
    /// season or with the snow off they are gone at once; while the window
    /// cannot be seen or is too small for them, nothing is asked for, and
    /// one that was in the air then is simply at rest afterwards. One is
    /// gone as well when the session whose window it was on is no more,
    /// and when its time is up, which goes by the clock on the wall
    /// (`wall`, in seconds since 1970) as well as by the app's own time.
    /// `pixel` is how large each of their pixels is, if the window has room
    /// for them. Each goes its own way: what is asked for is what the one
    /// that asks soonest asks.
    pub fn tend(
        &mut self,
        now: Instant,
        wall: f64,
        grounded: Option<Grounded>,
        ground: &Ground,
        pixel: Option<u32>,
        scale: f32,
    ) -> Next {
        if matches!(grounded, Some(Grounded::Season | Grounded::Off)) {
            self.gifts.clear();
            return Next::Nothing;
        }
        self.gifts.retain(|gift| !ground.gone(gift.home));
        let seen = pixel.filter(|_| grounded.is_none());
        let places = seen.map(|pixel| self.places(ground, pixel));
        // One pushed along its edge by one there before it is from then on
        // where it was pushed to, so that it does not jump back the moment
        // that one goes: while there is as much room as now (see `Aside`).
        if let Some((pixel, places)) = seen.zip(places.as_ref()) {
            for (gift, place) in self.gifts.iter_mut().zip(places).skip(1) {
                let Some(place) = *place else {
                    continue;
                };
                let alone = gift.place(ground, pixel);
                let Some(room) = ground.room(gift.home) else {
                    continue;
                };
                if !matches!(gift.stage, Stage::Resting { .. }) || alone == Some(place) {
                    continue;
                }
                let at = foot_of(gift.design, place, pixel);
                let (mut home, mut share) = (gift.home, gift.share);
                if let Some(ledge) = ground.ledge(home) {
                    share = Ground::share(ledge, Size::of(gift.design, pixel), at.0);
                } else if let Home::Air(..) = home {
                    home = ground.air(at, gift.design, pixel).unwrap_or(home);
                }
                gift.aside = Some(Aside { home, share, room });
            }
        }
        let (flakes, hangs) = (self.flakes, self.hangs);
        let began = *self.began.get_or_insert(now);
        let mut next = Next::Nothing;
        let mut kept = Vec::with_capacity(self.gifts.len());
        for (index, gift) in self.gifts.iter_mut().enumerate() {
            let place = seen.zip(places.as_ref().and_then(|places| places[index]));
            gift.wiggle.flakes = flakes;
            gift.wiggle.hangs = hangs;
            let (stays, mut wants) =
                gift.tend((now, wall), began, grounded.is_none(), place, scale);
            if place.is_none() || !gift.sliding(now) {
                gift.slides = None;
            } else {
                wants = Next::Flying;
            }
            kept.push(stays);
            next = match (next, wants) {
                (Next::Flying, _) | (_, Next::Flying) => Next::Flying,
                (Next::At(a), Next::At(b)) => Next::At(a.min(b)),
                (Next::Nothing, other) | (other, Next::Nothing) => other,
            };
        }
        let mut kept = kept.into_iter();
        self.gifts.retain(|_| kept.next().unwrap_or(true));
        next
    }

    /// For tests: what to draw of the oldest that has somewhere to be.
    #[cfg(test)]
    pub fn look(
        &self,
        now: Instant,
        wall: f64,
        ground: &Ground,
        pixel: Option<u32>,
        scale: f32,
    ) -> Option<Look> {
        let looks = self.looks(now, wall, ground, pixel, scale);
        looks.into_iter().next()
    }

    /// What to draw, oldest first, of those that have somewhere to be: one
    /// whose window is not up just now, or has no room on its edge, is
    /// not drawn.
    pub fn looks(
        &self,
        now: Instant,
        wall: f64,
        ground: &Ground,
        pixel: Option<u32>,
        scale: f32,
    ) -> Vec<Look> {
        let Some(pixel) = pixel else {
            return Vec::new();
        };
        let places = self.places(ground, pixel);
        self.gifts
            .iter()
            .zip(places)
            .filter_map(|(gift, place)| gift.look(now, wall, place, pixel, scale))
            .collect()
    }

    /// The one drawn as `look` was clicked: it opens there. Only one at
    /// rest does. `held` keeps it so far into its opening, for a picture.
    /// Returns whether it opened.
    pub fn open(&mut self, now: Instant, look: &Look, held: Option<Duration>) -> bool {
        let gift = self.gifts.iter_mut().find(|gift| gift.serial == look.of);
        match gift {
            Some(gift) if matches!(gift.stage, Stage::Resting { .. }) && !look.over => {
                gift.stage = Stage::Opening {
                    since: now,
                    at: (look.x, look.y),
                    up: if look.floats() {
                        gift.hover.up(look.pixel)
                    } else {
                        0.0
                    },
                    held,
                };
                true
            }
            _ => false,
        }
    }

    /// Whether there are any of a kind, where and what each is doing, in a line,
    /// for diagnostics. Places and sizes are in points: of each present as it
    /// is drawn, and the middle of that, which is where to click it. One
    /// is told of as it always was ("present: resting ..."); several, each
    /// so, after how many there are ("presents: 2: resting ...; falling
    /// ...").
    pub fn describe(
        &self,
        kind: Kind,
        (now, wall): (Instant, f64),
        grounded: Option<Grounded>,
        ground: &Ground,
        pixel: Option<u32>,
        scale: f32,
    ) -> String {
        let seen = pixel.filter(|_| grounded.is_none());
        let places = seen.map(|pixel| self.places(ground, pixel));
        let each: Vec<String> = self
            .gifts
            .iter()
            .enumerate()
            .filter(|(_, gift)| gift.kind() == kind)
            .map(|(index, gift)| {
                let place = places.as_ref().and_then(|places| places[index]);
                gift.describe(now, wall, grounded, ground, seen.zip(place), scale)
            })
            .collect();
        let name = kind.name();
        match each.len() {
            0 => format!("{name}: none"),
            1 => format!("{name}: {}", each[0]),
            count => format!("{name}s: {count}: {}", each.join("; ")),
        }
    }
}

/// The part of the window a present whose picture stands at `place` keeps
/// another from: all it is drawn in, and `APART` more either side; or all
/// the room one that floats has about it.
fn keeps(place: (f32, f32), gift: &Gift, pixel: u32) -> Block {
    let ((x, foot), size) = (
        foot_of(gift.design, place, pixel),
        Size::of(gift.design, pixel),
    );
    if let Home::Air(..) = gift.home {
        return air::Berth::of(gift.design, pixel).at((x, foot));
    }
    let reach = size.half + APART * pixel as f32;
    Block {
        from: (x - reach, foot - size.high),
        to: (x + reach, foot),
    }
}

impl Gift {
    fn kind(&self) -> Kind {
        Kind::of(self.design)
    }

    /// It is to stand somewhere else from now on: it goes over there from where
    /// it was drawn, or would have been by now on its way down.
    fn slide(&mut self, now: Instant, was: (f32, f32), is: (f32, f32), pixel: u32) {
        let on = |place| match &self.stage {
            // (How much of a point each pixel is only tells how fast it goes,
            // which is nearly the same to either.)
            Stage::Falling { leaving, .. } => {
                let scale = pixel as f32 / POINTS;
                let after = now.saturating_duration_since(leaving.at).as_secs_f32();
                self.way(leaving, place, pixel, scale).at(after).at
            }
            _ => place,
        };
        let ((x, y), (new_x, new_y)) = (on(was), on(is));
        let left = self.slid(now);
        self.slides = Some((now, (x - new_x + left.0, y - new_y + left.1)));
    }

    fn sliding(&self, now: Instant) -> bool {
        (self.slides).is_some_and(|(since, _)| now.saturating_duration_since(since) < SLIDES)
    }

    /// How far from its place it still is, moving over.
    fn slid(&self, now: Instant) -> (f32, f32) {
        let Some((since, (x, y))) = self.slides.filter(|_| self.sliding(now)) else {
            return (0.0, 0.0);
        };
        let part = now.saturating_duration_since(since).as_secs_f32() / SLIDES.as_secs_f32();
        let left = 1.0 - part * part * (3.0 - 2.0 * part);
        ((x * left).round(), (y * left).round())
    }

    /// What it rests on now, and how far along: where it was pushed to, while
    /// there is as much room there as there was then.
    fn rests(&self, ground: &Ground) -> (Home, f32) {
        match self.aside {
            Some(aside) if ground.room(self.home) == Some(aside.room) => (aside.home, aside.share),
            _ => (self.home, self.share),
        }
    }

    /// Where it stands with all that is in `ground` (see `Ground::place`).
    fn place(&self, ground: &Ground, pixel: u32) -> Option<(f32, f32)> {
        let (home, share) = self.rests(ground);
        ground.place(home, share, self.design, pixel)
    }

    /// Its way from the sleigh to where it stands, or is to: one that floats
    /// stops at the point of its round that it goes on from.
    fn way(&self, leaving: &Leaving, place: (f32, f32), pixel: u32, scale: f32) -> Way {
        let (x, foot) = foot_of(self.design, place, pixel);
        match self.home {
            Home::Air(..) => {
                let to = (x, foot - self.hover.up(pixel));
                Way::Drifts(air::Drift::new(leaving, to, pixel, scale))
            }
            home => Way::Falls(Path::new(leaving, (x, foot), home, pixel, scale)),
        }
    }

    /// Let its time pass to `now` by the app's time and by the clock on the
    /// wall, `place` being where it stands now and how large
    /// its pixels are, if it can be seen and has somewhere to be, and
    /// `seen` whether the window can be seen; `began` is when the clock did
    /// that those that hover keep to. Returns whether it is still
    /// there, and what it asks for (see `Present::tend`).
    fn tend(
        &mut self,
        (now, wall): (Instant, f64),
        began: Instant,
        seen: bool,
        place: Option<(u32, (f32, f32))>,
        scale: f32,
    ) -> (bool, Next) {
        let stalled = now.saturating_duration_since(self.looked) > STALL;
        self.looked = now;
        if let Stage::Falling {
            leaving,
            wall: left_wall,
            held,
        } = self.stage
        {
            let left = leaving.at;
            let after = now.saturating_duration_since(left);
            // (The app's time stands still while the Mac sleeps, and the
            // clock does not.)
            let slept = passed(left_wall, wall) > after + STALL;
            let landed = match place {
                _ if held.is_some() => None,
                // Not watched all the way down: it lies where it was
                // going, from when it left.
                _ if !seen || stalled || slept => Some(Duration::ZERO),
                Some((pixel, place)) => {
                    let way = self.way(&leaving, place, pixel, scale);
                    let takes = Duration::from_secs_f32(way.takes());
                    (after >= takes).then_some(takes)
                }
                None => (after >= LONGEST_FALL).then_some(LONGEST_FALL),
            };
            match landed {
                Some(took) => {
                    self.stage = Stage::Resting {
                        since: left + took,
                        wall: left_wall + took.as_secs_f64(),
                    }
                }
                None if held.is_some() || !seen => return (true, Next::Nothing),
                None => return (true, Next::Flying),
            }
        }
        let left = match self.stage {
            Stage::Resting { since, wall: then } => {
                STAYS.saturating_sub(lain(since, then, now, wall))
            }
            _ => STAYS,
        };
        match self.stage {
            Stage::Falling { .. } => (true, Next::Flying),
            Stage::Resting { .. } if left.is_zero() => (false, Next::Nothing),
            Stage::Resting { .. } if !seen => {
                self.wiggle.unseen();
                self.hover.unseen();
                (true, Next::Nothing)
            }
            Stage::Resting { .. } if left <= FADES => {
                self.wiggle.unseen();
                (true, Next::Flying)
            }
            // (Woken for its moves too, where it is to be seen.)
            Stage::Resting { .. } => {
                let fades = now + left - FADES;
                let mut wakes = fades;
                if place.is_none() || self.wiggle.hangs {
                    self.wiggle.unseen();
                    self.hover.unseen();
                } else {
                    if let Some(at) = self.wiggle.tend(now, fades) {
                        wakes = wakes.min(at);
                    }
                    if let Home::Air(..) = self.home {
                        let at = self.hover.tend(now, began, self.wiggle.typed);
                        // (Where the snow falls, with a step of the flakes'.)
                        if self.wiggle.flakes.is_none() {
                            wakes = wakes.min(at);
                        }
                    }
                }
                (true, Next::At(wakes))
            }
            Stage::Opening { held: Some(_), .. } if seen => (true, Next::Nothing),
            Stage::Opening { since, .. }
                if seen && now.saturating_duration_since(since) < opens(self.design) =>
            {
                (true, Next::Flying)
            }
            Stage::Opening { .. } => (false, Next::Nothing),
        }
    }

    /// What to draw of it, standing at `place` or on its way over there, if it
    /// has somewhere to be.
    fn look(
        &self,
        now: Instant,
        wall: f64,
        place: Option<(f32, f32)>,
        pixel: u32,
        scale: f32,
    ) -> Option<Look> {
        let mut look = self.look_there(now, wall, place, pixel, scale)?;
        let (x, y) = self.slid(now);
        (look.x, look.y) = (look.x + x, look.y + y);
        if let Some(shadow) = &mut look.shadow {
            shadow.at = (shadow.at.0 + x, shadow.at.1 + y);
        }
        Some(look)
    }

    fn look_there(
        &self,
        now: Instant,
        wall: f64,
        place: Option<(f32, f32)>,
        pixel: u32,
        scale: f32,
    ) -> Option<Look> {
        let look = |(x, y): (f32, f32), shown: Shown, opacity: f32, over: bool| Look {
            x,
            y,
            pixel,
            grown: 1.0,
            design: self.design,
            shown,
            opacity,
            over,
            of: self.serial,
            home: self.home,
            pose: Pose::BARE,
            shadow: None,
        };
        let floats = matches!(self.home, Home::Air(..));
        let shadow = |home: (f32, f32), above: f32| Shadow::under(home, above, self.design, pixel);
        match self.stage {
            Stage::Falling { leaving, held, .. } => {
                let place = place?;
                let way = self.way(&leaving, place, pixel, scale);
                let after = match held {
                    Some(part) => part * way.takes(),
                    None => now.saturating_duration_since(leaving.at).as_secs_f32(),
                };
                let On {
                    at: (x, foot),
                    grown,
                    lean,
                    sinks,
                } = way.at(after);
                let home = foot_of(self.design, place, pixel);
                let shadow = shadow(home, home.1 - foot).filter(|_| sinks);
                let mut look = Look {
                    grown,
                    pose: Pose::BARE.falling(floats, floats && grown >= 1.0, lean),
                    shadow,
                    ..look((0.0, 0.0), Shown::Whole, 1.0, true)
                };
                let (wide, high) = look.size();
                (look.x, look.y) = ((x - wide / 2.0).round(), (foot - high).round());
                Some(look)
            }
            Stage::Resting { since, wall: then } => {
                let left = STAYS.saturating_sub(lain(since, then, now, wall));
                let opacity = (left.as_secs_f32() / FADES.as_secs_f32()).clamp(0.0, 1.0);
                let (x, y) = place?;
                let up = if floats { self.hover.up(pixel) } else { 0.0 };
                let pose = self.wiggle.pose(now);
                Some(Look {
                    pose: Pose { floats, ..pose },
                    shadow: shadow(foot_of(self.design, (x, y), pixel), up).filter(|_| floats),
                    ..look((x, y - up), Shown::Whole, opacity, false)
                })
            }
            // (What opens it draws it.)
            Stage::Opening { .. } => None,
        }
    }

    /// Where it is and what it is doing, for `Present::describe`: `place`
    /// is where it stands and how large its pixels are, if it can be seen
    /// and has somewhere to be.
    fn describe(
        &self,
        now: Instant,
        wall: f64,
        grounded: Option<Grounded>,
        ground: &Ground,
        place: Option<(u32, (f32, f32))>,
        scale: f32,
    ) -> String {
        let floats = matches!(self.home, Home::Air(..));
        let doing = match self.stage {
            Stage::Falling { .. } if floats => "drifting",
            Stage::Resting { .. } if floats => "floating",
            Stage::Falling { .. } => "falling",
            Stage::Resting { .. } => "resting",
            Stage::Opening { .. } if self.kind() == Kind::Cookie => "eaten",
            Stage::Opening { .. } => "opening",
        };
        let which = match cookie_of(self.design) {
            Some(cookie) => cookie::step_name(cookie),
            None => format!("design={}", self.design + 1),
        };
        let on = match self.rests(ground).0 {
            Home::Window(session) => format!("session {session}"),
            Home::Floor => "the bottom".to_owned(),
            Home::Air(across, down) => {
                let share = |of: u16| f32::from(of) / f32::from(u16::MAX);
                format!("the air ({:.2},{:.2})", share(across), share(down))
            }
            Home::Put(..) => "nothing".to_owned(),
        };
        let mut line = format!("{doing} {which} on={on}");
        let look = place.and_then(|(pixel, at)| self.look(now, wall, Some(at), pixel, scale));
        match look {
            Some(look) => {
                let Block { from, to } = look.bounds();
                line.push_str(&format!(
                    " at={:.0},{:.0} size={:.0}x{:.0} middle={:.0},{:.0}",
                    from.0 / scale,
                    from.1 / scale,
                    (to.0 - from.0) / scale,
                    (to.1 - from.1) / scale,
                    (from.0 + to.0) / 2.0 / scale,
                    (from.1 + to.1) / 2.0 / scale,
                ));
            }
            None if matches!(self.stage, Stage::Opening { .. }) => {}
            None if grounded.is_some() => {
                let why = grounded.map_or("", Grounded::why);
                line.push_str(&format!(" out of sight: {why}"));
            }
            None if !floats && ground.ledge(self.home).is_none() => {
                line.push_str(" out of sight: its window is not up");
            }
            None => line.push_str(" out of sight: no room for it there"),
        }
        match self.stage {
            Stage::Falling {
                held: Some(part), ..
            } => {
                line.push_str(&format!(" fall={part:.2} (held)"));
            }
            Stage::Falling { leaving, .. } => {
                let after = now.saturating_duration_since(leaving.at).as_secs_f32();
                line.push_str(&format!(" falling for {after:.1}s"));
            }
            Stage::Resting { since, wall: then } => {
                let left = STAYS.saturating_sub(lain(since, then, now, wall));
                if look.is_some() {
                    line.push_str(&self.wiggle.describe(now));
                }
                line.push_str(&format!(" goes in {:.0}s", left.as_secs_f32()));
            }
            Stage::Opening { held: Some(_), .. } => line.push_str(" (held)"),
            Stage::Opening { since, .. } => {
                let after = now.saturating_duration_since(since).as_secs_f32();
                line.push_str(&format!(" for {after:.1}s"));
            }
        }
        line
    }
}

#[cfg(test)]
mod with_cookies;

#[cfg(test)]
mod tests {
    use super::super::{CROSSING, SEED, Santa, Wall, Way};
    use super::*;

    /// A window of 1300 by 800 points at two pixels to a point, where a
    /// present's pixels are four of the screen's, and the sleigh's six.
    const WINDOW: (u32, u32) = (2600, 1600);
    const PIXEL: u32 = 4;
    const SLEIGH: u32 = 6;
    /// An hour of the clock, some time in 2027.
    const HOUR: i64 = 1_800_000_000;

    fn block(from: (f32, f32), to: (f32, f32)) -> Block {
        Block { from, to }
    }

    /// What the clock on the wall says at a moment of the app's time, in
    /// these tests: the two go on together, unless a test has them part.
    fn clock(now: Instant) -> f64 {
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        let start = *START.get_or_init(Instant::now);
        let after = now.saturating_duration_since(start).as_secs_f64();
        let before = start.saturating_duration_since(now).as_secs_f64();
        HOUR as f64 + after - before
    }

    /// The window as it is with one session up: the stack's column at the
    /// left with its button, and one session's window with its title at the
    /// left above it, tags at the right, and under it one tag, all of which
    /// may be lain over; and the window's own buttons and the line being
    /// typed at in the session, which may not.
    fn one_window() -> Ground {
        Ground {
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
            written: vec![block((419.0, 137.0), (2541.0, 1517.0))],
            words: Vec::new(),
            view: (WINDOW.0 as f32, WINDOW.1 as f32),
            lain_on: vec![
                // Its title: two words of it.
                block((410.0, 74.0), (500.0, 104.0)),
                block((516.0, 74.0), (620.0, 104.0)),
                // The tags above the window.
                block((1900.0, 74.0), (2090.0, 104.0)),
                block((2102.0, 74.0), (2300.0, 104.0)),
                block((2312.0, 74.0), (2510.0, 104.0)),
                // The stack: its previews, and the button under them.
                block((64.0, 180.0), (380.0, 400.0)),
                block((64.0, 1480.0), (380.0, 1548.0)),
                UNDER,
            ],
            taken: vec![block((0.0, 0.0), (144.0, 56.0))],
            passing: vec![block((400.0, 1423.0), (2560.0, 1451.0))],
            sessions: vec![1],
            sinks: 19.0,
            written_to: 1517.0,
        }
    }

    /// The tag under the window in `one_window`.
    const UNDER: Block = Block {
        from: (412.0, 1550.0),
        to: (602.0, 1580.0),
    };

    /// A title that fills the strip above that window from end to end.
    const LONG_TITLE: Block = Block {
        from: (410.0, 74.0),
        to: (2560.0, 104.0),
    };

    /// The same with no session at all.
    fn no_window() -> Ground {
        let mut ground = one_window();
        ground.ledges.remove(0);
        ground.passing.clear();
        ground.written.clear();
        ground.lain_on = vec![block((64.0, 140.0), (380.0, 208.0))];
        ground.sessions.clear();
        ground
    }

    /// Where a present of that design comes to rest that leaves the sleigh
    /// with the middle of its foot at `from`: what on, and where the middle
    /// of its foot is then.
    fn comes_down_as(design: usize, ground: &Ground, from: f32) -> Option<(Home, (f32, f32))> {
        let leaving = Leaving {
            design,
            from: (from, 700.0),
            sleigh: SLEIGH,
            at: Instant::now(),
            sure: false,
            aim: Aim::LANDS,
            baked: None,
        };
        let (home, share) = ground.landing(&leaving, PIXEL)?;
        let place = ground.place(home, share, design, PIXEL)?;
        Some((home, stands_at(place, PIXEL)))
    }

    /// The same of the first, which is 88 across and 80 high.
    fn comes_down(ground: &Ground, from: f32) -> Option<(Home, (f32, f32))> {
        comes_down_as(0, ground, from)
    }

    /// The middle of the foot of a present as it is drawn.
    fn foot(look: &Look) -> (f32, f32) {
        let (wide, high) = look.size();
        (look.x + wide / 2.0, look.y + high)
    }

    /// The part of the window a present of that design takes up with the
    /// middle of its foot there.
    fn stands_in(design: usize, (x, foot): (f32, f32)) -> Block {
        let size = Size::of(design, PIXEL);
        block((x - size.half, foot - size.high), (x + size.half, foot))
    }

    fn meet(a: &Block, b: &Block) -> bool {
        a.from.0 < b.to.0 && b.from.0 < a.to.0 && a.from.1 < b.to.1 && b.from.1 < a.to.1
    }

    /// A present let go by a sleigh with its corner there.
    fn leaving(sleigh: (f32, f32), design: usize, at: Instant) -> Leaving {
        Leaving::off(sleigh, SLEIGH, design, at)
    }

    /// One let go in the middle of a flight, over the window.
    fn let_go(present: &mut Present, ground: &Ground, design: usize, at: Instant) -> bool {
        let_go_over(present, ground, 900.0, design, at)
    }

    /// One let go by a sleigh whose left side is so far across the window:
    /// flights let go at one place or another over its middle half.
    fn let_go_over(
        present: &mut Present,
        ground: &Ground,
        sleigh: f32,
        design: usize,
        at: Instant,
    ) -> bool {
        let leaving = leaving((sleigh, 640.0), design, at);
        present.let_go(leaving, clock(at), ground, PIXEL, None)
    }

    fn secs(secs: f64) -> Duration {
        Duration::from_secs_f64(secs)
    }

    /// Every flight of so many hours from `HOUR` on, in the order they
    /// are flown.
    fn flights(hours: i64) -> impl Iterator<Item = Flight> {
        (0..hours).flat_map(|count| {
            let hour = HOUR + count * 3600;
            let two = Moments::of(SEED, hour).second.is_some();
            (0..1 + usize::from(two)).map(move |which| (hour, which))
        })
    }

    #[test]
    fn about_one_flight_in_two_lets_what_it_has_go_and_always_the_same_ones() {
        let (mut all, mut goes, mut with) = (0, 0, 0);
        let mut alongs = Vec::new();
        for (hour, which) in flights(20_000) {
            all += 1;
            goes += usize::from(by_itself(SEED, (hour, which)));
            let drop = Drop::of(SEED, hour, which);
            // The same whenever it is asked for.
            assert_eq!(drop, Drop::of(SEED, hour, which));
            let Some(drop) = drop else { continue };
            with += 1;
            // Let go in the middle part of the crossing, and one of the
            // presents there are.
            assert!((LETS_GO.0..=LETS_GO.1).contains(&drop.along), "{drop:?}");
            assert!(drop.design < DESIGNS);
            assert_eq!(drop, Drop::sure(SEED, hour, which));
            alongs.push(drop.along);
        }
        assert!(
            (0.49..=0.51).contains(&(goes as f64 / f64::from(all))),
            "{goes}"
        );
        // (The others have a cookie: see `cookie::instead`.)
        let share = f64::from(with) / goes as f64;
        assert!((0.63..=0.655).contains(&share), "{share}");
        // Anywhere in that part: as often in its first half as its last.
        let middle = (LETS_GO.0 + LETS_GO.1) / 2.0;
        let early = alongs.iter().filter(|along| **along < middle).count() as f64;
        let early = early / alongs.len() as f64;
        assert!((0.47..=0.53).contains(&early), "{early}");
        // The two flights of an hour are settled apart, and another seed
        // has other flights with presents.
        let differ = |a: &dyn Fn(i64) -> bool, b: &dyn Fn(i64) -> bool| {
            let hours = (0..2000).map(|count| HOUR + count * 3600);
            hours.filter(|hour| a(*hour) != b(*hour)).count()
        };
        let first = |hour| Drop::of(SEED, hour, 0).is_some();
        let second = |hour| Drop::of(SEED, hour, 1).is_some();
        let other = |hour| Drop::of(SEED + 1, hour, 0).is_some();
        assert!(differ(&first, &second) > 600 && differ(&first, &other) > 600);
        // While the pile is over the middle of the window: the present
        // leaves somewhere in the middle half or so of its width.
        let way = Way::of(SEED, HOUR, 0);
        for along in [LETS_GO.0, LETS_GO.1] {
            let sleigh = way.place(along, WINDOW, SLEIGH);
            let from = leaving(sleigh, 0, Instant::now()).from.0 / WINDOW.0 as f32;
            assert!((0.15..=0.8).contains(&from), "{along}: {from}");
        }
    }

    #[test]
    fn the_six_come_as_often_as_each_other_and_no_two_flights_running_let_the_same_one_go() {
        let mut counts = [0usize; DESIGNS];
        let mut last = None;
        let (mut changed, mut all) = (0, 0);
        for flight in flights(40_000) {
            let Some(drop) = Drop::of(SEED, flight.0, flight.1) else {
                continue;
            };
            assert_ne!(Some(drop.design), last, "twice running at {flight:?}");
            last = Some(drop.design);
            counts[drop.design] += 1;
            all += 1;
            changed += usize::from(drop.design != first_choice(SEED, flight));
        }
        // Some seventeen thousand presents: each of the six a sixth of them,
        // near enough.
        assert!(all > 16_500, "{all}");
        for (design, count) in counts.iter().enumerate() {
            let share = *count as f64 * DESIGNS as f64 / all as f64;
            assert!((0.94..=1.06).contains(&share), "design {design}: {share}");
        }
        // Most are the one chance gave them: about one in seven had the
        // same as the one before, and was given another.
        let changed = changed as f64 / all as f64;
        assert!((0.11..=0.17).contains(&changed), "{changed}");
        // The flights either side of one are the ones flown before and
        // after it.
        let flown: Vec<Flight> = flights(200).collect();
        for pair in flown.windows(2) {
            assert_eq!(after(SEED, pair[0]), pair[1]);
            assert_eq!(before(SEED, pair[1]), pair[0]);
        }
    }

    /// The present as it is drawn at a moment, and what it asks for when
    /// its time is let pass to then, in a window that can be seen.
    fn seen(present: &Present, ground: &Ground, at: Instant) -> Option<Look> {
        present.look(at, clock(at), ground, Some(PIXEL), 2.0)
    }

    fn tended(present: &mut Present, ground: &Ground, at: Instant) -> Next {
        present.tend(at, clock(at), None, ground, Some(PIXEL), 2.0)
    }

    /// Whether a present standing there is over anything it is never over,
    /// by more than is let be.
    fn over(ground: &Ground, design: usize, stands: (f32, f32)) -> bool {
        let mut stands = stands_in(design, stands);
        stands.from.1 += LETS_BE * PIXEL as f32;
        let mut never = ground.taken.iter().chain(&ground.passing);
        never.any(|taken| meet(taken, &stands))
    }

    /// Where the foot of one is on the window's edge, and at the bottom.
    const TOP: f32 = 118.0;
    const BOTTOM: f32 = 1600.0;

    #[test]
    fn onto_a_window_it_is_tossed_from_the_pile_in_an_arc_and_grows_to_its_size_as_it_comes() {
        let now = Instant::now();
        let ground = one_window();
        // The sleigh is half way up the window, as it is in mid-flight:
        // far below the top of the session's window.
        let sleigh = (900.0, 640.0);
        let left = leaving(sleigh, 0, now);
        assert_eq!(left.from, (900.0 + 20.0 * 6.0, 640.0 + 17.0 * 6.0));
        let mut present = Present::default();
        assert!(present.let_go(left, clock(now), &ground, PIXEL, None));
        // It starts where the pile is, over everything, and as large as
        // those on the pile are: eight of the sleigh's pixels high.
        let look = |present: &Present, after: f64| seen(present, &ground, now + secs(after));
        let start = look(&present, 0.0).unwrap();
        let off = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs().max((a.1 - b.1).abs());
        assert!(off(foot(&start), left.from) <= 1.0, "{start:?}");
        assert!(start.over && start.shown == Shown::Whole && start.opacity == 1.0);
        assert_eq!((start.design, start.pixel), (0, PIXEL));
        let high = |look: &Look| look.bounds().to.1 - look.bounds().from.1;
        assert!((high(&start) - 48.0).abs() < 0.1, "{start:?}");
        // Where it comes to rest: on the window's top edge, carried on
        // the way the sleigh was going, and at its own size, forty points.
        let takes = present
            .falls_for(Kind::Present, &ground, PIXEL, 2.0)
            .unwrap();
        let takes = takes.as_secs_f64();
        assert!((1.0..=2.5).contains(&takes), "{takes}");
        let end = look(&present, takes).unwrap();
        assert_eq!(foot(&end), (left.from.0 + CARRY * 6.0, TOP));
        assert_eq!((end.grown, high(&end)), (1.0, 80.0));
        // On the way it is on whole pixels, goes steadily the sleigh's
        // way, only ever grows, and evenly; it rises to a little above
        // where it will lie, all of it in the window, and then only falls
        // until it lands.
        let mut was = start;
        let mut highest = f32::MAX;
        let mut falling = false;
        let steps = (takes * 120.0) as usize;
        let landed = takes - f64::from(HOPS[0].1 + HOPS[1].1);
        for step in 1..=steps {
            let after = takes * step as f64 / steps as f64;
            let now = look(&present, after).unwrap();
            assert_eq!((now.x.fract(), now.y.fract()), (0.0, 0.0));
            let (is, before) = (foot(&now), foot(&was));
            assert!(is.0 >= before.0 - 1.0 && is.0 - before.0 <= 3.0);
            assert!((0.0..0.01).contains(&(now.grown - was.grown)), "{now:?}");
            assert!(now.over && now.bounds().from.1 >= 0.0, "{now:?}");
            if after < landed {
                falling |= is.1 > before.1 + 1.0;
                assert!(!falling || is.1 >= before.1 - 1.0, "up again at {after}");
                assert!((is.1 - before.1).abs() <= 13.0, "{was:?} {now:?}");
            } else {
                // The hops it settles with: never below the edge, and
                // no higher than four of its pixels.
                assert!((TOP - 16.0..=TOP).contains(&is.1), "{now:?}");
                assert_eq!((is.0, now.grown), (foot(&end).0, 1.0));
            }
            highest = highest.min(is.1);
            was = now;
        }
        assert!(falling);
        assert!((highest - (TOP - RISE * 4.0)).abs() <= 1.0, "{highest}");
        // It hops when it lands: off the edge a moment after, and back.
        let hop = look(&present, landed + f64::from(HOPS[0].1) / 2.0).unwrap();
        assert_eq!(foot(&hop).1, TOP - 16.0);
        // Kept part of the way for a picture, it stays there.
        let mut held = Present::default();
        assert!(held.let_go(left, clock(now), &ground, PIXEL, Some(0.5)));
        let at = |held: &Present, after: f64| seen(held, &ground, now + secs(after));
        assert_eq!(at(&held, 0.0), at(&held, 60.0));
        let half_way = look(&present, takes / 2.0).map(|look| look.y);
        assert_eq!(at(&held, 0.0).map(|look| look.y), half_way);
        let next = tended(&mut held, &ground, now + secs(60.0));
        assert_eq!(next, Next::Nothing);
        assert_eq!(at(&held, 0.0), at(&held, 60.0));
        // A small window's sleigh is small, and what lies on its pile: it
        // leaves so much the smaller, and is as large as any where it lands.
        let small = Leaving::off(sleigh, 3, 0, now);
        assert!((small.small(PIXEL) - 0.3).abs() < 1e-6);
    }

    #[test]
    fn where_it_would_lie_across_a_title_it_is_not_tossed_but_drops_to_the_bottom() {
        let now = Instant::now();
        let left = leaving((900.0, 640.0), 0, now);
        // Two windows like that: one with no session at all, and one
        // whose session has a title that fills the strip above it.
        let mut full = one_window();
        full.lain_on.push(LONG_TITLE);
        for ground in [no_window(), full] {
            let mut present = Present::default();
            assert!(present.let_go(left, clock(now), &ground, PIXEL, None));
            let takes = present
                .falls_for(Kind::Present, &ground, PIXEL, 2.0)
                .unwrap();
            let takes = takes.as_secs_f64();
            assert!((1.0..=2.5).contains(&takes), "{takes}");
            let look = |after: f64| seen(&present, &ground, now + secs(after)).unwrap();
            // It ends at the bottom, under where a plain toss would have
            // brought it: the little way on that the sleigh's own going
            // gives it.
            let (start, end) = (look(0.0), look(takes));
            assert_eq!(foot(&end), (left.from.0 + CARRY * 6.0, BOTTOM));
            // On the way it never goes up: it only falls, steadily on, on
            // whole pixels, over everything; and then it hops.
            let landed = takes - f64::from(HOPS[0].1 + HOPS[1].1);
            let steps = (takes * 120.0) as usize;
            let mut was = start;
            for step in 1..=steps {
                let after = takes * step as f64 / steps as f64;
                let now = look(after);
                assert_eq!((now.x.fract(), now.y.fract()), (0.0, 0.0));
                let (is, before) = (foot(&now), foot(&was));
                assert!(is.0 >= before.0 - 1.0 && is.0 - before.0 <= 3.0);
                assert!(now.over);
                if after < landed {
                    assert!(is.1 >= before.1 - 1.0, "up at {after}: {was:?} {now:?}");
                } else {
                    assert!((BOTTOM - 16.0..=BOTTOM).contains(&is.1), "{now:?}");
                }
                was = now;
            }
            let hop = look(landed + f64::from(HOPS[0].1) / 2.0);
            assert_eq!(foot(&hop).1, BOTTOM - 16.0);
            // Then it lies there, in the window, for its thirty-two minutes.
            let next = tended(&mut present, &ground, now + secs(takes + 0.01));
            assert!(matches!(next, Next::At(_)), "{next:?}");
            let rest = seen(&present, &ground, now + secs(takes + 0.01)).unwrap();
            assert!(!rest.over);
            assert_eq!(foot(&rest), foot(&end));
        }
    }

    #[test]
    fn it_lands_ahead_within_reach_where_it_covers_least() {
        let ground = one_window();
        // (Its foot has its middle 120 on from where it left, after a plain
        // toss, and it reaches for a better place up to 360 beyond that.)
        // The edge is clear ahead: where a plain toss brings it.
        let down = |from: f32| comes_down(&ground, from);
        assert_eq!(down(1224.0), Some((Home::Window(1), (1344.0, TOP))));
        // The title is where a plain toss would bring it: on to the end
        // of the title, which is within reach.
        assert_eq!(down(424.0), Some((Home::Window(1), (664.0, TOP))));
        // The tags are, and there is room short of them, ahead of where it
        // left: a shorter toss.
        assert_eq!(down(1764.0), Some((Home::Window(1), (1856.0, TOP))));
        // The same room is behind where it leaves: it never goes back for
        // it, however near. It lies over one end of a tag, as far off it
        // as it can without going back; and where that is most of the tag,
        // it drops.
        let (home, stands) = down(1870.0).unwrap();
        assert_eq!((home, stands), (Home::Window(1), (1870.0, TOP)));
        assert!(meet(&ground.lain_on[2], &stands_in(0, stands)));
        assert_eq!(down(1980.0).map(|(home, _)| home), Some(Home::Floor));
        // Wherever the sleigh lets go, then: never behind where it left
        // nor further on than a toss reaches, on a whole pixel, all of it
        // between the ends of its edge, and never over what it must not
        // be; and of all such places, on the window and at the bottom, none
        // costs less (what it covers, and a little for how far off a plain
        // toss it is, and for the bottom).
        let (mut tossed, mut dropped, mut covering) = (0, 0, 0);
        let mut places = std::collections::HashSet::new();
        for design in [0, 1, 2] {
            let size = Size::of(design, PIXEL);
            for from in (0..2440).step_by(13) {
                let from = from as f32;
                let (home, stands) = comes_down_as(design, &ground, from).unwrap();
                assert!((from..=from + 480.0).contains(&stands.0), "{from}");
                assert_eq!((stands.0.fract(), stands.1.fract()), (0.0, 0.0));
                assert!(!over(&ground, design, stands), "{from}: {stands:?}");
                let cost = |ledge: &Ledge, x: f32| {
                    let covers = ground.covers(x, ledge.y, size);
                    let off = (x - from - 120.0).abs() / 360.0;
                    let bottom = f32::from(u8::from(ledge.home == Home::Floor));
                    covers + COST_OF_REACHING * off + COST_OF_THE_BOTTOM * bottom
                };
                let mine = ground.ledge(home).unwrap();
                assert_eq!(stands.1, mine.y);
                let paid = cost(mine, stands.0);
                for ledge in &ground.ledges {
                    for on in 0..=480 {
                        let x = from + on as f32;
                        let inside = x - size.half >= ledge.from && x + size.half <= ledge.to;
                        if inside && !over(&ground, design, (x, ledge.y)) {
                            assert!(cost(ledge, x) >= paid - 0.01, "{from}: {x} {ledge:?}");
                        }
                    }
                }
                match home {
                    Home::Floor => dropped += 1,
                    _ => tossed += 1,
                }
                covering += usize::from(ground.covers(stands.0, mine.y, size) > 0.0);
                places.insert(stands.0 as i32);
            }
        }
        assert!(tossed > 200 && dropped > 50, "{tossed} {dropped}");
        // Some lie over a part of a title or a tag, and most over nothing.
        assert!((10..200).contains(&covering), "{covering}");
        // Where it comes to rest follows from where the sleigh was: not
        // the same few places again and again.
        assert!(places.len() > 150, "{}", places.len());
        // Of two windows side by side: the one a plain toss brings it to,
        // its end if the toss would carry it just past that, and the
        // next window on if the first is behind it.
        let mut two = one_window();
        two.ledges[0].to = 1380.0;
        two.ledges.insert(
            1,
            Ledge {
                home: Home::Window(2),
                y: 118.0,
                from: 1450.0,
                to: 2540.0,
            },
        );
        two.sessions.push(2);
        let down = |from: f32| comes_down(&two, from);
        assert_eq!(down(1024.0), Some((Home::Window(1), (1144.0, TOP))));
        assert_eq!(down(1234.0), Some((Home::Window(1), (1336.0, TOP))));
        assert_eq!(down(1340.0), Some((Home::Window(2), (1494.0, TOP))));
        // Past the end of the bottom edge (the app's window has round
        // corners) there is nowhere, and it is not brought back; nor is
        // there anywhere for one that leaves from no place at all.
        assert_eq!(comes_down(&no_window(), 2540.0), None);
        assert_eq!(down(f32::NAN), None);
        assert_eq!(down(f32::INFINITY), None);
    }

    #[test]
    fn there_are_things_it_is_never_over_and_it_goes_as_far_as_it_must_for_a_place() {
        // Things that it is never over anywhere at all above the window
        // and at the bottom, among others that it may be: wherever it
        // leaves from, where it comes to rest is clear of the first, and
        // ahead.
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut chance = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 40) as f32 / (1u64 << 24) as f32
        };
        let (mut tossed, mut dropped, mut far, mut nowhere) = (0, 0, 0, 0);
        for _ in 0..1500 {
            let mut ground = one_window();
            for many in [3, 6] {
                let shut = many == 3;
                for _ in 0..many {
                    let (x, wide) = (400.0 + 2100.0 * chance(), 20.0 + 600.0 * chance());
                    let above = block((x, 70.0), (x + wide, 110.0));
                    let (x, wide) = (2500.0 * chance(), 20.0 + 700.0 * chance());
                    let below = block((x, 1550.0), (x + wide, 1590.0));
                    let of = if shut {
                        &mut ground.taken
                    } else {
                        &mut ground.lain_on
                    };
                    of.extend([above, below]);
                }
            }
            let design = (chance() * 6.0) as usize % DESIGNS;
            let from = 2400.0 * chance();
            let size = Size::of(design, PIXEL);
            let open = |ledge: &Ledge, to: f32| {
                let (from, to) = (from.ceil() as i32, to.floor() as i32);
                (from..=to).map(|x| x as f32).any(|x| {
                    x - size.half >= ledge.from
                        && x + size.half <= ledge.to
                        && !over(&ground, design, (x, ledge.y))
                })
            };
            match comes_down_as(design, &ground, from) {
                Some((home, stands)) => {
                    assert!(!over(&ground, design, stands), "{stands:?}");
                    assert!(stands.0 >= from - 0.5);
                    // Further on than a toss reaches only where there is no
                    // place at all within that, on the window or at the
                    // bottom.
                    if stands.0 > from + 480.5 {
                        far += 1;
                        let within = ground.ledges.iter().any(|ledge| open(ledge, from + 480.0));
                        assert!(!within, "{from}: {stands:?}");
                    }
                    match home {
                        Home::Floor => dropped += 1,
                        _ => tossed += 1,
                    }
                }
                // Nowhere only where there is no place ahead at all.
                None => {
                    nowhere += 1;
                    assert!(!ground.ledges.iter().any(|ledge| open(ledge, 2600.0)));
                }
            }
        }
        assert!(
            tossed > 300 && dropped > 200 && far > 10 && nowhere > 5,
            "{tossed} {dropped} {far} {nowhere}"
        );
        // Then no present is let go at all.
        let mut shut = one_window();
        let wall = |y: f32| block((0.0, y), (2600.0, y + 20.0));
        shut.taken.extend([wall(80.0), wall(1560.0)]);
        let mut present = Present::default();
        assert!(!let_go(&mut present, &shut, 0, Instant::now()));
        assert!(!present.lies());
    }

    #[test]
    fn it_may_lie_over_a_title_a_tag_or_a_button_and_is_not_moved_for_one() {
        // A window's strip and the bottom, both full from end to end of what
        // may be lain over: it lies over that, right where it comes down.
        let mut ground = one_window();
        ground.lain_on.push(LONG_TITLE);
        ground.lain_on.push(block((0.0, 1500.0), (2600.0, 1600.0)));
        let (home, stands) = comes_down(&ground, 1000.0).unwrap();
        assert_eq!((home, stands), (Home::Window(1), (1120.0, TOP)));
        assert!(meet(&LONG_TITLE, &stands_in(0, stands)));
        // Something short in the way is lain over in part, rather than that
        // it covers more: of two tags with a gap between them too narrow for
        // it, both its ends are over one.
        let mut ground = one_window();
        ground.lain_on.push(block((700.0, 74.0), (1000.0, 104.0)));
        ground.lain_on.push(block((1070.0, 74.0), (1900.0, 104.0)));
        let (home, (x, _)) = comes_down(&ground, 900.0).unwrap();
        assert_eq!(home, Home::Window(1));
        assert!(x - 44.0 <= 1000.0 && x + 44.0 >= 1070.0, "{x}");
        // One at rest is placed again on every frame, and stays where it
        // is whatever comes to be there that it may lie over: a title that
        // grows, a tag, a button.
        let now = Instant::now();
        let mut present = Present::default();
        present.rest(now, clock(now), 0, Home::Window(1), 0.5);
        let was = seen(&present, &one_window(), now).unwrap();
        ground.lain_on.push(LONG_TITLE);
        assert_eq!(seen(&present, &ground, now), Some(was));
        present.rest(now, clock(now), 0, Home::Floor, 0.2);
        let was = seen(&present, &one_window(), now).unwrap();
        assert!(meet(&UNDER, &was.bounds()));
        assert_eq!(seen(&present, &ground, now), Some(was));
    }

    #[test]
    fn where_there_is_little_room_above_a_window_it_stands_a_little_lower_and_all_in_sight() {
        // With no title bar a window's edge is nearer the top than a
        // present is high: its foot is as much below the edge as it takes
        // to have its bow in sight, on the window's empty border.
        for (y, foot) in [
            (118.0, Some(118.0)),
            (80.0, Some(80.0)),
            (70.0, Some(80.0)),
            (61.0, Some(80.0)),
            // No further than that: there would be writing under it.
            (60.0, None),
        ] {
            let mut ground = one_window();
            ground.ledges[0].y = y;
            let place = ground.place(Home::Window(1), 0.5, 0, PIXEL);
            let stands = place.map(|place| stands_at(place, PIXEL).1);
            assert_eq!(stands, foot, "{y}");
            // Then it is not for that window, and drops.
            let home = comes_down(&ground, 1224.0).map(|(home, _)| home);
            assert_eq!(home == Some(Home::Window(1)), foot.is_some(), "{y}");
            assert!(home.is_some());
        }
    }

    #[test]
    fn one_at_rest_stays_where_it_is_whatever_comes_to_be_under_it() {
        let now = Instant::now();
        let ground = one_window();
        for home in [Home::Window(1), Home::Floor] {
            let mut present = Present::default();
            present.rest(now, clock(now), 0, home, 0.4);
            present.lay(now, clock(now), 2, home, 0.5);
            tended(&mut present, &ground, now);
            let looks = |present: &Present, ground: &Ground| {
                present.looks(now, clock(now), ground, Some(PIXEL), 2.0)
            };
            let lay = looks(&present, &ground);
            assert_eq!(lay.len(), 2);
            // A question all over the window and past its edges, the line
            // typed at just there, what a dictation has heard: they lie over
            // it, and are not moved.
            for (top, foot) in [(0.0, 1600.0), (80.0, 118.0), (1560.0, 1590.0)] {
                let mut asked = ground.clone();
                asked.passing = vec![block((0.0, top), (2600.0, foot))];
                tended(&mut present, &asked, now);
                assert_eq!(looks(&present, &asked), lay);
            }
            tended(&mut present, &ground, now);
            assert_eq!(looks(&present, &ground), lay);
        }
        // Nor is one on its way down turned from it: it goes on by the same
        // way to the same place.
        let (mut calm, mut asked) = (Present::default(), Present::default());
        for present in [&mut calm, &mut asked] {
            assert!(let_go(present, &ground, 0, now));
        }
        let mut question = ground.clone();
        question.passing = vec![block((0.0, 0.0), (2600.0, 1600.0))];
        for frame in 0..200 {
            let at = now + secs(f64::from(frame) / 60.0);
            tended(&mut calm, &ground, at);
            let is = if frame < 20 { &ground } else { &question };
            tended(&mut asked, is, at);
            assert_eq!(seen(&asked, is, at), seen(&calm, &ground, at), "{frame}");
        }
    }

    #[test]
    fn those_a_smaller_window_has_no_room_for_as_they_were_are_back_when_it_is_larger() {
        let now = Instant::now();
        let ground = one_window();
        let looks = |present: &Present, ground: &Ground| -> Vec<(f32, f32)> {
            let looks = present.looks(now, clock(now), ground, Some(PIXEL), 2.0);
            looks.iter().map(foot).collect()
        };
        // Three side by side on an edge, which is made shorter, a little at a
        // time as when the window is dragged, and longer again: they are
        // clear of one another all the while, and in the end where they were.
        for (index, home) in [Home::Window(1), Home::Floor].into_iter().enumerate() {
            let mut present = Present::default();
            present.rest(now, clock(now), 0, home, 0.50);
            present.lay(now, clock(now), 2, home, 0.55);
            present.lay(now, clock(now), 4, home, 0.60);
            tended(&mut present, &ground, now);
            let lay = looks(&present, &ground);
            let mut pushed = 0;
            for step in (0..=40).chain((0..40).rev()) {
                let mut small = one_window();
                small.ledges[index].to -= 41.0 * step as f32;
                tended(&mut present, &small, now);
                all_clear(
                    &small,
                    &present.looks(now, clock(now), &small, Some(PIXEL), 2.0),
                );
                let ledge = &small.ledges[index];
                let alone = |share: f32, design: usize| {
                    let place = small.place(ledge.home, share, design, PIXEL);
                    place.map(|place| stands_at(place, PIXEL))
                };
                let third = looks(&present, &small)[2];
                pushed += usize::from(alone(0.60, 4) != Some(third));
            }
            assert!(pushed > 20, "{pushed}");
            assert_eq!(looks(&present, &ground), lay);
            // With as much room as now, one that gave way is where it is, and
            // does not jump when the one it gave way to goes.
            let mut small = one_window();
            small.ledges[index].to -= 1500.0;
            tended(&mut present, &small, now);
            let there = looks(&present, &small);
            present.gifts.remove(0);
            tended(&mut present, &small, now);
            assert_eq!(looks(&present, &small), there[1..]);
        }
    }

    #[test]
    fn in_a_strip_a_little_too_low_for_it_it_stands_a_little_lower_and_one_let_go_minds_a_question()
    {
        let now = Instant::now();
        let floor = Home::Floor;
        // The strip under the windows with no writing in it, from as high as
        // a present and more down to half that, and the first of them, the
        // highest there is, at the bottom.
        let (mut lowered, mut let_be, mut elsewhere) = (0, 0, 0);
        for free in (40..=90).rev() {
            let free = free as f32;
            let mut ground = one_window();
            ground.written_to = BOTTOM - free;
            let mut present = Present::default();
            present.rest(now, clock(now), 0, floor, 0.5);
            let lies = seen(&present, &ground, now).unwrap();
            let (_, stands) = foot(&lies);
            // It stands on the bottom edge while it is clear of the writing
            // there, and otherwise lower by just as much as that takes, but
            // no more than two of its pixels.
            let wants = (80.0 - free).max(0.0);
            assert_eq!(stands, BOTTOM + wants.min(8.0), "{free}");
            lowered += usize::from(stands > BOTTOM);
            // One let go while there is a question all over the window's text
            // comes to rest there if it reaches over that by no more than a
            // pixel and a half of its own, and otherwise not.
            let mut asked = ground.clone();
            asked.ledges.remove(0);
            let question = block((0.0, 0.0), (2600.0, ground.written_to));
            asked.passing.push(question);
            let mut present = Present::default();
            let taken = let_go(&mut present, &asked, 0, now);
            assert_eq!(taken, wants <= 8.0 + LETS_BE * PIXEL as f32, "{free}");
            if taken {
                let reaches = question.to.1 - lies.bounds().from.1;
                assert!(reaches <= 6.0, "{free}: {reaches}");
                let_be += usize::from(reaches > 0.0);
            } else {
                elsewhere += 1;
            }
        }
        assert!(lowered > 20 && let_be >= 5 && elsewhere > 5);
    }

    #[test]
    fn it_stays_on_the_window_of_a_session_that_is_started_again() {
        let now = Instant::now();
        let mut ground = one_window();
        let mut present = Present::default();
        present.rest(now, clock(now), 3, Home::Window(1), 0.5);
        let was = seen(&present, &ground, now).unwrap();
        // The session is another one now, with the same window.
        ground.ledges[0].home = Home::Window(7);
        present.follow(1, 7);
        let is = seen(&present, &ground, now).unwrap();
        assert_eq!((is.x, is.y), (was.x, was.y));
        // A present elsewhere is none of that session's business.
        present.rest(now, clock(now), 3, Home::Floor, 0.5);
        let was = seen(&present, &ground, now).map(|look| (look.x, look.y));
        present.follow(7, 9);
        assert_eq!(
            seen(&present, &ground, now).map(|look| (look.x, look.y)),
            was
        );
    }

    #[test]
    fn it_stays_with_its_window_and_goes_when_its_session_does() {
        let now = Instant::now();
        let mut ground = one_window();
        let mut present = Present::default();
        present.rest(now, clock(now), 3, Home::Window(1), 0.5);
        let look = |present: &Present, ground: &Ground| seen(present, ground, now);
        let at = |present: &Present, ground: &Ground| look(present, ground).map(|l| foot(&l));
        let was = look(&present, &ground).unwrap();
        assert_eq!(foot(&was), (420.0 + 1060.0, TOP));
        assert!(!was.over && was.opacity == 1.0);
        // The window moves down and is made narrower (the app's window
        // was resized): the present is on its top edge still, as far
        // along it.
        ground.ledges[0] = Ledge {
            home: Home::Window(1),
            y: 150.0,
            from: 420.0,
            to: 1740.0,
        };
        assert_eq!(at(&present, &ground), Some((420.0 + 660.0, 150.0)));
        // Something it stays clear of comes to be where it stands (another
        // present or the window's buttons, the window being smaller): it is at
        // the nearest place
        // on the edge with room, however far that is; not over it, and not
        // out of sight while there is room.
        let mut ground = one_window();
        let half = Size::of(3, PIXEL).half;
        ground.taken.push(block((620.0, 74.0), (1500.0, 104.0)));
        assert_eq!(at(&present, &ground), Some((1500.0 + half, TOP)));
        ground.taken.push(block((1500.0, 74.0), (1700.0, 104.0)));
        assert_eq!(at(&present, &ground), Some((1700.0 + half, TOP)));
        // When that is gone it is back where it came down.
        assert_eq!(look(&present, &one_window()), Some(was));
        // One that leaves no room on the edge at all puts it out of
        // sight: it is not drawn and cannot be clicked, and it is still
        // there when there is room again.
        ground.taken.push(LONG_TITLE);
        assert_eq!(look(&present, &ground), None);
        let next = tended(&mut present, &ground, now);
        assert!(matches!(next, Next::At(_)) && present.lies());
        assert_eq!(look(&present, &one_window()), Some(was));
        // Its window is not up for a while (another session is shown in
        // its place): the same.
        let mut away = one_window();
        away.ledges[0].home = Home::Window(2);
        away.sessions.push(2);
        assert_eq!(look(&present, &away), None);
        tended(&mut present, &away, now);
        assert!(present.lies());
        assert_eq!(look(&present, &one_window()), Some(was));
        // Its session is closed: it is gone, and asks for nothing.
        away.sessions.retain(|session| *session != 1);
        let next = tended(&mut present, &away, now);
        assert_eq!(next, Next::Nothing);
        assert!(!present.lies());
        assert_eq!(look(&present, &one_window()), None);
        // One at the bottom has no session to go with.
        present.rest(now, clock(now), 3, Home::Floor, 0.5);
        tended(&mut present, &no_window(), now);
        assert!(present.lies());
        // One in the air whose session is closed is gone as well.
        let mut present = Present::default();
        assert!(let_go(&mut present, &one_window(), 0, now));
        let next = tended(&mut present, &no_window(), now + secs(0.1));
        assert_eq!(next, Next::Nothing);
        assert!(!present.lies());
    }

    /// Each of the presents drawn stands clear of the others, by enough that
    /// their glows do not run together, and of all it is never over.
    fn all_clear(ground: &Ground, looks: &[Look]) {
        for (index, look) in looks.iter().enumerate() {
            assert!(!look.over);
            let stands = look.bounds();
            for block in &ground.taken {
                assert!(!meet(&stands, block), "{look:?} {block:?}");
            }
            for other in &looks[index + 1..] {
                let mut theirs = other.bounds();
                theirs.from.0 -= APART * PIXEL as f32;
                theirs.to.0 += APART * PIXEL as f32;
                assert!(!meet(&stands, &theirs), "{look:?} {other:?}");
            }
        }
    }

    #[test]
    fn up_to_three_are_there_at_once_clear_of_each_other_and_one_out_of_sight_gives_way() {
        let now = Instant::now();
        let ground = one_window();
        let mut present = Present::default();
        assert!(!present.lies());
        let designs = |present: &Present, ground: &Ground, at: Instant| -> Vec<usize> {
            let looks = present.looks(at, clock(at), ground, Some(PIXEL), 2.0);
            looks.iter().map(|look| look.design).collect()
        };
        // Let go one after another, as three flights would, two over one place
        // and one over another: each is taken while fewer than three are there.
        for (index, sleigh) in [900.0, 900.0, 1500.0].into_iter().enumerate() {
            let at = now + secs(index as f64 * 0.4);
            let taken = let_go_over(&mut present, &ground, sleigh, index + 1, at);
            assert!(taken, "{index}");
            assert_eq!(present.each().count(), index + 1);
        }
        assert_eq!(MOST, 3);
        // In the air, three are as many as there may be: another flight's
        // is not taken, though there is room for it (it is taken further
        // down, once one of the three is gone).
        let another = |present: &mut Present, design: usize, at: Instant| {
            let_go_over(present, &ground, 400.0, design, at)
        };
        assert!(!another(&mut present, 0, now + secs(2.0)));
        // Nor while they lie there to be seen. Each lies clear of the
        // others, the first where it came down.
        let later = now + secs(5.0);
        let next = tended(&mut present, &ground, later);
        assert!(matches!(next, Next::At(_)), "{next:?}");
        assert!(!another(&mut present, 0, later));
        let looks = present.looks(later, clock(later), &ground, Some(PIXEL), 2.0);
        assert_eq!(designs(&present, &ground, later), [1, 2, 3]);
        let from = 900.0 + PILE.0 * SLEIGH as f32;
        let alone = comes_down_as(1, &ground, from).unwrap().1;
        assert_eq!(foot(&looks[0]), alone);
        all_clear(&ground, &looks);
        // Nor while one of them is opening; once it is gone, the next is.
        assert!(present.open(later, &looks[1], None));
        assert!(!another(&mut present, 0, later));
        let again = later + secs(5.0);
        tended(&mut present, &ground, again);
        assert_eq!(present.each().count(), 2);
        // Those that came after it stay where they were.
        let stays = present.looks(again, clock(again), &ground, Some(PIXEL), 2.0);
        let stood = |look: &Look| (look.design, look.x, look.y);
        let were: Vec<_> = looks.iter().map(stood).filter(|at| at.0 != 2).collect();
        assert_eq!(stays.iter().map(stood).collect::<Vec<_>>(), were);
        assert!(another(&mut present, 0, again));
        let landed = again + secs(5.0);
        tended(&mut present, &ground, landed);
        assert_eq!(designs(&present, &ground, landed), [1, 3, 0]);
        let looks = present.looks(landed, clock(landed), &ground, Some(PIXEL), 2.0);
        all_clear(&ground, &looks);
        // And that is three again: none more.
        assert!(!let_go_over(&mut present, &ground, 1200.0, 2, landed));
        // Each goes when its own thirty-two minutes are up. (Not seen all the
        // way down, each has lain there since it was let go: 0.4 seconds
        // after the one before it.)
        for (after, left) in [(0.2, vec![3, 0]), (1.0, vec![0])] {
            let gone = now + STAYS + secs(after);
            tended(&mut present, &ground, gone);
            assert_eq!(designs(&present, &ground, gone), left, "{after}");
        }
        // One at rest that is out of sight does not hold the next up:
        // its window is not up (another session is shown in its place),
        // and the next flight's present is taken.
        present.rest(now, clock(now), 1, Home::Window(1), 0.5);
        let mut away = one_window();
        away.ledges[0].home = Home::Window(2);
        away.sessions.push(2);
        let mut back = one_window();
        back.sessions.push(2);
        assert_eq!(seen(&present, &away, now), None);
        assert!(let_go(&mut present, &away, 4, now));
        let landed = now + secs(5.0);
        tended(&mut present, &away, landed);
        let look = seen(&present, &away, landed).unwrap();
        assert_eq!((look.design, look.over), (4, false));
        // The old one is not thrown away for that: back at the first
        // session's window it lies where it lay, and the new one waits
        // out of sight in its turn.
        assert_eq!(present.each().count(), 2);
        assert_eq!(designs(&present, &back, landed), [1]);
        assert_eq!(designs(&present, &away, landed), [4]);
        // Nor for the next, on that window or at the bottom: there is room for
        // three.
        assert!(let_go_over(&mut present, &away, 1200.0, 5, landed));
        let at = landed + secs(5.0);
        tended(&mut present, &away, at);
        assert_eq!(present.each().count(), MOST);
        assert_eq!(designs(&present, &away, at), [4, 5]);
        assert_eq!(designs(&present, &back, at), [1]);
        // It is not thrown away for a present that has nowhere to land
        // itself.
        let mut shut = away.clone();
        let wall = |y: f32| block((0.0, y), (2600.0, y + 20.0));
        shut.taken.extend([wall(80.0), wall(1560.0)]);
        assert!(!let_go(&mut present, &shut, 0, at));
        assert_eq!(present.each().count(), MOST);
        // It gives way only when its place is needed: with three there
        // already, one more that has somewhere to land is taken while
        // fewer than three are to be seen, and the one out of sight goes
        // for it.
        assert!(let_go_over(&mut present, &away, 1500.0, 0, at));
        let fourth = at + secs(5.0);
        tended(&mut present, &away, fourth);
        assert_eq!(designs(&present, &away, fourth), [4, 5, 0]);
        assert_eq!(designs(&present, &back, fourth), [0usize; 0]);
        assert_eq!(present.each().count(), MOST);
        let looks = present.looks(fourth, clock(fourth), &away, Some(PIXEL), 2.0);
        all_clear(&away, &looks);
        // And with three to be seen, none more, room or no room.
        assert!(!let_go_over(&mut present, &away, 400.0, 1, fourth));
        // Of two out of sight, the older goes and the other stays.
        present.rest(now, clock(now), 1, Home::Window(1), 0.3);
        assert!(present.rest_another(now, clock(now), (2, Home::Window(1), 0.7), &back, PIXEL));
        assert!(let_go_over(&mut present, &away, 400.0, 4, now));
        let mut at = now + secs(5.0);
        tended(&mut present, &away, at);
        assert_eq!(present.each().count(), MOST);
        assert_eq!(designs(&present, &back, at), [1, 2]);
        assert!(let_go_over(&mut present, &away, 1500.0, 0, at));
        at += secs(5.0);
        tended(&mut present, &away, at);
        assert_eq!(present.each().count(), MOST);
        assert_eq!(designs(&present, &away, at), [4, 0]);
        assert_eq!(designs(&present, &back, at), [2]);
    }

    /// A window whose session's top edge runs from `edge.0` to `edge.1`,
    /// and of whose bottom edge only `gap.0` to `gap.1` is free: on the rest
    /// stands something a present is never over.
    fn tight(edge: (f32, f32), gap: (f32, f32)) -> Ground {
        Ground {
            ledges: vec![
                Ledge {
                    home: Home::Window(1),
                    y: 118.0,
                    from: edge.0,
                    to: edge.1,
                },
                Ledge {
                    home: Home::Floor,
                    y: 1600.0,
                    from: 20.0,
                    to: 2580.0,
                },
            ],
            taken: vec![
                block((0.0, 1560.0), (gap.0, 1600.0)),
                block((gap.1, 1560.0), (2600.0, 1600.0)),
            ],
            written: vec![block((edge.0 - 1.0, 137.0), (edge.1 + 1.0, 1517.0))],
            sessions: vec![1],
            sinks: 19.0,
            ..Ground::default()
        }
    }

    #[test]
    fn where_room_is_tight_those_that_fit_lie_clear_and_the_rest_are_not_taken() {
        let now = Instant::now();
        let looks = |present: &Present, ground: &Ground, at: Instant| {
            present.looks(at, clock(at), ground, Some(PIXEL), 2.0)
        };
        // Flights let go over one and the same place, as many as there may be:
        // each is taken, and lies beside those before it, as near as is clear.
        let ground = one_window();
        let mut present = Present::default();
        let mut at = now;
        for _ in 0..MOST {
            assert!(let_go(&mut present, &ground, 0, at));
            at += secs(5.0);
            tended(&mut present, &ground, at);
        }
        let lie = looks(&present, &ground, at);
        all_clear(&ground, &lie);
        let mut on: Vec<f32> = (lie.iter().map(foot))
            .filter(|foot| foot.1 == TOP)
            .map(|foot| foot.0)
            .collect();
        let pitch = 88.0 + APART * 4.0;
        assert_eq!(on[0], 1140.0);
        on.sort_by(f32::total_cmp);
        assert!(on.len() >= 3, "{on:?}");
        assert!(
            on.windows(2).all(|pair| pair[1] - pair[0] == pitch),
            "{on:?}"
        );

        // A narrow window: its top edge has room for two presents side by
        // side and no more. Of three let go over it, two lie on it, within
        // its ends, and the other comes down at the bottom.
        let narrow = tight((960.0, 1200.0), (0.0, 2600.0));
        let sleighs = [700.0, 750.0, 800.0, 850.0, 900.0];
        let mut present = Present::default();
        let mut at = now;
        for sleigh in sleighs.into_iter().take(MOST) {
            assert!(let_go_over(&mut present, &narrow, sleigh, 0, at));
            at += secs(5.0);
            tended(&mut present, &narrow, at);
        }
        let lie = looks(&present, &narrow, at);
        let heights = lie.iter().filter(|look| foot(look).1 == TOP);
        assert_eq!((lie.len(), heights.count()), (3, 2));
        for look in lie.iter().filter(|look| foot(look).1 == TOP) {
            let lies = look.bounds();
            assert!(lies.from.0 >= 960.0 && lies.to.0 <= 1200.0, "{look:?}");
        }
        all_clear(&narrow, &lie);
        // Where the bottom is as narrow, no more than those are ever there.
        // The rest are not taken: nothing is moved for them, nothing
        // overlaps, and those that lie there are still there.
        let shut = tight((960.0, 1200.0), (960.0, 1200.0));
        let mut present = Present::default();
        let mut at = now;
        let mut taken = 0;
        for sleigh in sleighs.into_iter().chain(sleighs) {
            let before = looks(&present, &shut, at);
            let more = let_go_over(&mut present, &shut, sleigh, 0, at);
            taken += usize::from(more);
            at += secs(5.0);
            tended(&mut present, &shut, at);
            let lie = looks(&present, &shut, at);
            assert_eq!(lie.len(), present.each().count());
            assert_eq!(lie.len(), before.len() + usize::from(more));
            for (is, was) in lie.iter().zip(&before) {
                assert_eq!((is.x, is.y), (was.x, was.y));
            }
            all_clear(&shut, &lie);
            for look in &lie {
                let lies = look.bounds();
                assert!(lies.from.0 >= 960.0 && lies.to.0 <= 1200.0, "{look:?}");
            }
        }
        assert!((2..=3).contains(&taken), "{taken}");
        // With no room at all, on an edge too short for one and a bottom
        // with nothing free, none is taken: there is none.
        let none = tight((900.0, 980.0), (900.0, 980.0));
        let mut present = Present::default();
        for sleigh in sleighs {
            assert!(!let_go_over(&mut present, &none, sleigh, 0, now));
        }
        assert!(!present.lies());
        assert_eq!(tended(&mut present, &none, now), Next::Nothing);

        // One put there by a step (`rest_another`) is held to the same:
        // beside those there are while there is room on that edge, and
        // not at all when there is none. The first is at the edge's left
        // end; the second wants its middle and stands as near as is
        // clear; for a third there is no room, and nothing changes.
        let mut present = Present::default();
        present.rest(now, clock(now), 0, Home::Window(1), 0.0);
        let more = |present: &mut Present, home: Home| {
            present.rest_another(now, clock(now), (0, home, 0.5), &shut, PIXEL)
        };
        assert!(more(&mut present, Home::Window(1)));
        let before = looks(&present, &shut, now);
        let stand: Vec<f32> = before.iter().map(|look| foot(look).0).collect();
        assert_eq!(stand, [960.0 + 44.0, 960.0 + 44.0 + pitch]);
        assert!(!more(&mut present, Home::Window(1)));
        assert_eq!(looks(&present, &shut, now), before);
        // At the bottom the middle of the edge is not free: the nearest
        // place to it is the right end of what is.
        assert!(more(&mut present, Home::Floor));
        let lie = looks(&present, &shut, now);
        let stand: Vec<f32> = lie.iter().map(|look| foot(look).0).collect();
        assert_eq!(stand[2..], [1200.0 - 44.0]);
        all_clear(&shut, &lie);
    }

    #[test]
    fn however_little_room_there_is_no_two_ever_meet_and_none_is_over_what_it_must_not_be() {
        // A window's top edge and a free stretch of the bottom, each of
        // every width from none to plenty; and more presents than may be
        // there, let go all over them one after another.
        let now = Instant::now();
        let mut count = 0u64;
        let mut chance = || {
            count += 1;
            super::chance(SEED, HOUR, 1000 + count) as f32
        };
        let mut seen = [0usize; MOST + 1];
        for round in 0..4u64 {
            for width in (0..=900).step_by(30) {
                let edge = (400.0, 400.0 + width as f32);
                let free = (width * 7 % 930) as f32;
                let gap = (300.0 + 3.0 * free.sqrt(), 300.0 + 3.0 * free.sqrt() + free);
                let ground = tight(edge, gap);
                let mut present = Present::default();
                let mut at = now;
                for nth in 0..12 {
                    let leaving = Leaving {
                        design: nth % DESIGNS,
                        from: (100.0 + 1400.0 * chance(), 300.0 + 400.0 * chance()),
                        sleigh: 3 + round as u32,
                        at,
                        sure: false,
                        aim: Aim::LANDS,
                        baked: None,
                    };
                    let before = present.each().count();
                    let taken = present.let_go(leaving, clock(at), &ground, PIXEL, None);
                    assert_eq!(present.each().count(), before + usize::from(taken));
                    assert!(before < MOST || !taken);
                    // Looked at while it is in the air, and once it lies.
                    for after in [0.2, 5.0] {
                        tended(&mut present, &ground, at + secs(after));
                    }
                    at += secs(5.0);
                    let looks = present.looks(at, clock(at), &ground, Some(PIXEL), 2.0);
                    assert_eq!(looks.len(), present.each().count());
                    assert!(looks.len() <= MOST);
                    seen[looks.len()] += 1;
                    all_clear(&ground, &looks);
                    for look in &looks {
                        let lies = look.bounds();
                        // On its edge, within the ends of it (at the
                        // bottom, of what is free there).
                        let (from, to) = if lies.to.1 == TOP { edge } else { gap };
                        assert!(lies.to.1 == TOP || lies.to.1 == BOTTOM, "{look:?}");
                        assert!(lies.from.0 >= from && lies.to.0 <= to, "{look:?}");
                    }
                }
            }
        }
        // That was every case there is: no room for any, room for one or
        // a few, and room for as many as there may be.
        assert!(seen.iter().all(|times| *times > 0), "{seen:?}");
    }

    #[test]
    fn it_goes_after_thirty_two_minutes_and_asks_for_nothing_while_it_lies_there() {
        let now = Instant::now();
        let ground = one_window();
        let mut present = Present::default();
        present.rest(now, clock(now), 0, Home::Window(1), 0.5);
        // (Its wiggles aside: see `wiggle`.)
        present.calm();
        let tend = |present: &mut Present, after: f64| {
            present.tend(
                now + secs(after),
                clock(now + secs(after)),
                None,
                &ground,
                Some(PIXEL),
                2.0,
            )
        };
        let look = |present: &Present, after: f64| {
            present.look(
                now + secs(after),
                clock(now + secs(after)),
                &ground,
                Some(PIXEL),
                2.0,
            )
        };
        // Lying there it asks for no frame: only to be looked at again
        // when it is due to fade, however often it is looked at.
        let due = Next::At(now + STAYS - FADES);
        assert_eq!(due.asks(), (false, Some(now + STAYS - FADES)));
        for after in [0.0, 0.016, 1.0, 60.0, 600.0, 1918.0] {
            assert_eq!(tend(&mut present, after), due);
            let look = look(&present, after).map(|look| (look.opacity, look.over));
            assert_eq!(look, Some((1.0, false)));
        }
        assert_eq!(STAYS, Duration::from_secs(1920));
        // In its last moments it fades, frame after frame.
        assert_eq!(tend(&mut present, 1919.3), Next::Flying);
        let faint = look(&present, 1919.6).unwrap();
        assert!((0.45..=0.55).contains(&faint.opacity), "{faint:?}");
        assert_eq!(tend(&mut present, 1919.99), Next::Flying);
        // Then it is gone, and nothing more is asked for.
        assert_eq!(tend(&mut present, 1920.0), Next::Nothing);
        assert!(!present.lies());
        assert_eq!(look(&present, 1920.0), None);
        assert_eq!(tend(&mut present, 1921.0), Next::Nothing);
        // One that fell has its thirty-two minutes from when it landed.
        let mut present = Present::default();
        assert!(let_go(&mut present, &ground, 0, now));
        present.calm();
        let fell = present
            .falls_for(Kind::Present, &ground, PIXEL, 2.0)
            .unwrap();
        let frames = (fell.as_secs_f64() * 60.0) as u32;
        for frame in 0..=frames {
            let next = tend(&mut present, f64::from(frame) / 60.0);
            assert_eq!(next, Next::Flying, "frame {frame}");
        }
        let next = tend(&mut present, fell.as_secs_f64() + 0.01);
        assert_eq!(next, Next::At(now + fell + STAYS - FADES));
        // The window out of sight, nothing is asked for at all; and one
        // whose time ran out meanwhile is gone when it is seen again.
        let unseen = Some(Grounded::Unseen);
        let next = present.tend(
            now + secs(30.0),
            clock(now + secs(30.0)),
            unseen,
            &ground,
            Some(PIXEL),
            2.0,
        );
        assert_eq!(next, Next::Nothing);
        assert!(present.lies());
        assert!(matches!(tend(&mut present, 60.0), Next::At(_)));
        let next = present.tend(
            now + secs(2000.0),
            clock(now + secs(2000.0)),
            unseen,
            &ground,
            Some(PIXEL),
            2.0,
        );
        assert_eq!(next, Next::Nothing);
        assert!(!present.lies());
        // For tests it can be made older than it is.
        let mut present = Present::default();
        present.rest(now, clock(now), 0, Home::Window(1), 0.5);
        present.calm();
        present.age(Kind::Present, Duration::from_secs(1910));
        assert!(due_about(tend(&mut present, 0.0), now + secs(10.0) - FADES));
        present.age(Kind::Present, Duration::from_secs(1910));
        assert_eq!(tend(&mut present, 0.0), Next::Nothing);
        assert!(!present.lies());
    }

    /// Whether what a present asks for is to be looked at again at about
    /// that moment (the clock on the wall is not kept to the last
    /// nanosecond), and no frame until then.
    fn due_about(next: Next, at: Instant) -> bool {
        let Next::At(due) = next else {
            return false;
        };
        let off = due.max(at).duration_since(due.min(at));
        off < Duration::from_millis(1)
    }

    #[test]
    fn its_thirty_two_minutes_go_by_the_clock_on_the_wall_and_a_clock_set_back_does_not_keep_it() {
        let now = Instant::now();
        let ground = one_window();
        let lying = || {
            let mut present = Present::default();
            present.rest(now, clock(now), 0, Home::Window(1), 0.5);
            // (Its wiggles aside: see `wiggle`.)
            present.calm();
            present
        };
        let tend = |present: &mut Present, after: f64, wall: f64, grounded| {
            let at = now + secs(after);
            present.tend(at, clock(now) + wall, grounded, &ground, Some(PIXEL), 2.0)
        };
        // The Mac is put to sleep with a present lying there, and woken
        // in the morning. Asleep, the app's own time stood still: five
        // seconds of it have passed, and eight hours by the clock. The
        // present is gone when the window is next looked at.
        let mut present = lying();
        assert!(matches!(tend(&mut present, 2.0, 2.0, None), Next::At(_)));
        assert_eq!(tend(&mut present, 5.0, 8.0 * 3600.0, None), Next::Nothing);
        assert!(!present.lies());
        // Woken after five minutes, it has twenty-seven left, not thirty-two.
        let mut present = lying();
        let next = tend(&mut present, 5.0, 300.0, None);
        assert!(
            due_about(next, now + secs(5.0 + 1620.0) - FADES),
            "{next:?}"
        );
        let at = now + secs(5.0);
        let look = present.look(at, clock(now) + 1919.6, &ground, Some(PIXEL), 2.0);
        let faint = look.map_or(1.0, |look| look.opacity);
        assert!((0.45..=0.55).contains(&faint), "{faint}");
        assert_eq!(tend(&mut present, 5.2, 1919.6, None), Next::Flying);
        assert_eq!(tend(&mut present, 5.4, 1920.5, None), Next::Nothing);
        // The window was hidden for the thirty-two minutes (nothing was drawn,
        // nothing was asked for): gone when it is next tended, seen or
        // not.
        let unseen = Some(Grounded::Unseen);
        let mut present = lying();
        assert_eq!(tend(&mut present, 1.0, 1.0, unseen), Next::Nothing);
        assert!(present.lies());
        assert_eq!(tend(&mut present, 1.5, 2000.0, unseen), Next::Nothing);
        assert!(!present.lies());
        // The clock is set back a day while it lies there. It does not
        // live a day and thirty-two minutes: the app's own time still counts,
        // and by that it has its thirty-two minutes and no more.
        let mut present = lying();
        let due = Next::At(now + STAYS - FADES);
        assert_eq!(tend(&mut present, 10.0, -86_400.0, None), due);
        assert_eq!(tend(&mut present, 300.0, -86_100.0, None), due);
        assert_eq!(tend(&mut present, 1920.0, -84_480.0, None), Next::Nothing);
        assert!(!present.lies());
        // A clock that says nothing sensible is not heeded, and nothing
        // breaks; one that has leapt ahead for ever is, and the present
        // goes: it never stays for want of a clock.
        let mut present = lying();
        assert_eq!(tend(&mut present, 10.0, f64::NAN, None), due);
        assert_eq!(tend(&mut present, 11.0, f64::NEG_INFINITY, None), due);
        let look = present.look(now, f64::NAN, &ground, Some(PIXEL), 2.0);
        assert_eq!(look.map(|look| look.opacity), Some(1.0));
        let line = present.describe(
            Kind::Present,
            (now, f64::NAN),
            None,
            &ground,
            Some(PIXEL),
            2.0,
        );
        assert!(line.ends_with(" goes in 1920s"), "{line}");
        assert_eq!(tend(&mut present, 12.0, f64::INFINITY, None), Next::Nothing);
        // One let go as the Mac goes to sleep: it is not found in the
        // air in the morning, and it is not there at all.
        let mut present = Present::default();
        assert!(let_go(&mut present, &ground, 0, now));
        assert_eq!(tend(&mut present, 0.2, 0.2, None), Next::Flying);
        assert_eq!(tend(&mut present, 0.3, 8.0 * 3600.0, None), Next::Nothing);
        assert!(!present.lies());
        // Asleep for a minute in mid-air, it is at rest on waking, with
        // thirty-one minutes left.
        let mut present = Present::default();
        assert!(let_go(&mut present, &ground, 0, now));
        present.calm();
        assert_eq!(tend(&mut present, 0.2, 0.2, None), Next::Flying);
        let next = tend(&mut present, 0.3, 60.0, None);
        assert!(
            due_about(next, now + secs(0.3 + 1860.0) - FADES),
            "{next:?}"
        );
        let look = present.look(
            now + secs(0.3),
            clock(now) + 60.0,
            &ground,
            Some(PIXEL),
            2.0,
        );
        assert_eq!(look.map(|look| (look.over, look.y)), Some((false, 6.0)));
    }

    #[test]
    fn a_click_on_one_at_rest_opens_it_and_one_in_the_air_takes_none() {
        let now = Instant::now();
        let ground = one_window();
        let mut present = Present::default();
        // In the air it takes no click, wherever the click is.
        assert!(let_go(&mut present, &ground, 4, now));
        let early = now + secs(0.3);
        let flying = present
            .look(early, clock(early), &ground, Some(PIXEL), 2.0)
            .unwrap();
        let Block { from, to } = flying.bounds();
        assert!(!flying.holds(((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0)));
        assert!(!present.open(early, &flying, None));
        // At rest it takes one anywhere it is drawn, and none beside it.
        let landed = now + secs(5.0);
        present.tend(landed, clock(landed), None, &ground, Some(PIXEL), 2.0);
        let look = present
            .look(landed, clock(landed), &ground, Some(PIXEL), 2.0)
            .unwrap();
        let Block { from, to } = look.bounds();
        let middle = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
        // (The fifth is twenty-two of its pixels wide and nineteen high.)
        assert_eq!((to.0 - from.0, to.1 - from.1), (88.0, 76.0));
        assert_eq!(to.1, 118.0);
        for (x, y) in [(0.5, 0.5), (0.02, 0.02), (0.98, 0.98), (0.02, 0.98)] {
            let point = (from.0 + (to.0 - from.0) * x, from.1 + (to.1 - from.1) * y);
            assert!(look.holds(point), "{point:?}");
        }
        for point in [
            (from.0 - 1.0, from.1 + 10.0),
            (to.0 + 1.0, from.1 + 10.0),
            (from.0 + 10.0, from.1 - 1.0),
            // Just under it is the window, whose click that is.
            (from.0 + 10.0, to.1 + 1.0),
        ] {
            assert!(!look.holds(point), "{point:?}");
        }
        // Clicked, it opens. What opens it draws it (see `gift::opening`):
        // it draws nothing of its own, and takes no click, but keeps its
        // place where it lay for as long as the opening takes.
        assert!(present.open(landed, &look, None));
        let lay = (look.x, look.y);
        for ms in [0, 1000, 4499] {
            let at = landed + Duration::from_millis(ms);
            assert_eq!(present.look(at, clock(at), &ground, Some(PIXEL), 2.0), None);
            assert_eq!(present.places(&ground, PIXEL), [Some(lay)]);
        }
        assert_eq!(opens(0), Duration::from_millis(4500));
        // It asks for frames while it does, and then is gone; it is not
        // opened twice.
        assert!(!present.open(landed, &look, None));
        let tend = |present: &mut Present, ms: u64| {
            let now = landed + Duration::from_millis(ms);
            present.tend(now, clock(now), None, &ground, Some(PIXEL), 2.0)
        };
        assert_eq!(tend(&mut present, 16), Next::Flying);
        assert_eq!(tend(&mut present, 4400), Next::Flying);
        assert_eq!(tend(&mut present, 4500), Next::Nothing);
        assert!(!present.lies());
        // Kept part of the way through for a picture, it stays.
        present.rest(landed, clock(landed), 4, Home::Window(1), 0.5);
        let look = present
            .look(landed, clock(landed), &ground, Some(PIXEL), 2.0)
            .unwrap();
        assert!(present.open(landed, &look, Some(Duration::from_millis(200))));
        assert_eq!(tend(&mut present, 9000), Next::Nothing);
        assert!(present.lies());
        let _ = middle;
    }

    #[test]
    fn one_that_is_sure_to_come_lands_behind_where_there_is_no_place_ahead() {
        // Let go beyond the end of every edge there is.
        let ground = one_window();
        let far = Leaving {
            sure: false,
            ..leaving((2560.0, 400.0), 0, Instant::now())
        };
        assert_eq!(ground.landing(&far, PIXEL), None);
        let sure = Leaving { sure: true, ..far };
        let (home, share) = ground.landing(&sure, PIXEL).unwrap();
        let place = ground.place(home, share, 0, PIXEL).unwrap();
        // The nearest there is, no further back than it must be.
        let x = stands_at(place, PIXEL).0;
        assert!((2400.0..2560.0).contains(&x), "{home:?} {x}");
        // With a place ahead it goes on, as any does.
        let near = leaving((900.0, 640.0), 0, Instant::now());
        let sure = Leaving { sure: true, ..near };
        assert_eq!(ground.landing(&sure, PIXEL), ground.landing(&near, PIXEL));
        // Those of the Eve and the Day are, by themselves too; another's not.
        for (glows, hour) in [(true, HOUR), (false, HOUR)] {
            let start = Instant::now();
            let mut santa = Santa::new(SEED, false);
            santa.set_span(glows.then_some(crate::santa::Span {
                from: hour,
                to: hour + 86_400,
                till: 0,
                before: None,
                after: None,
            }));
            santa.fly(start, 1, None);
            santa.carry(Drop {
                along: 0.5,
                design: 1,
                aim: Aim::LANDS,
            });
            let left = santa.lets_go(start + secs(4.5), WINDOW, 2.0).unwrap();
            assert_eq!(left.sure, glows);
        }
    }

    #[test]
    fn a_flight_cut_short_lets_nothing_go_and_one_that_flies_on_lets_go_once() {
        let start = Instant::now();
        // The first hour whose first flight has a present.
        let (hour, drop) = (0..)
            .map(|count| HOUR + count * 3600)
            .find_map(|hour| Some((hour, Drop::of(SEED, hour, 0)?)))
            .unwrap();
        let at = Moments::of(SEED, hour).first;
        let wall = |after: f64| {
            Some(Wall {
                hour,
                into: at + after,
            })
        };
        let lets_go_at = f64::from(drop.along) * CROSSING.as_secs_f64();
        // Flown all the way, looked at sixty times a second: it lets go
        // once, when it is as far along as that, from where the pile is
        // then.
        let mut santa = Santa::new(SEED, true);
        assert_eq!(santa.tend(start, wall(0.0), None), Next::Flying);
        let mut let_go = Vec::new();
        for frame in 1..480 {
            let after = f64::from(frame) / 60.0;
            santa.tend(start + secs(after), wall(after), None);
            if let Some(leaving) = santa.lets_go(start + secs(after), WINDOW, 2.0) {
                let_go.push((after, leaving));
            }
        }
        assert_eq!(let_go.len(), 1);
        let (after, leaving) = let_go[0];
        assert!((lets_go_at..lets_go_at + 0.02).contains(&after), "{after}");
        let sleigh = Way::of(SEED, hour, 0).place(drop.along, WINDOW, SLEIGH);
        let off = Leaving {
            aim: drop.aim,
            ..Leaving::off(sleigh, SLEIGH, drop.design, leaving.at)
        };
        assert_eq!(leaving, off);
        let since = leaving.at.duration_since(start).as_secs_f64();
        assert!((since - lets_go_at).abs() < 0.001, "{since}");
        // The window is covered before then: the flight is over, and no
        // present comes of it, then or after.
        let mut santa = Santa::new(SEED, true);
        let covered = ((lets_go_at - 0.5) * 60.0) as u32;
        for frame in 0..600 {
            let after = f64::from(frame) / 60.0;
            let grounded = (frame == covered).then_some(Grounded::Unseen);
            let next = santa.tend(start + secs(after), wall(after), grounded);
            assert_eq!(next == Next::Flying, frame < covered, "frame {frame}");
            assert_eq!(santa.lets_go(start + secs(after), WINDOW, 2.0), None);
        }
        // The Mac sleeps before then (the clock on the wall goes on, the
        // app's own time does not): the same.
        let mut santa = Santa::new(SEED, true);
        santa.tend(start, wall(0.0), None);
        santa.tend(start + secs(0.5), wall(0.5), None);
        let woken = Some(Wall {
            hour: hour + 7200,
            into: at,
        });
        for frame in 0..600 {
            let now = start + secs(0.6 + f64::from(frame) / 60.0);
            santa.tend(now, woken, None);
            assert_eq!(santa.lets_go(now, WINDOW, 2.0), None);
        }
        // A flight with no present lets nothing go.
        let hour = (0..)
            .map(|count| HOUR + count * 3600)
            .find(|hour| Drop::of(SEED, *hour, 0).is_none())
            .unwrap();
        let at = Moments::of(SEED, hour).first;
        let mut santa = Santa::new(SEED, true);
        for frame in 0..480 {
            let after = f64::from(frame) / 60.0;
            let wall = Some(Wall {
                hour,
                into: at + after,
            });
            santa.tend(start + secs(after), wall, None);
            assert_eq!(santa.lets_go(start + secs(after), WINDOW, 2.0), None);
        }
        // In a window too small for the sleigh there is neither.
        let mut santa = Santa::new(SEED, false);
        santa.fly(start, 1, None);
        santa.carry(drop);
        assert_eq!(santa.lets_go(start + secs(7.9), (1000, 800), 2.0), None);
    }

    #[test]
    fn offscreen_a_flight_has_a_present_only_if_a_step_gave_it_one_or_asked_for_the_clocks() {
        let start = Instant::now();
        // Offscreen the sleigh does not fly by the clock, whatever the
        // clock says: not at any moment of two days. So there is no
        // flight of its own to have a present.
        let mut santa = Santa::new(SEED, false);
        for sec in 0..48 * 3600 {
            let wall = Wall {
                hour: HOUR + sec / 3600 * 3600,
                into: (sec % 3600) as f64,
            };
            assert_eq!(santa.tend(start, Some(wall), None), Next::Nothing);
            assert!(!santa.carries());
            assert_eq!(santa.lets_go(start, WINDOW, 2.0), None);
        }
        // A flight a step sets out has none either, whatever its seed.
        for seed in 0..40 {
            let mut santa = Santa::new(SEED, false);
            santa.fly(start, seed, None);
            assert!(!santa.carries());
            for frame in 0..480 {
                let now = start + secs(f64::from(frame) / 60.0);
                santa.tend(now, None, None);
                assert_eq!(santa.lets_go(now, WINDOW, 2.0), None);
            }
        }
        // A step that asks for the flights the clock gives gets them as
        // the app has them, presents and all: of the first flights of a
        // good many hours, about half let go what they have.
        let mut santa = Santa::new(SEED, false);
        santa.by_clock(SEED);
        let (mut flown, mut carried) = (0, 0);
        for count in 0..600 {
            let hour = HOUR + count * 3600;
            let wall = Wall {
                hour,
                into: Moments::of(SEED, hour).first,
            };
            // (Each flight is over long before the next hour's: time is
            // let pass in between.)
            let now = start + Duration::from_secs(60 * count as u64);
            if santa.tend(now, Some(wall), None) == Next::Flying {
                flown += 1;
                carried += usize::from(santa.carries());
                assert_eq!(santa.carries(), by_itself(SEED, (hour, 0)));
            }
            santa.tend(now + secs(30.0), None, None);
        }
        assert!(flown > 500, "{flown}");
        let share = carried as f64 / flown as f64;
        assert!((0.42..=0.58).contains(&share), "{share}");
        // Given one, it lets it go; kept still for a picture, it does
        // not (the picture's present is put there by the test).
        let drop = Drop::sure(1, 0, 0);
        let mut santa = Santa::new(SEED, false);
        santa.fly(start, 1, None);
        santa.carry(drop);
        let lets_go_at = f64::from(drop.along) * CROSSING.as_secs_f64();
        let mut let_go = Vec::new();
        for frame in 0..480 {
            let after = f64::from(frame) / 60.0;
            santa.tend(start + secs(after), None, None);
            let leaving = santa.lets_go(start + secs(after), WINDOW, 2.0);
            let_go.extend(leaving.map(|leaving| (after, leaving.design)));
        }
        assert_eq!(let_go.len(), 1);
        let (after, design) = let_go[0];
        assert!((lets_go_at..lets_go_at + 0.02).contains(&after), "{after}");
        assert_eq!(design, drop.design);
        santa.fly(start, 1, Some(0.9));
        santa.carry(drop);
        assert_eq!(santa.lets_go(start, WINDOW, 2.0), None);
    }

    #[test]
    fn out_of_season_or_with_the_snow_off_there_is_none() {
        let now = Instant::now();
        let ground = one_window();
        for grounded in [Grounded::Season, Grounded::Off] {
            let tend = |present: &mut Present, after: f64| {
                present.tend(
                    now + secs(after),
                    clock(now + secs(after)),
                    Some(grounded),
                    &ground,
                    Some(PIXEL),
                    2.0,
                )
            };
            // One lying there is gone at once, and nothing is asked for.
            let mut present = Present::default();
            present.rest(now, clock(now), 0, Home::Window(1), 0.5);
            assert_eq!(tend(&mut present, 0.0), Next::Nothing);
            assert!(!present.lies());
            assert_eq!(
                present.look(now, clock(now), &ground, Some(PIXEL), 2.0),
                None
            );
            // One in the air, and one opening, too.
            assert!(let_go(&mut present, &ground, 0, now));
            assert_eq!(tend(&mut present, 0.2), Next::Nothing);
            assert!(!present.lies());
            present.rest(now, clock(now), 0, Home::Window(1), 0.5);
            let look = present
                .look(now, clock(now), &ground, Some(PIXEL), 2.0)
                .unwrap();
            assert!(present.open(now, &look, None));
            assert_eq!(tend(&mut present, 0.1), Next::Nothing);
            assert!(!present.lies());
            // And the sleigh does not fly then, so none is let go: not
            // at any moment of two days.
            let mut santa = Santa::new(SEED, true);
            for sec in 0..48 * 3600 {
                let wall = Wall {
                    hour: HOUR + sec / 3600 * 3600,
                    into: (sec % 3600) as f64,
                };
                let next = santa.tend(now, Some(wall), Some(grounded));
                assert_eq!(next, Next::Nothing);
                assert_eq!(santa.lets_go(now, WINDOW, 2.0), None);
            }
        }
        // Where its pixels have no size (the window is too small for
        // the sleigh) there is nothing to draw, but it is kept.
        let mut present = Present::default();
        present.rest(now, clock(now), 0, Home::Window(1), 0.5);
        assert_eq!(present.look(now, clock(now), &ground, None, 2.0), None);
        let next = present.tend(now, clock(now), Some(Grounded::Small), &ground, None, 2.0);
        assert_eq!(next, Next::Nothing);
        assert!(present.lies());
    }

    #[test]
    fn one_not_watched_all_the_way_down_is_simply_at_rest() {
        let now = Instant::now();
        let ground = one_window();
        let fresh = || {
            let mut present = Present::default();
            assert!(let_go(&mut present, &ground, 0, now));
            // (Its wiggles aside: see `wiggle`.)
            present.calm();
            let next = present.tend(
                now + secs(0.2),
                clock(now + secs(0.2)),
                None,
                &ground,
                Some(PIXEL),
                2.0,
            );
            assert_eq!(next, Next::Flying);
            present
        };
        let tend = |present: &mut Present, after: f64, grounded: Option<Grounded>| {
            present.tend(
                now + secs(after),
                clock(now + secs(after)),
                grounded,
                &ground,
                Some(PIXEL),
                2.0,
            )
        };
        let at_rest = |present: &Present, after: f64| {
            let look = present.look(
                now + secs(after),
                clock(now + secs(after)),
                &ground,
                Some(PIXEL),
                2.0,
            );
            look.is_some_and(|look| !look.over && foot(&look).1 == TOP)
        };
        // The window is covered while it is in the air: nothing is asked
        // for, and uncovered a moment later it lies where it was going,
        // not in mid-air; its thirty-two minutes run from when it left.
        let mut present = fresh();
        let unseen = Some(Grounded::Unseen);
        assert_eq!(tend(&mut present, 0.3, unseen), Next::Nothing);
        let next = tend(&mut present, 0.5, None);
        assert_eq!(next, Next::At(now + STAYS - FADES));
        assert!(at_rest(&present, 0.5));
        // Covered for longer than its thirty-two minutes, it is gone.
        let mut present = fresh();
        tend(&mut present, 0.3, unseen);
        assert_eq!(tend(&mut present, 2100.0, None), Next::Nothing);
        assert!(!present.lies());
        // The app stands still for more than a second in the middle of
        // its fall (nothing was drawn): at rest as well. For less, it
        // carries on.
        let mut present = fresh();
        assert_eq!(tend(&mut present, 0.9, None), Next::Flying);
        assert!(!at_rest(&present, 0.9));
        let mut present = fresh();
        let next = tend(&mut present, 1.3, None);
        assert!(matches!(next, Next::At(_)), "{next:?}");
        assert!(at_rest(&present, 1.3));
        // With nowhere to be drawn for a while (its window went back to
        // the stack as it fell), it is not in the air for ever.
        let mut away = one_window();
        away.ledges.remove(0);
        let mut present = fresh();
        let mut next = Next::Nothing;
        for frame in 13..130 {
            let at = now + secs(f64::from(frame) / 60.0);
            assert_eq!(present.look(at, clock(at), &away, Some(PIXEL), 2.0), None);
            next = present.tend(at, clock(at), None, &away, Some(PIXEL), 2.0);
        }
        assert_eq!(next, Next::At(now + LONGEST_FALL + STAYS - FADES));
    }

    #[test]
    fn every_present_is_drawn_whole_and_stands_on_its_foot_and_no_two_are_alike() {
        assert_eq!(
            (DESIGNS, art::PRESENTS.len(), art::RIBBONS.len()),
            (6, 6, 6)
        );
        // Forty points high at two points to a pixel, and about as wide:
        // as large as the pet and all that comes by.
        assert_eq!((WIDTH, HEIGHT), (44, 28));
        assert_eq!((art::BOX_WIDTH, art::BOX_HEIGHT), (30, 20));
        assert_eq!([pixel(1.0), pixel(2.0)], [2, 4]);
        let (wide, high) = (art::BOX_WIDTH, art::BOX_HEIGHT);
        let key = |design: usize, x: usize, y: usize| art::PRESENTS[design][y].as_bytes()[x];
        let solid = |design: usize, x: usize, y: usize| key(design, x, y) != b'.';
        let count = |design: usize, keys: &dyn Fn(char) -> bool| -> usize {
            let rows = art::PRESENTS[design].iter();
            rows.map(|row| row.chars().filter(|c| keys(*c)).count())
                .sum()
        };
        for (design, rows) in art::PRESENTS.iter().enumerate() {
            // As large as it says, and of the palette's colours.
            assert_eq!(rows.len(), high);
            for row in rows {
                assert_eq!(row.len(), wide, "present {design}: {row}");
                let known = |c: char| c == '.' || colour(c).is_some();
                assert!(row.chars().all(known), "present {design}: {row}");
            }
            // It stands on the bottom row, on a foot with no gap in it
            // that is at least half as wide as the present is.
            let foot: Vec<usize> = (0..wide).filter(|x| solid(design, *x, high - 1)).collect();
            let (left, top, right, bottom) = drawn_in(design);
            assert!(foot.len() >= 8, "present {design}");
            assert_eq!(foot.last().unwrap() - foot[0] + 1, foot.len(), "{design}");
            assert!(foot.len() * 5 >= (right - left) * 2, "present {design}");
            assert_eq!(bottom, HEIGHT);
            // It is as wide either side of the middle of its foot, which is
            // what its place is told by.
            assert_eq!(left + right, WIDTH, "present {design}");
            assert_eq!(foot[0] + foot.last().unwrap() + 1, wide, "{design}");
            // It is outlined: where it ends is the outline's colour.
            for (y, row) in rows.iter().enumerate() {
                let first = row.trim_start_matches('.').chars().next();
                let last = row.trim_end_matches('.').chars().next_back();
                let ends = [first, last].into_iter().flatten();
                assert!(ends.into_iter().all(|c| c == 'k'), "{design}: row {y}");
            }
            // Its lid is under its bow, and over the box, which it covers
            // from side to side.
            let (lid, under) = art::LIDS[design];
            assert!(top - art::INSET.1 + 4 <= lid && lid + 4 <= under && under + 6 < high);
            let across = |y: usize| (0..wide).filter(|x| solid(design, *x, y)).count();
            assert!(across(under - 1) + 4 >= across(under), "present {design}");
            assert!(left >= art::INSET.0 && right <= art::INSET.0 + wide);
            assert!(top >= art::INSET.1);
            // All of it is of a piece with its foot: nothing floats.
            let mut reached = vec![false; wide * high];
            let mut next: Vec<(usize, usize)> = foot.iter().map(|x| (*x, high - 1)).collect();
            while let Some((x, y)) = next.pop() {
                if std::mem::replace(&mut reached[y * wide + x], true) {
                    continue;
                }
                for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1)] {
                    let (x, y) = (x as i32 + dx, y as i32 + dy);
                    let inside = (0..wide as i32).contains(&x) && (0..high as i32).contains(&y);
                    if inside && solid(design, x as usize, y as usize) {
                        next.push((x as usize, y as usize));
                    }
                }
            }
            for (at, reached) in reached.iter().enumerate() {
                let (x, y) = (at % wide, at / wide);
                assert_eq!(*reached, solid(design, x, y), "{design}: {x},{y}");
            }
            // It is tied with a ribbon of the colour its burst takes,
            // and has a good many pixels to it.
            let ribbon = art::RIBBONS[design];
            assert!(count(design, &|c| c == ribbon) >= 20, "present {design}");
            assert!(count(design, &|c| c != '.') >= 200, "present {design}");
            // Its picture is the present in the middle of its room, at the
            // bottom, see-through around it.
            let rgba = picture(design, Shown::Whole);
            assert_eq!(rgba.len(), WIDTH * HEIGHT * 4);
            for at in 0..WIDTH * HEIGHT {
                let (x, y) = (at % WIDTH, at / WIDTH);
                let within = (art::INSET.0..art::INSET.0 + wide).contains(&x) && y >= art::INSET.1;
                let drawn = within && solid(design, x - art::INSET.0, y - art::INSET.1);
                let px = &rgba[at * 4..][..4];
                assert_eq!(px[3], if drawn { 0xff } else { 0 }, "{design}: {x},{y}");
                if drawn {
                    let key = key(design, x - art::INSET.0, y - art::INSET.1) as char;
                    assert_eq!(px[..3], colour(key).unwrap());
                }
            }
            // Its ribbon's colour is told to what opens it.
            assert_eq!(Some(super::ribbon(design)), colour(ribbon));
        }
        // No two are alike: not in what they are wrapped in (a good part
        // of the pixels of any two differ, and no two have both the same
        // wrapping and the same ribbon), nor all in shape.
        let mut shapes = std::collections::HashSet::new();
        let mut wrappings = std::collections::HashSet::new();
        for a in 0..DESIGNS {
            for b in 0..a {
                let differ = (0..wide * high)
                    .filter(|at| key(a, at % wide, at / wide) != key(b, at % wide, at / wide))
                    .count();
                assert!(differ >= 150, "presents {a} and {b}: {differ}");
            }
            let (left, top, right, _) = drawn_in(a);
            shapes.insert((right - left, HEIGHT - top));
            // What it is wrapped in: the colour there is most of in it
            // that is not the outline's.
            let colours = art::PALETTE.iter().map(|(key, _)| *key);
            let most = colours
                .filter(|key| *key != 'k')
                .max_by_key(|key| count(a, &|c| c == *key));
            assert!(wrappings.insert((most, art::RIBBONS[a])), "present {a}");
        }
        assert!(shapes.len() >= 4, "{shapes:?}");
        // No colour twice in the palette, and none that nothing uses.
        for (index, (key, _)) in art::PALETTE.iter().enumerate() {
            assert!(art::PALETTE[..index].iter().all(|(other, _)| other != key));
            assert!((0..DESIGNS).any(|design| count(design, &|c| c == *key) > 0));
        }
        // For looking at the art: every present, as a picture (a PPM
        // file) at the path given. (How they open is drawn by
        // `gift::opening`, which has pictures of its own.)
        if let Some(path) = std::env::var_os("HEXCODE_PRESENT_SHEET") {
            const ZOOM: usize = 4;
            let shown = [Shown::Whole];
            let cell = ((WIDTH + 2) * ZOOM, (HEIGHT + 2) * ZOOM);
            let (wide, high) = (DESIGNS * cell.0, shown.len() * cell.1);
            let mut sheet = vec![[0x12u8, 0x14, 0x1a]; wide * high];
            for design in 0..DESIGNS {
                for (row, shown) in shown.iter().enumerate() {
                    let rgba = picture(design, *shown);
                    let pixels = rgba.as_chunks::<4>().0.iter().enumerate();
                    for (i, px) in pixels.filter(|(_, px)| px[3] != 0) {
                        let (x, y) = (i % WIDTH, i / WIDTH);
                        let corner = (
                            design * cell.0 + (x + 1) * ZOOM,
                            row * cell.1 + (y + 1) * ZOOM,
                        );
                        for at in 0..ZOOM * ZOOM {
                            let (dx, dy) = (at % ZOOM, at / ZOOM);
                            sheet[(corner.1 + dy) * wide + corner.0 + dx] = [px[0], px[1], px[2]];
                        }
                    }
                }
            }
            let mut bytes = format!("P6 {wide} {high} 255\n").into_bytes();
            bytes.extend(sheet.iter().flatten());
            std::fs::write(path, bytes).unwrap();
        }
    }

    #[test]
    fn it_says_where_it_is_and_what_it_is_doing() {
        let now = Instant::now();
        let ground = one_window();
        let mut present = Present::default();
        let says = |present: &Present, after: f64, grounded: Option<Grounded>| {
            present.describe(
                Kind::Present,
                (now + secs(after), clock(now + secs(after))),
                grounded,
                &ground,
                Some(PIXEL),
                2.0,
            )
        };
        assert_eq!(says(&present, 0.0, None), "present: none");
        // At rest: which one (numbered from one), on what, where it is
        // drawn and how large in points, where to click it, and how
        // long it has left. (When it next wiggles is told too: see
        // `wiggle`. These are kept from it.)
        present.rest(now, clock(now), 2, Home::Window(1), 0.5);
        present.calm();
        assert_eq!(
            says(&present, 0.0, None),
            "present: resting design=3 on=session 1 at=710,23 size=60x36 middle=740,41 goes in 1920s"
        );
        present.rest(now, clock(now), 0, Home::Floor, 0.0);
        present.calm();
        assert_eq!(
            says(&present, 90.0, None),
            "present: resting design=1 on=the bottom at=10,760 size=44x40 middle=32,780 goes in 1830s"
        );
        // Out of sight, and why.
        assert_eq!(
            says(&present, 0.0, Some(Grounded::Unseen)),
            "present: resting design=1 on=the bottom out of sight: the window cannot be seen goes in 1920s"
        );
        present.rest(now, clock(now), 0, Home::Window(7), 0.5);
        assert_eq!(
            says(&present, 0.0, None),
            "present: resting design=1 on=session 7 out of sight: its window is not up goes in 1920s"
        );
        let mut full = one_window();
        full.taken.push(LONG_TITLE);
        present.rest(now, clock(now), 0, Home::Window(1), 0.5);
        assert_eq!(
            present.describe(
                Kind::Present,
                (now, clock(now)),
                None,
                &full,
                Some(PIXEL),
                2.0
            ),
            "present: resting design=1 on=session 1 out of sight: no room for it there goes in 1920s"
        );
        // In the air, and opening.
        let mut present = Present::default();
        assert!(let_go(&mut present, &ground, 5, now));
        let line = says(&present, 0.5, None);
        let starts = line.starts_with("present: falling design=6 on=session 1 at=");
        assert!(starts && line.ends_with(" falling for 0.5s"), "{line}");
        let mut present = Present::default();
        let left = leaving((900.0, 640.0), 5, now);
        assert!(present.let_go(left, clock(now), &ground, PIXEL, Some(0.25)));
        let line = says(&present, 9.0, None);
        assert!(line.ends_with(" fall=0.25 (held)"), "{line}");
        present.rest(now, clock(now), 5, Home::Window(1), 0.5);
        let look = present
            .look(now, clock(now), &ground, Some(PIXEL), 2.0)
            .unwrap();
        assert!(present.open(now, &look, None));
        // (Where it is opening is told of by what opens it.)
        let line = says(&present, 0.2, None);
        assert_eq!(line, "present: opening design=6 on=session 1 for 0.2s");
    }
}
