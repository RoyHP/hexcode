//! On about one flight in two the sleigh lets a present go. Where there
//! is room for it a little way on, it is tossed from the pile behind the
//! driver: it goes up in an arc and comes down on the top edge of a
//! session's window, clear of the title and the buttons there. (The
//! sleigh flies lower than the tops of the windows nearly all its way, so
//! a present that only fell would never land on one.) Where there is no
//! such room it is not tossed: it drops, to the bottom edge of the app's
//! window. Either way it only goes on the way the sleigh is going, never
//! back, so where it comes to rest follows from where the sleigh was.
//! There it lies until it is clicked, when it opens and out comes what
//! is in it (see `gift`), or until its time is up. Up to `MOST` may be in the window at once, each
//! clear of the others; one let go while so many are there is not taken.
//! One that lies on the window of a session that is not shown just now
//! is kept, and is there again when its window is: it gives way to a new
//! one only when there would be more than `MOST` of them otherwise.
//!
//! Which flights let one go, how far along, and which of the six presents
//! it is are worked out from the seed and the hour, as everything else
//! about a flight is. Where it comes to rest is found again whenever it is
//! drawn, from where the windows are then: it stays with its window, and
//! never lies over anything that is read or clicked. The one exception is
//! a tag at the bottom of the window, which it may lie on: a click on the
//! present is the present's, and once it has been opened the tag is there
//! to be clicked as before.

mod art;
mod wiggle;

use std::time::{Duration, Instant};

use super::{Grounded, Moments, Next, chance};

pub use art::{DESIGNS, HEIGHT, WIDTH};
pub use wiggle::Pose;

/// How many flights in each one let a present go.
const SHARE: f64 = 0.5;
/// How many presents may be in the window at once: in the air, at rest
/// or opening. One let go while so many are there is not taken. (The
/// flights alone do not bring so many: one in two lets a present go, and
/// a present lies ten minutes. On the twenty-first and twenty-second of
/// December, when the sleigh comes every twenty and fifteen minutes (see
/// `eve`), one is gone before the next can come; on the twenty-third,
/// when it comes every ten, one may have another beside it; and on
/// Christmas Eve, when it comes every five, two. The rest is room to
/// spare.)
pub const MOST: usize = 5;
/// How far along its way the sleigh is when it lets go: somewhere between
/// these, which is while the pile is over the middle half of the window.
const LETS_GO: (f32, f32) = (0.4, 0.8);
/// Where on the sleigh it leaves from: the top-left corner of its room,
/// in the sleigh's art pixels. That is the top of the pile.
const PILE: (f32, f32) = (14.0, 9.0);
/// How far on it is carried the way the sleigh is going (which is always
/// to the right), in art pixels: where a plain toss brings it down.
const CARRY: f32 = 20.0;
/// How much further on than that a place on a window's edge may be, in
/// art pixels. With the carry that is three times the present's own
/// picture: less than the sleigh itself covers while the present is in
/// the air, so it is never thrown ahead of the sleigh. A place further on
/// is not reached for, and none behind where it left ever is.
const REACH: f32 = 40.0;
/// How far above the higher of where it leaves and where it lands one
/// goes that is tossed onto a window, in art pixels, and how fast it
/// falls, in points a second each second.
const RISE: f32 = 6.0;
const GRAVITY: f32 = 450.0;
/// The hops it settles with when it lands: how high each is, in art
/// pixels, and how long it takes, in seconds.
const HOPS: [(f32, f32); 2] = [(2.0, 0.24), (1.0, 0.14)];
/// How long it lies if nobody opens it, the last of which it fades. That
/// is by the clock on the wall, so that one left when the Mac was put to
/// sleep is not there still in the morning, and by the app's own time as
/// well, so that a clock set back does not keep it for ever: whichever
/// says it has lain longer.
pub const STAYS: Duration = Duration::from_secs(600);
const FADES: Duration = Duration::from_millis(800);
/// How long may pass between two looks at one in the air, and how long
/// one is in the air at the most with nowhere to be drawn. After that it
/// is simply at rest: it does not carry on from the middle of its fall.
const STALL: Duration = Duration::from_secs(1);
const LONGEST_FALL: Duration = Duration::from_secs(2);
/// How many flights either side are looked through for the nearest that
/// lets a present go. (It is one in two: the next is never far.)
const FAR: usize = 200;

/// What a flight lets go, and when.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drop {
    /// How far along its way the sleigh is then, from 0 to 1.
    pub along: f32,
    /// Which present, from 0.
    pub design: usize,
}

/// One flight: its hour, and which of the hour's it is.
type Flight = (i64, usize);

/// A number from 0 to 1 for one thing about a flight's present.
fn drawn(seed: u64, (hour, which): Flight, of: u64) -> f64 {
    chance(seed, hour, 20 + 4 * which as u64 + of)
}

/// Whether a flight lets a present go.
fn lets_go(seed: u64, flight: Flight) -> bool {
    drawn(seed, flight, 0) < SHARE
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
    /// What one of an hour's flights lets go, if it lets anything go.
    pub fn of(seed: u64, hour: i64, which: usize) -> Option<Drop> {
        lets_go(seed, (hour, which)).then(|| Self::sure(seed, hour, which))
    }

    /// What it would let go, whether or not it does: for tests, which ask
    /// for a flight with a present.
    pub fn sure(seed: u64, hour: i64, which: usize) -> Drop {
        let share = drawn(seed, (hour, which), 2) as f32;
        Drop {
            along: LETS_GO.0 + (LETS_GO.1 - LETS_GO.0) * share,
            design: design(seed, (hour, which)),
        }
    }
}

/// A present as it leaves the sleigh: which one, where the top-left
/// corner of its room is then (in physical pixels), and when that was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leaving {
    pub design: usize,
    pub from: (f32, f32),
    pub at: Instant,
}

impl Leaving {
    /// One let go by a sleigh whose own top-left corner is at `sleigh`.
    pub fn off(sleigh: (f32, f32), pixel: u32, design: usize, at: Instant) -> Leaving {
        let pixel = pixel as f32;
        Leaving {
            design,
            from: (sleigh.0 + PILE.0 * pixel, sleigh.1 + PILE.1 * pixel),
            at,
        }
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
/// bottom edge of the app's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Home {
    Window(u64),
    Floor,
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

/// The window as a present finds it: the edges there are to rest on, all
/// that it must keep clear of, and the sessions there are (a present on
/// the window of one that is no more is gone; on one that is only not up
/// just now, it waits out of sight).
///
/// One thing is apart from the rest: the tag under a window. At the
/// bottom a present does not keep clear of it but lies where it came
/// down, over the tag if that is where, in front of it; a click on it
/// opens it and leaves the tag to be clicked after. Everything else is
/// kept clear of everywhere.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ground {
    pub ledges: Vec<Ledge>,
    pub taken: Vec<Block>,
    /// What one at the bottom may lie on.
    pub lain_on: Vec<Block>,
    pub sessions: Vec<u64>,
}

impl Ground {
    /// The same, with one thing more to keep clear of if there is one:
    /// where a bird sits, for a present that is about to come down. (Once
    /// it has landed it is the bird that keeps clear of the present.)
    pub fn clear_of(&self, taken: impl IntoIterator<Item = Block>) -> Ground {
        let mut ground = self.clone();
        ground.taken.extend(taken);
        ground
    }

    fn ledge(&self, home: Home) -> Option<&Ledge> {
        self.ledges.iter().find(|ledge| ledge.home == home)
    }

    /// Whether what a present rested on is no more.
    fn gone(&self, home: Home) -> bool {
        matches!(home, Home::Window(session) if !self.sessions.contains(&session))
    }

    /// Where on an edge a present's picture may stand: its left side, on
    /// a whole pixel, as near to `wanted` as there is room, and between
    /// the two places of `within`. All of the picture's width is kept
    /// clear, and the present's height above the edge.
    fn room(&self, ledge: &Ledge, pixel: u32, wanted: f32, within: (f32, f32)) -> Option<f32> {
        let pixel = pixel as f32;
        let wide = WIDTH as f32 * pixel;
        let top = ledge.y - art::BOX_HEIGHT as f32 * pixel;
        let least = ledge.from.max(within.0).ceil();
        let most = (ledge.to - wide).min(within.1).floor();
        // (A place that is not a number is no place.)
        if !(most >= least && top >= 0.0 && wanted.is_finite()) {
            return None;
        }
        // (Half a pixel of slack: an edge is the top of a window that is
        // itself to be kept clear of, and the two meet.)
        let lain_on: &[Block] = if ledge.home == Home::Floor {
            &[]
        } else {
            &self.lain_on
        };
        let shut: Vec<(f32, f32)> = self
            .taken
            .iter()
            .chain(lain_on)
            .filter(|block| block.to.1 > top + 0.5 && block.from.1 < ledge.y - 0.5)
            .map(|block| (block.from.0 - wide, block.to.0))
            .collect();
        let open = |x: f32| {
            (least..=most).contains(&x) && !shut.iter().any(|(from, to)| x > *from && x < *to)
        };
        let wanted = wanted.clamp(least, most).round();
        let either_side = shut.iter().flat_map(|(from, to)| [from.floor(), to.ceil()]);
        std::iter::once(wanted)
            .chain(either_side)
            .filter(|x| open(*x))
            .min_by(|a, b| (a - wanted).abs().total_cmp(&(b - wanted).abs()))
    }

    /// Where a present that rests so far along its edge stands now: the
    /// top-left corner of its picture. That is where it came to rest, or
    /// if something has since come to be there (a title that grew), the
    /// nearest place on its edge with room. Nowhere, if its edge is not
    /// there or has no room at all.
    pub fn place(&self, home: Home, share: f32, pixel: u32) -> Option<(f32, f32)> {
        let size = pixel as f32;
        let wide = WIDTH as f32 * size;
        if let Home::Put(x, y) = home {
            let corner = (x as f32 - wide / 2.0, y as f32 - HEIGHT as f32 * size);
            return Some((corner.0.round(), corner.1.round()));
        }
        let ledge = self.ledge(home)?;
        let wanted = ledge.from + share * (ledge.to - ledge.from - wide);
        let x = self.room(ledge, pixel, wanted, (f32::MIN, f32::MAX))?;
        Some((x, ledge.y - HEIGHT as f32 * size))
    }

    /// How far along an edge a present rests whose picture stands at `x`.
    fn share(ledge: &Ledge, pixel: u32, x: f32) -> f32 {
        let span = ledge.to - ledge.from - WIDTH as f32 * pixel as f32;
        if span > 0.0 {
            ((x - ledge.from) / span).clamp(0.0, 1.0)
        } else {
            0.5
        }
    }

    /// Where a present comes to rest whose room's left side is at `from`
    /// when the sleigh lets it go: what it rests on, and how far along.
    ///
    /// It only ever goes on, the way the sleigh is going. A plain toss
    /// carries it `CARRY` on; a place on the top edge of a session's
    /// window is looked for from where it left to `REACH` beyond that,
    /// the nearest to the plain toss first, and that is where it is
    /// tossed. With no room there (no window is under it, or a title or
    /// the tags fill that stretch of the edge) it is not tossed at all:
    /// it falls to the bottom edge of the app's window, within the same
    /// stretch. Nowhere, if there is no room there either: then none is
    /// let go.
    pub fn landing(&self, from: f32, pixel: u32) -> Option<(Home, f32)> {
        let size = pixel as f32;
        let left = from - art::INSET.0 as f32 * size;
        let plain = left + CARRY * size;
        let within = (left, plain + REACH * size);
        let tossed = self
            .ledges
            .iter()
            .filter(|ledge| ledge.home != Home::Floor)
            .filter_map(|ledge| Some((ledge, self.room(ledge, pixel, plain, within)?)))
            .min_by(|a, b| (a.1 - plain).abs().total_cmp(&(b.1 - plain).abs()));
        let fallen = || {
            let floor = self.ledge(Home::Floor)?;
            Some((floor, self.room(floor, pixel, plain, within)?))
        };
        let (ledge, x) = tossed.or_else(fallen)?;
        Some((ledge.home, Self::share(ledge, pixel, x)))
    }
}

/// The way of a present through the air. One tossed onto a window goes up
/// from where it leaves to a little above the higher end and down to
/// where it lands; one that falls to the bottom only falls. Either
/// settles with a hop or two. In physical pixels and seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Path {
    from: (f32, f32),
    to: (f32, f32),
    top: f32,
    gravity: f32,
    up: f32,
    down: f32,
    pixel: f32,
}

impl Path {
    fn new(from: (f32, f32), to: (f32, f32), home: Home, pixel: u32, scale: f32) -> Path {
        let pixel = pixel as f32;
        let rise = if home == Home::Floor { 0.0 } else { RISE };
        // (Never above the window: what is up there cannot be seen.)
        let top = (from.1.min(to.1) - rise * pixel)
            .max(0.0)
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
            pixel,
        }
    }

    /// How long until it has landed, and until it lies still.
    fn lands(&self) -> f32 {
        self.up + self.down
    }

    fn takes(&self) -> f32 {
        self.lands() + HOPS.iter().map(|(_, secs)| secs).sum::<f32>()
    }

    /// Where its room's top-left corner is so long after it left, on a
    /// whole pixel.
    fn at(&self, after: f32) -> (f32, f32) {
        let after = after.max(0.0);
        let lands = self.lands();
        if after >= lands {
            // Each hop is a small arc of its own, straight up and down.
            let mut since = after - lands;
            for (high, secs) in HOPS {
                if since < secs {
                    let part = since / secs;
                    let hop = high * self.pixel * 4.0 * part * (1.0 - part);
                    return (self.to.0.round(), (self.to.1 - hop).round());
                }
                since -= secs;
            }
            return (self.to.0.round(), self.to.1.round());
        }
        let x = self.from.0 + (self.to.0 - self.from.0) * after / lands;
        let from_top = (after - self.up).abs();
        let y = self.top + self.gravity * from_top * from_top / 2.0;
        (x.round(), y.round())
    }
}

/// What of a present is shown: itself. (An opening one is drawn by what
/// opens it: see `gift::opening`.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    Whole,
}

/// How long one is opening, from the click: so long it keeps its place,
/// and draws nothing of its own.
fn opens() -> Duration {
    super::gift::opening::OPENING
}

fn colour(key: char) -> Option<[u8; 3]> {
    art::PALETTE
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, rgb)| *rgb)
}

/// A present as a picture, `WIDTH` by `HEIGHT` RGBA pixels, see-through
/// around it.
pub fn picture(design: usize, Shown::Whole: Shown) -> Vec<u8> {
    let design = design % DESIGNS;
    let mut rgba = vec![0u8; WIDTH * HEIGHT * 4];
    let mut put = |x: usize, y: usize, [r, g, b]: [u8; 3]| {
        rgba[(y * WIDTH + x) * 4..][..4].copy_from_slice(&[r, g, b, 0xff]);
    };
    for (y, row) in art::PRESENTS[design].iter().enumerate() {
        for (x, c) in row.chars().enumerate() {
            if let Some(rgb) = colour(c) {
                put(x + art::INSET.0, y + art::INSET.1, rgb);
            }
        }
    }
    rgba
}

/// The colour of a present's ribbon, which the burst it opens with takes.
pub fn ribbon(design: usize) -> [u8; 3] {
    colour(art::RIBBONS[design % DESIGNS]).unwrap_or([0xff; 3])
}

/// The part of its picture a present is drawn in: the first column and
/// row of it, and those after the last, in art pixels.
fn drawn_in(design: usize) -> (usize, usize, usize, usize) {
    let rows = &art::PRESENTS[design % DESIGNS];
    let solid = |x: usize, y: usize| rows[y].as_bytes()[x] != b'.';
    let columns: Vec<usize> = (0..art::BOX_WIDTH)
        .filter(|x| (0..art::BOX_HEIGHT).any(|y| solid(*x, y)))
        .collect();
    let top = (0..art::BOX_HEIGHT)
        .find(|y| (0..art::BOX_WIDTH).any(|x| solid(x, *y)))
        .unwrap_or(0);
    let left = columns.first().copied().unwrap_or(0);
    let right = columns.last().map_or(art::BOX_WIDTH, |last| last + 1);
    (
        art::INSET.0 + left,
        art::INSET.1 + top,
        art::INSET.0 + right,
        HEIGHT,
    )
}

/// What it looks like now: where the top-left corner of its picture is
/// and how large each of its pixels is (in physical pixels), which
/// present, what of it is shown and how strongly, and whether it is drawn
/// over everything (in the air, and as it opens) or lies in the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub x: f32,
    pub y: f32,
    pub pixel: u32,
    pub design: usize,
    pub shown: Shown,
    pub opacity: f32,
    pub over: bool,
    /// Which of the presents there are it is.
    pub of: u64,
    /// How it leans and glows (see `wiggle`).
    pub pose: Pose,
}

impl Look {
    /// The part of the window the present itself is drawn in.
    pub fn bounds(&self) -> Block {
        let (left, top, right, bottom) = drawn_in(self.design);
        let at = |x: usize, y: usize| {
            (
                self.x + (x as u32 * self.pixel) as f32,
                self.y + (y as u32 * self.pixel) as f32,
            )
        };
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
    /// In the air: where its room's corner was when it left, and when,
    /// by the app's time and by the clock on the wall (in seconds since
    /// 1970). For a still, how much of its fall it is kept at.
    Falling {
        from: (f32, f32),
        left: Instant,
        wall: f64,
        held: Option<f32>,
    },
    /// Lying there, since then by the app's time and by the clock.
    Resting { since: Instant, wall: f64 },
    /// Clicked: since when, and where its picture was. For a still, how
    /// far into its opening it is kept.
    Opening {
        since: Instant,
        at: (f32, f32),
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
    stage: Stage,
    /// When it was last looked at.
    looked: Instant,
    /// When it wiggles as it lies there.
    wiggle: wiggle::Wiggle,
}

/// The presents there are, the oldest first: none, or up to `MOST`.
#[derive(Default)]
pub struct Present {
    gifts: Vec<Gift>,
    /// How many there have been, to tell each from the others.
    given: u64,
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
            if gift.home == Home::Window(old) {
                gift.home = Home::Window(new);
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

    /// Where each present stands now, oldest first: its picture's
    /// top-left corner, as `Ground::place` finds it for one at rest or in
    /// the air (where it is to land), keeping clear of those before it as
    /// of everything else; where it was clicked, for one opening. None for
    /// one whose window is not up, or has no room left on its edge. So the
    /// first stays where it came to rest, and a later one gives way to an
    /// earlier where both cannot be (the windows were laid out again).
    fn places(&self, ground: &Ground, pixel: u32) -> Vec<Option<(f32, f32)>> {
        let mut around: Option<Ground> = None;
        let mut places = Vec::with_capacity(self.gifts.len());
        for gift in &self.gifts {
            let place = match gift.stage {
                Stage::Opening { at, .. } => Some(at),
                _ => around
                    .as_ref()
                    .unwrap_or(ground)
                    .place(gift.home, gift.share, pixel),
            };
            if let Some(place) = place
                && self.gifts.len() > 1
            {
                around
                    .get_or_insert_with(|| ground.clone())
                    .taken
                    .push(keeps(place, pixel));
            }
            places.push(place);
        }
        places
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

    /// The sleigh lets one go, at `wall` by the clock. It is not taken if
    /// `MOST` are to be seen already, or if there is nowhere for it to
    /// land clear of everything, those that are there among it: then
    /// there is none this flight. One that lies out of sight stays for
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
        let places = self.places(ground, pixel);
        let in_the_way = self.in_the_way(&places);
        if in_the_way.iter().filter(|seen| **seen).count() >= MOST {
            return false;
        }
        let mut around = ground.clone();
        around
            .taken
            .extend(places.iter().flatten().map(|place| keeps(*place, pixel)));
        let Some((home, share)) = around.landing(leaving.from.0, pixel) else {
            return false;
        };
        // (Fewer than `MOST` are to be seen, so where there are `MOST`
        // one of them is out of sight.)
        let mut seen = in_the_way;
        while self.gifts.len() >= MOST
            && let Some(oldest) = seen.iter().position(|seen| !seen)
        {
            self.gifts.remove(oldest);
            seen.remove(oldest);
        }
        self.given += 1;
        self.gifts.push(Gift {
            serial: self.given,
            design: leaving.design % DESIGNS,
            home,
            share,
            stage: Stage::Falling {
                from: leaving.from,
                left: leaving.at,
                wall,
                held: held.map(|part| part.clamp(0.0, 1.0)),
            },
            looked: leaving.at,
            wiggle: wiggle::Wiggle::new(self.given, wall),
        });
        true
    }

    /// For tests: one lying there from now, so far along its edge (or the
    /// nearest place to that with room), in place of any there are.
    pub fn rest(&mut self, now: Instant, wall: f64, design: usize, home: Home, share: f32) {
        self.gifts.clear();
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
        if self.gifts.len() >= MOST {
            self.gifts.remove(0);
        }
        self.lay(now, wall, design, home, share);
        let placed = self.places(ground, pixel).last().copied().flatten();
        if placed.is_none() {
            self.gifts = before;
        }
        placed.is_some()
    }

    fn lay(&mut self, now: Instant, wall: f64, design: usize, home: Home, share: f32) {
        self.given += 1;
        self.gifts.push(Gift {
            serial: self.given,
            design: design % DESIGNS,
            home,
            share: share.clamp(0.0, 1.0),
            stage: Stage::Resting { since: now, wall },
            looked: now,
            // (Put there by a test: its wiggles are the same each run.)
            wiggle: wiggle::Wiggle::new(self.given, 0.0),
        });
    }

    /// For tests: have them lain there that much longer than they have.
    pub fn age(&mut self, by: Duration) {
        for gift in &mut self.gifts {
            if let Stage::Resting { wall, .. } = &mut gift.stage {
                *wall -= by.as_secs_f64();
            }
        }
    }

    /// Take them away.
    pub fn clear(&mut self) {
        self.gifts.clear();
    }

    /// How long the fall of the one last let go takes from leaving to
    /// lying still, while it is in the air and has somewhere to land.
    pub fn falls_for(&self, ground: &Ground, pixel: u32, scale: f32) -> Option<Duration> {
        let places = self.places(ground, pixel);
        let (gift, place) = self.gifts.iter().zip(places).next_back()?;
        let Stage::Falling { from, .. } = gift.stage else {
            return None;
        };
        let to = lands_at(place?, pixel);
        Some(Duration::from_secs_f32(
            Path::new(from, to, gift.home, pixel, scale).takes(),
        ))
    }

    /// Let time pass. `grounded` is why the sleigh cannot fly now, if it
    /// cannot, and what keeps it down does for the presents too: out of
    /// season or with the snow off they are gone at once; while the window
    /// cannot be seen or is too small for them, nothing is asked for, and
    /// one that was in the air then is simply at rest afterwards. One is
    /// gone as well when the session whose window it was on is no more,
    /// and when its time is up, which goes by the clock on the wall
    /// (`wall`, in seconds since 1970) as well as by the app's own time.
    /// `pixel` is how large each of their pixels is in this window, as the
    /// sleigh's are. Each goes its own way: what is asked for is what the
    /// one that asks soonest asks.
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
        // that one goes.
        if let (Some(pixel), Some(places)) = (seen, &places) {
            for (gift, place) in self.gifts.iter_mut().zip(places).skip(1) {
                let (Some((x, _)), Some(ledge)) = (place, ground.ledge(gift.home)) else {
                    continue;
                };
                let alone = ground.place(gift.home, gift.share, pixel);
                if matches!(gift.stage, Stage::Resting { .. }) && alone.map(|at| at.0) != Some(*x) {
                    gift.share = Ground::share(ledge, pixel, *x);
                }
            }
        }
        let mut next = Next::Nothing;
        let mut kept = Vec::with_capacity(self.gifts.len());
        for (index, gift) in self.gifts.iter_mut().enumerate() {
            let place = seen.zip(places.as_ref().and_then(|places| places[index]));
            let (stays, wants) = gift.tend(now, wall, grounded.is_none(), place, scale);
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
                    held,
                };
                true
            }
            _ => false,
        }
    }

    /// Whether there are any, where and what each is doing, in a line, for
    /// diagnostics. Places and sizes are in points: of each present as it
    /// is drawn, and the middle of that, which is where to click it. One
    /// is told of as it always was ("present: resting ..."); several, each
    /// so, after how many there are ("presents: 2: resting ...; falling
    /// ...").
    pub fn describe(
        &self,
        now: Instant,
        wall: f64,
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
            .map(|(index, gift)| {
                let place = places.as_ref().and_then(|places| places[index]);
                gift.describe(now, wall, grounded, ground, seen.zip(place), scale)
            })
            .collect();
        match each.len() {
            0 => "present: none".to_owned(),
            1 => format!("present: {}", each[0]),
            count => format!("presents: {count}: {}", each.join("; ")),
        }
    }
}

/// The part of the window a present whose picture stands at `place`
/// keeps another from: all its picture's width and its box's height, and
/// a pixel more either side, so that two never touch.
fn keeps(place: (f32, f32), pixel: u32) -> Block {
    let pixel = pixel as f32;
    Block {
        from: (
            place.0 - pixel,
            place.1 + (HEIGHT - art::BOX_HEIGHT) as f32 * pixel,
        ),
        to: (
            place.0 + (WIDTH + 1) as f32 * pixel,
            place.1 + HEIGHT as f32 * pixel,
        ),
    }
}

impl Gift {
    /// Let its time pass, `place` being where it stands now and how large
    /// its pixels are, if it can be seen and has somewhere to be, and
    /// `seen` whether the window can be seen. Returns whether it is still
    /// there, and what it asks for (see `Present::tend`).
    fn tend(
        &mut self,
        now: Instant,
        wall: f64,
        seen: bool,
        place: Option<(u32, (f32, f32))>,
        scale: f32,
    ) -> (bool, Next) {
        let stalled = now.saturating_duration_since(self.looked) > STALL;
        self.looked = now;
        if let Stage::Falling {
            from,
            left,
            wall: left_wall,
            held,
        } = self.stage
        {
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
                    let to = lands_at(place, pixel);
                    let path = Path::new(from, to, self.home, pixel, scale);
                    let takes = Duration::from_secs_f32(path.takes());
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
            Stage::Resting { .. } if !seen => (true, Next::Nothing),
            Stage::Resting { .. } if left <= FADES => (true, Next::Flying),
            // (Woken for its wiggles too, where it is to be seen.)
            Stage::Resting { since, .. } => {
                let fades = now + left - FADES;
                let wiggle = place.and_then(|_| self.wiggle.due(since, now, fades));
                (true, Next::At(wiggle.map_or(fades, |at| at.min(fades))))
            }
            Stage::Opening { held: Some(_), .. } if seen => (true, Next::Nothing),
            Stage::Opening { since, .. }
                if seen && now.saturating_duration_since(since) < opens() =>
            {
                (true, Next::Flying)
            }
            Stage::Opening { .. } => (false, Next::Nothing),
        }
    }

    /// What to draw of it, standing at `place`, if it has somewhere to be.
    fn look(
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
            design: self.design,
            shown,
            opacity,
            over,
            of: self.serial,
            pose: Pose::BARE,
        };
        match self.stage {
            Stage::Falling {
                from, left, held, ..
            } => {
                let place = place?;
                let to = lands_at(place, pixel);
                let path = Path::new(from, to, self.home, pixel, scale);
                let after = match held {
                    Some(part) => part * path.takes(),
                    None => now.saturating_duration_since(left).as_secs_f32(),
                };
                let (x, y) = path.at(after);
                // (Its picture is as far from its room's corner on the
                // way as it is at rest.)
                let corner = (x - (to.0 - place.0), y - (to.1 - place.1));
                Some(look(corner, Shown::Whole, 1.0, true))
            }
            Stage::Resting { since, wall: then } => {
                let left = STAYS.saturating_sub(lain(since, then, now, wall));
                let opacity = (left.as_secs_f32() / FADES.as_secs_f32()).clamp(0.0, 1.0);
                let fades = now + left.saturating_sub(FADES);
                Some(Look {
                    pose: self.wiggle.pose(since, now, fades),
                    ..look(place?, Shown::Whole, opacity, false)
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
        let doing = match self.stage {
            Stage::Falling { .. } => "falling",
            Stage::Resting { .. } => "resting",
            Stage::Opening { .. } => "opening",
        };
        let on = match self.home {
            Home::Window(session) => format!("session {session}"),
            Home::Floor => "the bottom".to_owned(),
            Home::Put(..) => "nothing".to_owned(),
        };
        let mut line = format!("{doing} design={} on={on}", self.design + 1);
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
            None if ground.ledge(self.home).is_none() => {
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
            Stage::Falling { left, .. } => {
                let after = now.saturating_duration_since(left).as_secs_f32();
                line.push_str(&format!(" falling for {after:.1}s"));
            }
            Stage::Resting { since, wall: then } => {
                let left = STAYS.saturating_sub(lain(since, then, now, wall));
                if look.is_some() {
                    let fades = now + left.saturating_sub(FADES);
                    line.push_str(&self.wiggle.describe(since, now, fades));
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

/// Where a present's own room is when its picture stands at `place`.
fn lands_at(place: (f32, f32), pixel: u32) -> (f32, f32) {
    let pixel = pixel as f32;
    (
        place.0 + art::INSET.0 as f32 * pixel,
        place.1 + art::INSET.1 as f32 * pixel,
    )
}

#[cfg(test)]
mod tests {
    use super::super::{CROSSING, SEED, Santa, Wall, Way};
    use super::*;

    /// A window of 1300 by 800 points at two pixels to a point, where the
    /// sleigh's pixels (and a present's) are six of the screen's.
    const WINDOW: (u32, u32) = (2600, 1600);
    const PIXEL: u32 = 6;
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

    /// The window as it is with one session up: a title bar, the stack's
    /// column at the left with its button, and one session's window with
    /// its title at the left above it, tags at the right, its close
    /// button on its corner, and under it the one tag that is there.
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
            taken: vec![
                // The title bar.
                block((0.0, 0.0), (2600.0, 56.0)),
                // The stack: its previews, and the button under them.
                block((64.0, 180.0), (380.0, 400.0)),
                block((64.0, 480.0), (380.0, 548.0)),
                // The window, and its title: two words of it.
                block((400.0, 118.0), (2560.0, 1536.0)),
                block((410.0, 74.0), (500.0, 104.0)),
                block((516.0, 74.0), (620.0, 104.0)),
                // The close button on the window's corner.
                block((2538.0, 96.0), (2582.0, 140.0)),
                // The tags above the window.
                block((1900.0, 74.0), (2090.0, 104.0)),
                block((2102.0, 74.0), (2300.0, 104.0)),
                block((2312.0, 74.0), (2510.0, 104.0)),
            ],
            lain_on: vec![UNDER],
            sessions: vec![1],
        }
    }

    /// The tag under the window in `one_window`.
    const UNDER: Block = Block {
        from: (412.0, 1550.0),
        to: (602.0, 1580.0),
    };

    /// The same with no session at all.
    fn no_window() -> Ground {
        let mut ground = one_window();
        ground.ledges.remove(0);
        ground.taken.truncate(1);
        ground.taken.push(block((64.0, 140.0), (380.0, 208.0)));
        ground.lain_on.clear();
        ground.sessions.clear();
        ground
    }

    /// Where a present comes to rest that leaves the sleigh with its
    /// room's left side at `from`: what on, and its picture's corner.
    fn comes_down(ground: &Ground, from: f32) -> Option<(Home, (f32, f32))> {
        let (home, share) = ground.landing(from, PIXEL)?;
        Some((home, ground.place(home, share, PIXEL)?))
    }

    /// The part of the window a present at rest takes up: all of its
    /// picture's width, and its own height.
    fn stands_in((x, y): (f32, f32)) -> Block {
        let high = ((HEIGHT - art::BOX_HEIGHT) as u32 * PIXEL) as f32;
        block(
            (x, y + high),
            (
                x + (WIDTH as u32 * PIXEL) as f32,
                y + (HEIGHT as u32 * PIXEL) as f32,
            ),
        )
    }

    fn meet(a: &Block, b: &Block) -> bool {
        a.from.0 < b.to.0 && b.from.0 < a.to.0 && a.from.1 < b.to.1 && b.from.1 < a.to.1
    }

    /// A present let go by a sleigh with its corner there.
    fn leaving(sleigh: (f32, f32), design: usize, at: Instant) -> Leaving {
        Leaving::off(sleigh, PIXEL, design, at)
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
    fn about_one_flight_in_two_lets_a_present_go_and_always_the_same_ones() {
        let (mut all, mut with) = (0, 0);
        let mut alongs = Vec::new();
        for (hour, which) in flights(20_000) {
            all += 1;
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
        let share = f64::from(with) / f64::from(all);
        assert!((0.49..=0.51).contains(&share), "{share}");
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
            let sleigh = way.place(along, WINDOW, PIXEL);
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
        // Some thirty thousand presents: each of the six a sixth of them,
        // near enough.
        assert!(all > 28_000, "{all}");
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

    /// Whether a present standing there is over anything it must keep
    /// clear of: at the bottom the tag under a window is not such a thing.
    fn over(ground: &Ground, home: Home, place: (f32, f32)) -> bool {
        let stands = stands_in(place);
        let lain_on = ground.lain_on.iter().filter(|_| home != Home::Floor);
        let mut all = ground.taken.iter().chain(lain_on);
        all.any(|taken| meet(taken, &stands))
    }

    const TOP: f32 = 118.0 - 60.0;
    const BOTTOM: f32 = 1600.0 - 60.0;

    #[test]
    fn onto_a_window_it_is_tossed_from_the_pile_in_an_arc_on_whole_pixels() {
        let now = Instant::now();
        let ground = one_window();
        // The sleigh is half way up the window, as it is in mid-flight:
        // far below the top of the session's window.
        let sleigh = (900.0, 640.0);
        let left = leaving(sleigh, 2, now);
        assert_eq!(left.from, (900.0 + 14.0 * 6.0, 640.0 + 9.0 * 6.0));
        let mut present = Present::default();
        assert!(present.let_go(left, clock(now), &ground, PIXEL, None));
        // It starts where the pile is, over everything.
        let look = |present: &Present, after: f64| seen(present, &ground, now + secs(after));
        let start = look(&present, 0.0).unwrap();
        let inset = (
            (art::INSET.0 as u32 * PIXEL) as f32,
            (art::INSET.1 as u32 * PIXEL) as f32,
        );
        assert_eq!((start.x + inset.0, start.y + inset.1), left.from);
        assert!(start.over && start.shown == Shown::Whole && start.opacity == 1.0);
        assert_eq!((start.design, start.pixel), (2, PIXEL));
        // Where it comes to rest: on the window's top edge, carried on
        // the way the sleigh was going.
        let takes = present.falls_for(&ground, PIXEL, 2.0).unwrap();
        let takes = takes.as_secs_f64();
        assert!((1.0..=2.5).contains(&takes), "{takes}");
        let end = look(&present, takes).unwrap();
        assert_eq!(end.y, TOP);
        assert_eq!(end.x - start.x, CARRY * 6.0);
        // On the way it is on whole pixels, goes steadily the sleigh's
        // way, rises to a little above where it will lie and no higher
        // than the window's top, and then only falls until it lands.
        let mut was = start;
        let mut highest = start.y;
        let mut falling = false;
        let steps = (takes * 120.0) as usize;
        let landed = takes - f64::from(HOPS[0].1 + HOPS[1].1);
        for step in 1..=steps {
            let after = takes * step as f64 / steps as f64;
            let now = look(&present, after).unwrap();
            assert_eq!((now.x.fract(), now.y.fract()), (0.0, 0.0));
            assert!(now.x >= was.x && now.x - was.x <= 3.0, "{was:?} {now:?}");
            assert!(now.over);
            if after < landed {
                falling |= now.y > was.y;
                assert!(!falling || now.y >= was.y, "up again at {after}");
                assert!((now.y - was.y).abs() <= 12.0, "{was:?} {now:?}");
            } else {
                // The hops it settles with: never below the edge, and
                // no higher than two of its pixels.
                assert!((TOP - 12.0..=TOP).contains(&now.y), "{now:?}");
                assert_eq!(now.x, end.x);
            }
            highest = highest.min(now.y);
            was = now;
        }
        assert!(falling);
        assert_eq!(highest, TOP - RISE * 6.0);
        assert!(highest + inset.1 >= 0.0);
        // It hops when it lands: off the edge a moment after, and back.
        let hop = look(&present, landed + f64::from(HOPS[0].1) / 2.0).unwrap();
        assert_eq!(hop.y, TOP - 12.0);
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
    }

    #[test]
    fn with_no_room_on_a_window_it_is_not_tossed_but_drops_to_the_bottom() {
        let now = Instant::now();
        let left = leaving((900.0, 640.0), 2, now);
        // Two windows like that: one with no session at all, and one
        // whose session has a title that fills the strip above it.
        let mut full = one_window();
        full.taken.push(block((410.0, 74.0), (2560.0, 104.0)));
        for ground in [no_window(), full] {
            let mut present = Present::default();
            assert!(present.let_go(left, clock(now), &ground, PIXEL, None));
            let takes = present.falls_for(&ground, PIXEL, 2.0).unwrap();
            let takes = takes.as_secs_f64();
            assert!((1.0..=2.5).contains(&takes), "{takes}");
            let look = |after: f64| seen(&present, &ground, now + secs(after)).unwrap();
            // It starts at the pile and ends at the bottom, under where
            // a plain toss would have brought it: the little way on that
            // the sleigh's own going gives it.
            let (start, end) = (look(0.0), look(takes));
            assert_eq!((start.x + 24.0, start.y + 12.0), left.from);
            assert_eq!((end.x, end.y), (start.x + CARRY * 6.0, BOTTOM));
            // On the way it never goes up: it only falls, steadily on,
            // on whole pixels, over everything; and then it hops.
            let landed = takes - f64::from(HOPS[0].1 + HOPS[1].1);
            let steps = (takes * 120.0) as usize;
            let mut was = start;
            for step in 1..=steps {
                let after = takes * step as f64 / steps as f64;
                let now = look(after);
                assert_eq!((now.x.fract(), now.y.fract()), (0.0, 0.0));
                assert!(now.x >= was.x && now.x - was.x <= 3.0, "{was:?} {now:?}");
                assert!(now.over);
                if after < landed {
                    assert!(now.y >= was.y, "up at {after}: {was:?} {now:?}");
                } else {
                    assert!((BOTTOM - 12.0..=BOTTOM).contains(&now.y), "{now:?}");
                }
                was = now;
            }
            let hop = look(landed + f64::from(HOPS[0].1) / 2.0);
            assert_eq!(hop.y, BOTTOM - 12.0);
            // Then it lies there, in the window, for its ten minutes.
            let next = tended(&mut present, &ground, now + secs(takes + 0.01));
            assert!(matches!(next, Next::At(_)), "{next:?}");
            let rest = seen(&present, &ground, now + secs(takes + 0.01)).unwrap();
            assert!(!rest.over);
            assert_eq!((rest.x, rest.y), (end.x, end.y));
        }
    }

    #[test]
    fn it_only_goes_on_the_way_the_sleigh_is_going_and_no_further_than_a_toss_reaches() {
        let ground = one_window();
        // (A present whose room's left side is at `from` when it leaves
        // has its picture's 24 to the left of that; a plain toss brings
        // it down 120 on, and it reaches for room 240 beyond that.)
        // The edge is clear ahead: where a plain toss brings it.
        let down = |from: f32| comes_down(&ground, from);
        assert_eq!(down(1224.0), Some((Home::Window(1), (1320.0, TOP))));
        // The title is where a plain toss would bring it: on to the end
        // of the title, which is within reach.
        assert_eq!(down(324.0), Some((Home::Window(1), (620.0, TOP))));
        // From further back the end of the title is out of reach: it is
        // not tossed, and drops to the bottom under where it was going.
        assert_eq!(down(224.0), Some((Home::Floor, (320.0, BOTTOM))));
        // The tags are where a plain toss would bring it, and there is
        // room short of them, ahead of where it left: a shorter toss.
        assert_eq!(down(1724.0), Some((Home::Window(1), (1780.0, TOP))));
        // The same room is behind where it leaves: it never goes back
        // for it, however near. It drops.
        assert_eq!(down(1824.0), Some((Home::Floor, (1920.0, BOTTOM))));
        // Wherever the sleigh lets go, then: never behind where it left,
        // never further on than a toss reaches, on a whole pixel, clear
        // of everything; on the window's edge at the place nearest a
        // plain toss, and at the bottom only when the edge has no room
        // within reach at all.
        let free =
            |x: f32| (420.0..=2420.0).contains(&x) && !over(&ground, Home::Window(1), (x, TOP));
        let (mut tossed, mut dropped, mut places) = (0, 0, std::collections::HashSet::new());
        for from in (0..2600).step_by(7) {
            let (from, left) = (from as f32, from as f32 - 24.0);
            let Some((home, place)) = down(from) else {
                // (Only past the end of the bottom edge is there nowhere.)
                assert!(left > 2460.0, "{from}");
                continue;
            };
            assert!(
                (left..=left + 360.0).contains(&place.0),
                "{from}: {place:?}"
            );
            assert_eq!((place.0.fract(), place.1.fract()), (0.0, 0.0));
            assert!(!over(&ground, home, place), "{from}: {place:?}");
            places.insert(place.0 as i32);
            let mut reach = (0..=360).map(|on| left.ceil() + on as f32);
            let off = (place.0 - (left + 120.0)).abs();
            match home {
                Home::Window(_) => {
                    tossed += 1;
                    assert_eq!(place.1, TOP);
                    let nearer = |x: &f32| free(*x) && (x - (left + 120.0)).abs() < off;
                    assert_eq!(reach.find(nearer), None, "{from}: {place:?}");
                }
                _ => {
                    dropped += 1;
                    // (Under where a plain toss would bring it, as far
                    // as the bottom edge goes.)
                    let under = (left + 120.0).clamp(20.0, 2460.0);
                    assert_eq!(place, (under, BOTTOM));
                    assert_eq!(reach.find(|x| free(*x)), None, "{from}");
                }
            }
        }
        assert!(tossed > 100 && dropped > 100, "{tossed} {dropped}");
        // Where it comes to rest follows from where the sleigh was: not
        // the same few places again and again.
        assert!(places.len() > 200, "{}", places.len());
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
        assert_eq!(down(1024.0), Some((Home::Window(1), (1120.0, TOP))));
        assert_eq!(down(1174.0), Some((Home::Window(1), (1260.0, TOP))));
        assert_eq!(down(1324.0), Some((Home::Window(2), (1450.0, TOP))));
        // With no room on the edge and none at the bottom either, there
        // is nowhere: then no present is let go.
        let mut full = one_window();
        full.taken.push(block((410.0, 74.0), (2560.0, 104.0)));
        assert_eq!(
            comes_down(&full, 1224.0),
            Some((Home::Floor, (1320.0, BOTTOM)))
        );
        full.taken.push(block((0.0, 1560.0), (2600.0, 1600.0)));
        assert_eq!(full.landing(1224.0, PIXEL), None);
        let mut present = Present::default();
        assert!(!let_go(&mut present, &full, 0, Instant::now()));
        assert!(!present.lies());
        // A window whose edge is too near the top of the app's window
        // for a present has no room on it: it drops.
        let mut low = one_window();
        low.ledges[0].y = 40.0;
        assert_eq!(
            comes_down(&low, 1224.0),
            Some((Home::Floor, (1320.0, BOTTOM)))
        );
        // Past the end of the bottom edge (the app's window has round
        // corners) there is nowhere, and it is not brought back; nor is
        // there anywhere for one that leaves from no place at all.
        assert_eq!(no_window().landing(2524.0, PIXEL), None);
        assert_eq!(ground.landing(f32::NAN, PIXEL), None);
        assert_eq!(ground.landing(f32::INFINITY, PIXEL), None);
    }

    #[test]
    fn it_never_comes_to_rest_over_a_title_a_tag_a_button_or_a_window() {
        // Titles, tags and buttons anywhere at all above the window, and
        // things at the bottom too: wherever it leaves from, where it
        // comes to rest is clear of all of them, and ahead.
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut chance = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 40) as f32 / (1u64 << 24) as f32
        };
        let (mut tossed, mut dropped, mut nowhere) = (0, 0, 0);
        for _ in 0..600 {
            let mut ground = one_window();
            for _ in 0..4 {
                let (x, wide) = (400.0 + 2100.0 * chance(), 20.0 + 500.0 * chance());
                ground.taken.push(block((x, 70.0), (x + wide, 110.0)));
            }
            for _ in 0..2 {
                let (x, wide) = (2500.0 * chance(), 20.0 + 700.0 * chance());
                ground.taken.push(block((x, 1550.0), (x + wide, 1590.0)));
            }
            let from = 2500.0 * chance();
            match comes_down(&ground, from) {
                Some((home, place)) => {
                    assert!(!over(&ground, home, place), "{place:?} is over something");
                    assert!((from - 24.0..=from + 336.0).contains(&place.0));
                    match home {
                        Home::Floor => dropped += 1,
                        _ => tossed += 1,
                    }
                }
                None => nowhere += 1,
            }
        }
        assert!(tossed > 100 && dropped > 50 && nowhere > 5);
    }

    #[test]
    fn at_the_bottom_it_may_lie_on_the_tag_under_a_window_and_on_nothing_else() {
        // A session whose title leaves no room above its window: what the
        // sleigh lets go over it drops into the strip under the window,
        // where the tag is that belongs to what is typed there.
        let mut ground = one_window();
        ground.taken.push(block((410.0, 74.0), (2560.0, 104.0)));
        // Let go so as to come down right on the tag, it lies right
        // there, over it: it is not moved aside.
        let (home, place) = comes_down(&ground, 404.0).unwrap();
        assert_eq!((home, place), (Home::Floor, (500.0, BOTTOM)));
        let on = |place: (f32, f32)| {
            let Block { from, to } = stands_in(place);
            // (Of its picture, the part a present is drawn in at most.)
            let drawn = block((from.0 + 24.0, from.1), (to.0 - 24.0, to.1));
            meet(&UNDER, &drawn)
        };
        assert!(on(place));
        // Half on it, half on it.
        let (_, place) = comes_down(&ground, 444.0).unwrap();
        assert_eq!(place, (540.0, BOTTOM));
        assert!(on(place) && stands_in(place).to.0 > UNDER.to.0);
        // Anything else at the bottom is kept clear of: a button of the
        // stack's that reaches down there, and a tag that is not that
        // one. It comes down beyond them, if that is within reach.
        ground.taken.push(block((64.0, 1500.0), (380.0, 1568.0)));
        ground.taken.push(block((1000.0, 1550.0), (1200.0, 1580.0)));
        assert_eq!(
            comes_down(&ground, 174.0),
            Some((Home::Floor, (380.0, BOTTOM)))
        );
        assert_eq!(
            comes_down(&ground, 974.0),
            Some((Home::Floor, (1200.0, BOTTOM)))
        );
        // On a window's edge nothing is lain on, a tag of that kind
        // neither.
        let mut ground = one_window();
        ground.lain_on.push(block((1000.0, 74.0), (1200.0, 104.0)));
        assert_eq!(
            comes_down(&ground, 974.0),
            Some((Home::Window(1), (1200.0, TOP)))
        );
        // One at rest is placed again on every frame, and stays on the
        // tag: it is not moved off it then either.
        let now = Instant::now();
        let mut present = Present::default();
        present.rest(now, clock(now), 0, Home::Floor, 480.0 / 2440.0);
        let lies = seen(&present, &one_window(), now).unwrap();
        assert_eq!((lies.x, lies.y), (500.0, BOTTOM));
        assert!(on((lies.x, lies.y)));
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
        let was = look(&present, &ground).unwrap();
        assert_eq!((was.x, was.y), (420.0 + 1000.0, TOP));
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
        ground.taken[3] = block((400.0, 150.0), (1760.0, 1500.0));
        ground.taken.truncate(7);
        let moved = look(&present, &ground).unwrap();
        assert_eq!((moved.x, moved.y), (420.0 + 600.0, 150.0 - 60.0));
        // A title that grows to where it stands moves it aside, to the
        // nearest place on the edge with room, however far that is: not
        // over the title, and not out of sight while there is room.
        let mut ground = one_window();
        ground.taken.push(block((620.0, 74.0), (1500.0, 104.0)));
        assert_eq!(look(&present, &ground).map(|look| look.x), Some(1500.0));
        ground.taken.push(block((1500.0, 74.0), (1700.0, 104.0)));
        assert_eq!(look(&present, &ground).map(|look| look.x), Some(1700.0));
        // When the title is short again it is back where it came down.
        assert_eq!(look(&present, &one_window()), Some(was));
        // One that leaves no room on the edge at all puts it out of
        // sight: it is not drawn and cannot be clicked, and it is still
        // there when there is room again.
        ground.taken.push(block((1700.0, 74.0), (1800.0, 104.0)));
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

    /// Each of the presents drawn stands clear of the others and of all
    /// that is to be kept clear of.
    fn all_clear(ground: &Ground, looks: &[Look]) {
        for (index, look) in looks.iter().enumerate() {
            assert!(!look.over);
            let stands = stands_in((look.x, look.y));
            for block in &ground.taken {
                assert!(!meet(&stands, block), "{look:?} {block:?}");
            }
            for other in &looks[index + 1..] {
                let theirs = stands_in((other.x, other.y));
                assert!(!meet(&stands, &theirs), "{look:?} {other:?}");
            }
        }
    }

    #[test]
    fn up_to_five_are_there_at_once_clear_of_each_other_and_one_out_of_sight_gives_way() {
        let now = Instant::now();
        let ground = one_window();
        let mut present = Present::default();
        assert!(!present.lies());
        let designs = |present: &Present, ground: &Ground, at: Instant| -> Vec<usize> {
            let looks = present.looks(at, clock(at), ground, Some(PIXEL), 2.0);
            looks.iter().map(|look| look.design).collect()
        };
        // Let go one after another, as five flights would, three over one
        // place and two over another: each is taken while fewer than five
        // are there.
        let over = [900.0, 900.0, 900.0, 1500.0, 1500.0];
        for (index, sleigh) in over.into_iter().enumerate() {
            let at = now + secs(index as f64 * 0.4);
            let taken = let_go_over(&mut present, &ground, sleigh, index + 1, at);
            assert!(taken, "{index}");
            assert_eq!(present.each().count(), index + 1);
        }
        assert_eq!(MOST, 5);
        // In the air, five are as many as there may be: another flight's
        // is not taken, though it is let go where there is room for it
        // (it is taken there further down, once one of the five is gone).
        const ELSEWHERE: f32 = 400.0;
        let another = |present: &mut Present, design: usize, at: Instant| {
            let_go_over(present, &ground, ELSEWHERE, design, at)
        };
        assert!(!another(&mut present, 0, now + secs(2.0)));
        // Nor while they lie there to be seen. Each lies clear of the
        // others and of all else, the first where it came down: on the
        // window's edge while there is room in reach, and then at the
        // bottom.
        let later = now + secs(5.0);
        let next = tended(&mut present, &ground, later);
        assert!(matches!(next, Next::At(_)), "{next:?}");
        assert!(!another(&mut present, 0, later));
        let looks = present.looks(later, clock(later), &ground, Some(PIXEL), 2.0);
        assert_eq!(designs(&present, &ground, later), [1, 2, 3, 4, 5]);
        let from = 900.0 + PILE.0 * PIXEL as f32;
        let alone = comes_down(&ground, from).unwrap().1;
        assert_eq!((looks[0].x, looks[0].y), alone);
        let heights: Vec<f32> = looks.iter().map(|look| look.y).collect();
        assert_eq!(heights, [TOP, TOP, BOTTOM, TOP, BOTTOM]);
        all_clear(&ground, &looks);
        // Nor while one of them is opening; once it is gone, the next is.
        assert!(present.open(later, &looks[1], None));
        assert!(!another(&mut present, 0, later));
        let again = later + secs(5.0);
        tended(&mut present, &ground, again);
        assert_eq!(present.each().count(), 4);
        // Those that came after it stay where they were.
        let stays = present.looks(again, clock(again), &ground, Some(PIXEL), 2.0);
        let stood = |look: &Look| (look.design, look.x, look.y);
        let were: Vec<_> = looks.iter().map(stood).filter(|at| at.0 != 2).collect();
        assert_eq!(stays.iter().map(stood).collect::<Vec<_>>(), were);
        assert!(another(&mut present, 0, again));
        let landed = again + secs(5.0);
        tended(&mut present, &ground, landed);
        assert_eq!(designs(&present, &ground, landed), [1, 3, 4, 5, 0]);
        let looks = present.looks(landed, clock(landed), &ground, Some(PIXEL), 2.0);
        all_clear(&ground, &looks);
        // And that is five again: none more.
        assert!(!let_go_over(&mut present, &ground, 1200.0, 2, landed));
        // Each goes when its own ten minutes are up. (Not seen all the
        // way down, each has lain there since it was let go: 0.4 seconds
        // after the one before it.)
        for (after, left) in [
            (0.2, vec![3, 4, 5, 0]),
            (1.0, vec![4, 5, 0]),
            (1.4, vec![5, 0]),
            (4.0, vec![0]),
        ] {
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
        // Nor for the next three: there is room for five. (Two of them
        // come down at the bottom of the window, which is there whichever
        // session is shown.)
        let mut at = landed;
        for design in [5, 2, 3] {
            assert!(let_go(&mut present, &away, design, at), "{design}");
            at += secs(5.0);
            tended(&mut present, &away, at);
        }
        assert_eq!(present.each().count(), MOST);
        assert_eq!(designs(&present, &away, at), [4, 5, 2, 3]);
        assert_eq!(designs(&present, &back, at), [1, 2, 3]);
        let floor = present.looks(at, clock(at), &back, Some(PIXEL), 2.0);
        assert_eq!([floor[1].y, floor[2].y], [BOTTOM, BOTTOM]);
        // It is not thrown away for a present that has nowhere to land
        // itself: a fifth let go over the same place, where two lie on
        // the window's edge and two at the bottom, is not taken.
        assert!(!let_go(&mut present, &away, 0, at));
        assert_eq!(present.each().count(), MOST);
        assert_eq!(designs(&present, &back, at), [1, 2, 3]);
        // It gives way only when its place is needed: with five there
        // already, one more that has somewhere to land is taken while
        // fewer than five are to be seen, and the one out of sight goes
        // for it.
        assert!(let_go_over(&mut present, &away, 1500.0, 0, at));
        let sixth = at + secs(5.0);
        tended(&mut present, &away, sixth);
        assert_eq!(designs(&present, &away, sixth), [4, 5, 2, 3, 0]);
        assert_eq!(designs(&present, &back, sixth), [2, 3]);
        assert_eq!(present.each().count(), MOST);
        let looks = present.looks(sixth, clock(sixth), &away, Some(PIXEL), 2.0);
        all_clear(&away, &looks);
        // And with five to be seen, none more, room or no room.
        assert!(!let_go_over(&mut present, &away, ELSEWHERE, 1, sixth));
        // Of two out of sight, the older goes and the other stays.
        present.rest(now, clock(now), 1, Home::Window(1), 0.3);
        assert!(present.rest_another(now, clock(now), (2, Home::Window(1), 0.7), &back, PIXEL));
        let mut at = now;
        for design in [4, 5, 3] {
            assert!(let_go(&mut present, &away, design, at), "{design}");
            at += secs(5.0);
            tended(&mut present, &away, at);
        }
        assert_eq!(present.each().count(), MOST);
        assert_eq!(designs(&present, &back, at), [1, 2, 3]);
        assert!(let_go(&mut present, &away, 0, at));
        at += secs(5.0);
        tended(&mut present, &away, at);
        assert_eq!(present.each().count(), MOST);
        assert_eq!(designs(&present, &away, at), [4, 5, 3, 0]);
        assert_eq!(designs(&present, &back, at), [2, 3, 0]);
        // The same where its edge has no room left for it.
        let mut full = one_window();
        full.taken.push(block((410.0, 74.0), (2560.0, 104.0)));
        present.rest(now, clock(now), 1, Home::Window(1), 0.5);
        assert_eq!(seen(&present, &full, now), None);
        assert!(let_go(&mut present, &full, 4, now));
        tended(&mut present, &full, landed);
        let look = seen(&present, &full, landed).unwrap();
        assert_eq!((look.design, look.y), (4, BOTTOM));
        // But one out of sight is not thrown away for a present that
        // has nowhere to land itself.
        full.taken.push(block((0.0, 1560.0), (2600.0, 1600.0)));
        present.rest(now, clock(now), 1, Home::Window(1), 0.5);
        assert!(!let_go(&mut present, &full, 4, now));
        assert_eq!(
            seen(&present, &one_window(), now).map(|look| look.design),
            Some(1)
        );
    }

    /// A window with no session's title or tags in it: the title bar, one
    /// session's window whose top edge runs from `edge.0` to `edge.1`,
    /// and the bottom edge, of which only `gap.0` to `gap.1` is free (the
    /// rest has something standing on it).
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
                block((0.0, 0.0), (2600.0, 56.0)),
                block((edge.0 - 20.0, 118.0), (edge.1 + 20.0, 1536.0)),
                block((0.0, 1560.0), (gap.0, 1600.0)),
                block((gap.1, 1560.0), (2600.0, 1600.0)),
            ],
            lain_on: Vec::new(),
            sessions: vec![1],
        }
    }

    #[test]
    fn where_room_is_tight_those_that_fit_lie_clear_and_the_rest_are_not_taken() {
        let now = Instant::now();
        let looks = |present: &Present, ground: &Ground, at: Instant| {
            present.looks(at, clock(at), ground, Some(PIXEL), 2.0)
        };
        // Five flights let go over one and the same place. A present is
        // tossed no further than its reach: two find room on the window's
        // edge there and two at the bottom under it, each beside the one
        // before; the fifth has nowhere to lie and is not taken.
        let ground = one_window();
        let mut present = Present::default();
        let mut at = now;
        let mut taken = Vec::new();
        for design in 1..=5 {
            taken.push(let_go(&mut present, &ground, design, at));
            at += secs(5.0);
            tended(&mut present, &ground, at);
        }
        assert_eq!(taken, [true, true, true, true, false]);
        let lie = looks(&present, &ground, at);
        let places: Vec<(f32, f32)> = lie.iter().map(|look| (look.x, look.y)).collect();
        let pitch = ((WIDTH + 1) as u32 * PIXEL) as f32;
        let first = comes_down(&ground, 900.0 + PILE.0 * PIXEL as f32)
            .unwrap()
            .1;
        assert_eq!(
            places,
            [
                first,
                (first.0 + pitch, TOP),
                (first.0, BOTTOM),
                (first.0 + pitch, BOTTOM)
            ]
        );
        all_clear(&ground, &lie);
        // It was the room that was wanting, not the count: a flight that
        // lets go elsewhere has its present taken, and that is five.
        assert!(let_go_over(&mut present, &ground, 1500.0, 5, at));
        at += secs(5.0);
        tended(&mut present, &ground, at);
        let lie = looks(&present, &ground, at);
        assert_eq!(lie.len(), MOST);
        all_clear(&ground, &lie);

        // A narrow window: its top edge has room for two presents side by
        // side and no more. Of five let go over it, two lie on it, within
        // its ends, and the rest come down at the bottom.
        let narrow = tight((900.0, 1200.0), (0.0, 2600.0));
        let mut present = Present::default();
        let mut at = now;
        for (index, sleigh) in [700.0, 750.0, 800.0, 850.0, 900.0].into_iter().enumerate() {
            assert!(
                let_go_over(&mut present, &narrow, sleigh, index, at),
                "{index}"
            );
            at += secs(5.0);
            tended(&mut present, &narrow, at);
        }
        let lie = looks(&present, &narrow, at);
        let heights: Vec<f32> = lie.iter().map(|look| look.y).collect();
        assert_eq!(heights, [TOP, TOP, BOTTOM, BOTTOM, BOTTOM]);
        let wide = (WIDTH as u32 * PIXEL) as f32;
        for look in &lie[..2] {
            assert!(look.x >= 900.0 && look.x + wide <= 1200.0, "{look:?}");
        }
        all_clear(&narrow, &lie);
        // Where the bottom is as narrow, the third comes down on what is
        // free of it, where its toss brings it: in the middle, which
        // leaves no room either side. The fourth is not taken, and
        // neither is any after it. Nothing is moved for them, nothing
        // overlaps, and those that lie there are still there.
        let shut = tight((900.0, 1200.0), (900.0, 1200.0));
        let mut present = Present::default();
        let mut at = now;
        let mut taken = Vec::new();
        for (index, sleigh) in [700.0, 750.0, 800.0, 850.0, 900.0, 700.0, 750.0]
            .into_iter()
            .enumerate()
        {
            taken.push(let_go_over(&mut present, &shut, sleigh, index, at));
            at += secs(5.0);
            tended(&mut present, &shut, at);
            let lie = looks(&present, &shut, at);
            assert_eq!(lie.len(), present.each().count());
            all_clear(&shut, &lie);
            for look in &lie {
                assert!(look.x >= 900.0 && look.x + wide <= 1200.0, "{look:?}");
            }
        }
        assert_eq!(taken, [true, true, true, false, false, false, false]);
        let lie = looks(&present, &shut, at);
        let heights: Vec<f32> = lie.iter().map(|look| look.y).collect();
        assert_eq!(heights, [TOP, TOP, BOTTOM]);
        // With no room at all, on an edge too short for one and a bottom
        // with nothing free, none is taken: there is none.
        let none = tight((900.0, 1000.0), (900.0, 1000.0));
        let mut present = Present::default();
        for sleigh in [700.0, 750.0, 800.0, 850.0, 900.0] {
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
            present.rest_another(now, clock(now), (1, home, 0.5), &shut, PIXEL)
        };
        assert!(more(&mut present, Home::Window(1)));
        let before = looks(&present, &shut, now);
        assert_eq!([before[0].x, before[1].x], [900.0, 900.0 + pitch]);
        assert!(!more(&mut present, Home::Window(1)));
        assert_eq!(looks(&present, &shut, now), before);
        // At the bottom the middle of the edge is not free: the nearest
        // place to it is the right end of what is, and the next stands
        // beside that one. That is all there is room for.
        assert!(more(&mut present, Home::Floor));
        assert!(more(&mut present, Home::Floor));
        assert!(!more(&mut present, Home::Floor));
        let lie = looks(&present, &shut, now);
        let places: Vec<(f32, f32)> = lie.iter().map(|look| (look.x, look.y)).collect();
        let end = 1200.0 - wide;
        assert_eq!(places[2..], [(end, BOTTOM), (end - pitch, BOTTOM)]);
        all_clear(&shut, &lie);
    }

    #[test]
    fn however_little_room_there_is_no_two_ever_meet_and_none_lies_over_anything() {
        // A window's top edge and a free stretch of the bottom, each of
        // every width from none to plenty, at each size of pixel the
        // sleigh has; and more presents than may be there, let go all
        // over them one after another.
        let now = Instant::now();
        let mut count = 0u64;
        let mut chance = || {
            count += 1;
            super::chance(SEED, HOUR, 1000 + count) as f32
        };
        let mut seen = [0usize; MOST + 1];
        for pixel in 3..=6u32 {
            let size = pixel as f32;
            let wide = WIDTH as f32 * size;
            let stands = |look: &Look| {
                block(
                    (look.x, look.y + (HEIGHT - art::BOX_HEIGHT) as f32 * size),
                    (look.x + wide, look.y + HEIGHT as f32 * size),
                )
            };
            for width in (0..=900).step_by(30) {
                let edge = (400.0, 400.0 + width as f32);
                let free = (width * 7 % 930) as f32;
                let gap = (300.0 + 3.0 * free.sqrt(), 300.0 + 3.0 * free.sqrt() + free);
                let ground = tight(edge, gap);
                let mut present = Present::default();
                let mut at = now;
                for design in 0..12 {
                    let from = (100.0 + 1400.0 * chance(), 300.0 + 400.0 * chance());
                    let leaving = Leaving { design, from, at };
                    let before = present.each().count();
                    let taken = present.let_go(leaving, clock(at), &ground, pixel, None);
                    assert_eq!(present.each().count(), before + usize::from(taken));
                    assert!(before < MOST || !taken);
                    // Looked at while it is in the air, and once it lies.
                    for after in [0.2, 5.0] {
                        let then = at + secs(after);
                        present.tend(then, clock(then), None, &ground, Some(pixel), 2.0);
                    }
                    at += secs(5.0);
                    let looks = present.looks(at, clock(at), &ground, Some(pixel), 2.0);
                    assert_eq!(looks.len(), present.each().count());
                    assert!(looks.len() <= MOST);
                    seen[looks.len()] += 1;
                    for (index, look) in looks.iter().enumerate() {
                        let lies = stands(look);
                        // On its edge, within the ends of it (at the
                        // bottom, of what is free there).
                        let (from, to) = if lies.to.1 == 118.0 { edge } else { gap };
                        assert!(lies.to.1 == 118.0 || lies.to.1 == 1600.0, "{look:?}");
                        assert!(lies.from.0 >= from && lies.to.0 <= to, "{look:?}");
                        for taken in &ground.taken {
                            assert!(!meet(&lies, taken), "{look:?} {taken:?}");
                        }
                        for other in &looks[index + 1..] {
                            assert!(!meet(&lies, &stands(other)), "{look:?} {other:?}");
                        }
                    }
                }
            }
        }
        // That was every case there is: no room for any, room for one or
        // a few, and room for all five.
        assert!(seen.iter().all(|times| *times > 0), "{seen:?}");
    }

    #[test]
    fn it_goes_after_ten_minutes_and_asks_for_nothing_while_it_lies_there() {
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
        for after in [0.0, 0.016, 1.0, 60.0, 300.0, 598.0] {
            assert_eq!(tend(&mut present, after), due);
            let look = look(&present, after).map(|look| (look.opacity, look.over));
            assert_eq!(look, Some((1.0, false)));
        }
        assert_eq!(STAYS, Duration::from_secs(600));
        // In its last moments it fades, frame after frame.
        assert_eq!(tend(&mut present, 599.3), Next::Flying);
        let faint = look(&present, 599.6).unwrap();
        assert!((0.45..=0.55).contains(&faint.opacity), "{faint:?}");
        assert_eq!(tend(&mut present, 599.99), Next::Flying);
        // Then it is gone, and nothing more is asked for.
        assert_eq!(tend(&mut present, 600.0), Next::Nothing);
        assert!(!present.lies());
        assert_eq!(look(&present, 600.0), None);
        assert_eq!(tend(&mut present, 601.0), Next::Nothing);
        // One that fell has its ten minutes from when it landed.
        let mut present = Present::default();
        assert!(let_go(&mut present, &ground, 0, now));
        present.calm();
        let fell = present.falls_for(&ground, PIXEL, 2.0).unwrap();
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
            now + secs(700.0),
            clock(now + secs(700.0)),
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
        present.age(Duration::from_secs(590));
        assert!(due_about(tend(&mut present, 0.0), now + secs(10.0) - FADES));
        present.age(Duration::from_secs(590));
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
    fn its_ten_minutes_go_by_the_clock_on_the_wall_and_a_clock_set_back_does_not_keep_it() {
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
        // Woken after five minutes, it has five minutes left, not ten.
        let mut present = lying();
        let next = tend(&mut present, 5.0, 300.0, None);
        assert!(due_about(next, now + secs(5.0 + 300.0) - FADES), "{next:?}");
        let at = now + secs(5.0);
        let look = present.look(at, clock(now) + 599.6, &ground, Some(PIXEL), 2.0);
        let faint = look.map_or(1.0, |look| look.opacity);
        assert!((0.45..=0.55).contains(&faint), "{faint}");
        assert_eq!(tend(&mut present, 5.2, 599.6, None), Next::Flying);
        assert_eq!(tend(&mut present, 5.4, 600.5, None), Next::Nothing);
        // The window was hidden for the ten minutes (nothing was drawn,
        // nothing was asked for): gone when it is next tended, seen or
        // not.
        let unseen = Some(Grounded::Unseen);
        let mut present = lying();
        assert_eq!(tend(&mut present, 1.0, 1.0, unseen), Next::Nothing);
        assert!(present.lies());
        assert_eq!(tend(&mut present, 1.5, 700.0, unseen), Next::Nothing);
        assert!(!present.lies());
        // The clock is set back a day while it lies there. It does not
        // live a day and ten minutes: the app's own time still counts,
        // and by that it has its ten minutes and no more.
        let mut present = lying();
        let due = Next::At(now + STAYS - FADES);
        assert_eq!(tend(&mut present, 10.0, -86_400.0, None), due);
        assert_eq!(tend(&mut present, 300.0, -86_100.0, None), due);
        assert_eq!(tend(&mut present, 600.0, -85_800.0, None), Next::Nothing);
        assert!(!present.lies());
        // A clock that says nothing sensible is not heeded, and nothing
        // breaks; one that has leapt ahead for ever is, and the present
        // goes: it never stays for want of a clock.
        let mut present = lying();
        assert_eq!(tend(&mut present, 10.0, f64::NAN, None), due);
        assert_eq!(tend(&mut present, 11.0, f64::NEG_INFINITY, None), due);
        let look = present.look(now, f64::NAN, &ground, Some(PIXEL), 2.0);
        assert_eq!(look.map(|look| look.opacity), Some(1.0));
        let line = present.describe(now, f64::NAN, None, &ground, Some(PIXEL), 2.0);
        assert!(line.ends_with(" goes in 600s"), "{line}");
        assert_eq!(tend(&mut present, 12.0, f64::INFINITY, None), Next::Nothing);
        // One let go as the Mac goes to sleep: it is not found in the
        // air in the morning, and it is not there at all.
        let mut present = Present::default();
        assert!(let_go(&mut present, &ground, 0, now));
        assert_eq!(tend(&mut present, 0.2, 0.2, None), Next::Flying);
        assert_eq!(tend(&mut present, 0.3, 8.0 * 3600.0, None), Next::Nothing);
        assert!(!present.lies());
        // Asleep for a minute in mid-air, it is at rest on waking, with
        // nine minutes left.
        let mut present = Present::default();
        assert!(let_go(&mut present, &ground, 0, now));
        present.calm();
        assert_eq!(tend(&mut present, 0.2, 0.2, None), Next::Flying);
        let next = tend(&mut present, 0.3, 60.0, None);
        assert!(due_about(next, now + secs(0.3 + 540.0) - FADES), "{next:?}");
        let look = present.look(
            now + secs(0.3),
            clock(now) + 60.0,
            &ground,
            Some(PIXEL),
            2.0,
        );
        assert_eq!(look.map(|look| (look.over, look.y)), Some((false, TOP)));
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
        // (The fifth is nine of its pixels wide and all eight high.)
        assert_eq!((to.0 - from.0, to.1 - from.1), (54.0, 48.0));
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
        assert_eq!(opens(), Duration::from_millis(4500));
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
        let sleigh = Way::of(SEED, hour, 0).place(drop.along, WINDOW, PIXEL);
        let off = Leaving::off(sleigh, PIXEL, drop.design, leaving.at);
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
        // good many hours, about half have one to let go.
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
                assert_eq!(santa.carries(), Drop::of(SEED, hour, 0).is_some());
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
            look.is_some_and(|look| !look.over && look.y == 58.0)
        };
        // The window is covered while it is in the air: nothing is asked
        // for, and uncovered a moment later it lies where it was going,
        // not in mid-air; its ten minutes run from when it left.
        let mut present = fresh();
        let unseen = Some(Grounded::Unseen);
        assert_eq!(tend(&mut present, 0.3, unseen), Next::Nothing);
        let next = tend(&mut present, 0.5, None);
        assert_eq!(next, Next::At(now + STAYS - FADES));
        assert!(at_rest(&present, 0.5));
        // Covered for longer than its ten minutes, it is gone.
        let mut present = fresh();
        tend(&mut present, 0.3, unseen);
        assert_eq!(tend(&mut present, 900.0, None), Next::Nothing);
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
        assert_eq!((WIDTH, HEIGHT), (20, 10));
        assert_eq!((art::BOX_WIDTH, art::BOX_HEIGHT), (12, 8));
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
            assert!(foot.len() >= 5, "present {design}");
            assert_eq!(foot.last().unwrap() - foot[0] + 1, foot.len(), "{design}");
            assert!(foot.len() * 2 >= right - left, "present {design}");
            assert_eq!(bottom, HEIGHT);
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
            assert!(count(design, &|c| c == ribbon) >= 4, "present {design}");
            assert!(count(design, &|c| c != '.') >= 36, "present {design}");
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
                assert!(differ >= 20, "presents {a} and {b}: {differ}");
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
            const ZOOM: usize = 8;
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
                now + secs(after),
                clock(now + secs(after)),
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
            "present: resting design=3 on=session 1 at=722,38 size=36x21 middle=740,48 goes in 600s"
        );
        present.rest(now, clock(now), 0, Home::Floor, 0.0);
        present.calm();
        assert_eq!(
            says(&present, 90.0, None),
            "present: resting design=1 on=the bottom at=28,776 size=24x24 middle=40,788 goes in 510s"
        );
        // Out of sight, and why.
        assert_eq!(
            says(&present, 0.0, Some(Grounded::Unseen)),
            "present: resting design=1 on=the bottom out of sight: the window cannot be seen goes in 600s"
        );
        present.rest(now, clock(now), 0, Home::Window(7), 0.5);
        assert_eq!(
            says(&present, 0.0, None),
            "present: resting design=1 on=session 7 out of sight: its window is not up goes in 600s"
        );
        let mut full = one_window();
        full.taken.push(block((410.0, 74.0), (2560.0, 104.0)));
        present.rest(now, clock(now), 0, Home::Window(1), 0.5);
        assert_eq!(
            present.describe(now, clock(now), None, &full, Some(PIXEL), 2.0),
            "present: resting design=1 on=session 1 out of sight: no room for it there goes in 600s"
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
