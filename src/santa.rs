//! Once an hour or twice, until Christmas is over and with the snow turned
//! on, a sleigh flies across the window: over everything, from low on the
//! left to high on the right, and gone in a few seconds. A click on it
//! while it still has a present to give has it let that go there and then
//! (see `caught`); any other goes to what is under it.
//!
//! When in the hour it sets out, and by what way, are worked out from a
//! seed and the hour and nothing else. A moment the app or its window was
//! not there for has no flight: none is made up later, and one cut short
//! (the window covered, the Mac put to sleep) is over. At its moment a
//! flight falls due, and sets out when it is its turn (see `turns`): at
//! once if nothing else is on, and otherwise as soon as what is on has
//! ended and the pause after it is over, ahead of all else that waits.
//!
//! Each flight has one thing to give, a present (see `present`) or a Christmas
//! cookie (see `cookie`), and on some it lets that go on its way by itself. On
//! the three days before Christmas Eve it comes more often each day, and on the
//! Eve and Christmas Day every five minutes, with something each time: see `eve`.

mod art;
pub mod cookie;
mod eve;
pub mod gift;
pub mod present;

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::turns::{Act, Turns, Word};

pub use art::{HEIGHT, WIDTH};
pub use eve::{APART as EVE_APART, Span, halo};

/// How long it takes from wholly out of sight on the left to wholly out of
/// sight on the right.
pub const CROSSING: Duration = Duration::from_secs(8);
/// What the flights of the app are worked out from. It is the same every
/// time the app is opened, so that an hour's moments are what they are:
/// opening the app again after a flight does not bring it round again.
pub const SEED: u64 = 0x5a17_a5ed_dec2_5f1e;
/// How large one of its pixels is, in points, where there is room; and at
/// the least, in a smaller window. Below that it does not fly.
const PIXEL: f32 = 3.0;
const SMALLEST: f32 = 1.5;
/// How much of the window's width, and of its height, it may take up.
const SHARE: f32 = 0.5;
/// How many hours in each one have two flights; the rest have one. (With one
/// in three it comes every forty-five minutes, one time with another.)
const TWICE: f64 = 1.0 / 3.0;
/// How far apart two flights are at the least, in seconds: in one hour, or
/// either side of the turn of one.
const APART: f64 = 300.0;
/// How late it may set out, in seconds. A moment the app was not awake for
/// (the Mac was asleep, say) is missed.
const LATE: f64 = 2.0;
/// How long may pass between two looks at a flight. If more does (the Mac
/// slept, the app stood still), the flight is over: it does not carry on
/// from the middle of the window.
const STALL: f64 = 1.0;
/// How far from what is drawn of it a click may be and still be on it, in
/// its pixels: it flies, and is seen where it was a moment ago.
const NEAR: usize = 3;
/// Where its middle comes in at the left edge and where it goes out at the
/// right, as shares of the window's height from the top: low, then high,
/// so that it always climbs.
const COMES_IN: (f32, f32) = (0.6, 0.92);
const GOES_OUT: (f32, f32) = (0.08, 0.4);

/// The time by this Mac's clock, as far as the flights go by it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wall {
    /// Which hour of the clock it is: when it began, in seconds since 1970.
    pub hour: i64,
    /// How far into that hour it is, in seconds.
    pub into: f64,
}

impl Wall {
    pub fn now() -> Option<Wall> {
        let since = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
        let secs = since.as_secs() as libc::time_t;
        let local = crate::days::local_tm(secs)?;
        Some(Self::at(since, local.tm_gmtoff))
    }

    /// The time on a clock that is so many seconds ahead of Greenwich,
    /// when it is so long since 1970 there. (An hour of the clock need not
    /// begin on an hour since 1970: some clocks are half an hour off.)
    pub fn at(since: Duration, ahead: i64) -> Wall {
        let secs = since.as_secs() as i64;
        let whole = (secs + ahead).rem_euclid(3600);
        Wall {
            hour: secs - whole,
            into: whole as f64 + f64::from(since.subsec_nanos()) / 1e9,
        }
    }

    /// Seconds since 1970.
    fn secs(&self) -> f64 {
        self.hour as f64 + self.into
    }
}

/// A number from 0 to 1 that looks like chance but is always the same for
/// a seed and an hour.
fn chance(seed: u64, hour: i64, salt: u64) -> f64 {
    let mut n = (hour as u64)
        .wrapping_add(1)
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (seed.rotate_left(32) ^ salt).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ (n >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ (n >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((n ^ (n >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

/// When in an hour it sets out, in seconds from the hour's start: once or
/// twice, the earlier first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moments {
    pub first: f64,
    pub second: Option<f64>,
}

impl Moments {
    /// An hour's moments as chance has them, whatever the hours either
    /// side have: one, anywhere in the hour, or two, each anywhere in it
    /// and never close together.
    fn drawn(seed: u64, hour: i64) -> Moments {
        let one = 3600.0 * chance(seed, hour, 1);
        if chance(seed, hour, 2) >= TWICE {
            return Moments {
                first: one,
                second: None,
            };
        }
        // The other is anywhere that is far enough from the one, going
        // round from the hour's end to its start: so each of the two is
        // as likely at any second of the hour as at any other.
        let other = (one + APART + (3600.0 - 2.0 * APART) * chance(seed, hour, 3)) % 3600.0;
        Moments {
            first: one.min(other),
            second: Some(one.max(other)),
        }
    }

    /// Whether the first moment of an hour, as chance has it, comes too
    /// soon after the last of the hour before.
    fn close(seed: u64, hour: i64) -> bool {
        let before = Self::drawn(seed, hour - 3600).last() - 3600.0;
        Self::drawn(seed, hour).first - before < APART
    }

    /// Another moment for a flight that gives way: anywhere in its own
    /// hour but the first five minutes and the last (so that it is clear
    /// of the hours either side, whatever they have), and far enough from
    /// the hour's other flight, if it has one.
    fn elsewhere(chance: f64, other: Option<f64>) -> f64 {
        let (from, to) = (APART, 3600.0 - APART);
        let gap = other.map_or((to, to), |other| {
            (
                (other - APART).clamp(from, to),
                (other + APART).clamp(from, to),
            )
        });
        let at = from + chance * (to - from - (gap.1 - gap.0));
        if at >= gap.0 { at + gap.1 - gap.0 } else { at }
    }

    /// The moments of an hour. They are as chance has them, unless the
    /// first of an hour comes too soon after the last of the hour before:
    /// then one of those two (chance says which) is at another moment of
    /// its own hour instead. That happens at about one turn of the hour
    /// in a hundred and thirty, and makes the first minutes of an hour
    /// and the last a twentieth less likely than the rest; every hour
    /// still has as many flights as chance gave it.
    pub fn of(seed: u64, hour: i64) -> Moments {
        let drawn = Self::drawn(seed, hour);
        // (Each turn of the hour is settled the same way from either
        // side of it.)
        let later_gives_way = |turn: i64| chance(seed, turn, 6) < 0.5;
        let first_goes = Self::close(seed, hour) && later_gives_way(hour);
        let last_goes = Self::close(seed, hour + 3600) && !later_gives_way(hour + 3600);
        let Some(second) = drawn.second else {
            // (One alone is never too close at both ends of its hour.)
            let moved = Self::elsewhere(chance(seed, hour, 7), None);
            return Moments {
                first: if first_goes || last_goes {
                    moved
                } else {
                    drawn.first
                },
                second: None,
            };
        };
        let (mut first, second) = (drawn.first, (!last_goes).then_some(second));
        if first_goes {
            first = Self::elsewhere(chance(seed, hour, 7), second);
        }
        let second = second.unwrap_or_else(|| Self::elsewhere(chance(seed, hour, 8), Some(first)));
        Moments {
            first: first.min(second),
            second: Some(first.max(second)),
        }
    }

    fn last(&self) -> f64 {
        self.second.unwrap_or(self.first)
    }

    /// Each moment, with which of the hour's it is.
    fn each(&self) -> impl Iterator<Item = (usize, f64)> {
        [Some(self.first), self.second]
            .into_iter()
            .flatten()
            .enumerate()
    }
}

/// The way of one flight: a straight line, by where its middle is at the
/// left edge of the window and at the right, as shares of the window's
/// height from the top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Way {
    pub from: f32,
    pub to: f32,
}

impl Way {
    /// The way of one of an hour's flights: its first, or its second.
    pub fn of(seed: u64, hour: i64, which: usize) -> Way {
        let within = |(low, high): (f32, f32), salt: u64| {
            low + (high - low) * chance(seed, hour, salt + 2 * which as u64) as f32
        };
        Way {
            from: within(COMES_IN, 4),
            to: within(GOES_OUT, 5),
        }
    }

    /// Its top-left corner when it is so far along (0 to 1), in physical
    /// pixels and on a whole one: it is drawn pixel for pixel. At the
    /// start all of it is just left of the window, at the end all of it
    /// just right.
    pub fn place(&self, along: f32, viewport: (u32, u32), pixel: u32) -> (f32, f32) {
        let along = along.clamp(0.0, 1.0);
        let (wide, high) = (
            (WIDTH as u32 * pixel) as f32,
            (HEIGHT as u32 * pixel) as f32,
        );
        let (width, height) = (viewport.0 as f32, viewport.1 as f32);
        let x = -wide + (width + wide) * along;
        let middle = height * (self.from + (self.to - self.from) * along);
        (x.round(), (middle - high / 2.0).round())
    }
}

/// How many physical pixels each of its pixels is in a window: three
/// points where there is room, fewer in a window it would fill too much
/// of, and none (it does not fly) in one too small for it altogether.
pub fn pixel(viewport: (u32, u32), scale: f32) -> Option<u32> {
    let wanted = (PIXEL * scale).round() as u32;
    let least = (SMALLEST * scale).ceil().max(1.0) as u32;
    let room = |size: u32, art: usize| (size as f32 * SHARE) as u32 / art as u32;
    let pixel = wanted
        .min(room(viewport.0, WIDTH))
        .min(room(viewport.1, HEIGHT));
    (pixel >= least).then_some(pixel)
}

/// Which frame is shown so long after it set out.
pub fn frame(since: Duration) -> usize {
    (since.as_millis() / u128::from(art::FRAME_MS)) as usize % art::FRAMES.len()
}

/// A frame as a picture, `WIDTH` by `HEIGHT` RGBA pixels, see-through
/// around it.
pub fn picture(frame: usize) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(WIDTH * HEIGHT * 4);
    for row in art::FRAMES[frame % art::FRAMES.len()] {
        for c in row.chars() {
            let colour = art::PALETTE.iter().find(|(key, _)| *key == c);
            rgba.extend(match colour {
                Some((_, [r, g, b])) => [*r, *g, *b, 0xff],
                None => [0; 4],
            });
        }
    }
    rgba
}

/// What it looks like now: where its top-left corner is, how large each of
/// its pixels is (both in physical pixels), and which frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub x: f32,
    pub y: f32,
    pub pixel: u32,
    pub frame: usize,
}

impl Look {
    /// Whether a point is on it: on the sleigh, those in it or the team
    /// before it, or so near that whoever clicked there meant it, but not in
    /// the empty parts of its picture that are larger than that.
    pub fn holds(&self, (x, y): (f32, f32)) -> bool {
        let at = |place: f32, from: f32| ((place - from) / self.pixel.max(1) as f32).floor();
        let (x, y) = (at(x, self.x), at(y, self.y));
        let near = NEAR as f32;
        let within = |at: f32, long: usize| (-near..long as f32 + near).contains(&at);
        // (What is no number is nowhere.)
        if !(within(x, WIDTH) && within(y, HEIGHT)) {
            return false;
        }
        let around = |at: f32, long: usize| {
            let at = at as i64;
            let near = NEAR as i64;
            (at - near).max(0) as usize..((at + near + 1).max(0) as usize).min(long)
        };
        let rows = &art::FRAMES[self.frame % art::FRAMES.len()];
        rows[around(y, HEIGHT)].iter().any(|row| {
            let row = &row.as_bytes()[around(x, WIDTH)];
            row.iter().any(|c| *c != b'.')
        })
    }
}

/// Why it cannot fly now, if it cannot: the first of these that is so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grounded {
    /// It is not one of the months it snows, or Christmas is over.
    Season,
    /// The snow is turned off.
    Off,
    /// The window is too small for it.
    Small,
    /// The window cannot be seen: it is covered, or minimized.
    Unseen,
}

impl Grounded {
    pub fn why(self) -> &'static str {
        match self {
            Grounded::Season => "it is not the season",
            Grounded::Off => "Snow is off",
            Grounded::Small => "the window is too small",
            Grounded::Unseen => "the window cannot be seen",
        }
    }
}

/// The one thing a flight has to let go.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Load {
    Present(present::Drop),
    Cookie(cookie::Drop),
}

impl Load {
    /// How far along its way the sleigh lets it go by itself.
    fn along(&self) -> f32 {
        match self {
            Load::Present(drop) => drop.along,
            Load::Cookie(drop) => drop.along,
        }
    }

    /// How it leaves a sleigh whose corner is at `sleigh`, its pixels being so
    /// large.
    fn leaving(&self, sleigh: (f32, f32), pixel: u32, at: Instant) -> present::Leaving {
        let (design, aim, baked) = match self {
            Load::Present(drop) => (drop.design, drop.aim, None),
            Load::Cookie(drop) => (present::of_cookie(0), drop.aim, Some(drop.seed)),
        };
        present::Leaving {
            aim,
            baked,
            ..present::Leaving::off(sleigh, pixel, design, at)
        }
    }
}

/// One flight.
#[derive(Clone, Copy, Debug)]
struct Flight {
    way: Way,
    began: Instant,
    /// When it was last looked at: by the time the app keeps, and by the
    /// clock on the wall where that is known. (The first stands still
    /// while the Mac sleeps; the second does not.)
    looked: (Instant, Option<f64>),
    /// For a still: how far along it is kept, and it goes no further.
    held: Option<f32>,
    /// What it has still to let go by itself, if it does.
    drop: Option<Load>,
    /// What it gives if it is caught, whether or not it would have let that
    /// go. None once it has given it, by itself or caught: a flight has one
    /// thing and no more.
    spare: Option<Load>,
    /// Whether it set out on Christmas Eve or Christmas Day: then its nose
    /// glows, and what it has is sure to find a place.
    glows: bool,
}

impl Flight {
    /// How far along it is, from 0 to 1; none once it is over.
    fn along(&self, now: Instant) -> Option<f32> {
        if self.held.is_some() {
            return self.held;
        }
        let since = now.saturating_duration_since(self.began);
        (since < CROSSING).then(|| since.as_secs_f32() / CROSSING.as_secs_f32())
    }

    /// How long it has been flying, for which frame to show.
    fn since(&self, now: Instant) -> Duration {
        match self.held {
            Some(along) => CROSSING.mul_f32(along),
            None => now.saturating_duration_since(self.began),
        }
    }

    /// Whether it has been looked at lately enough to be carried on with.
    fn kept_up(&self, now: Instant, wall: Option<Wall>) -> bool {
        let app = now.saturating_duration_since(self.looked.0).as_secs_f64();
        let clock = wall
            .zip(self.looked.1)
            .map_or(0.0, |(wall, looked)| (wall.secs() - looked).abs());
        self.held.is_some() || app.max(clock) <= STALL
    }
}

/// What the window is to do for it next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Next {
    /// It is flying: draw again at once.
    Flying,
    /// Nothing until then, when it may set out.
    At(Instant),
    /// Nothing at all.
    Nothing,
}

impl Next {
    /// What that asks of the frame being drawn: whether another is wanted
    /// at once, and otherwise by when.
    pub fn asks(self) -> (bool, Option<Instant>) {
        match self {
            Next::Flying => (true, None),
            Next::At(at) => (false, Some(at)),
            Next::Nothing => (false, None),
        }
    }

    /// Whichever of two asks for a frame the sooner.
    pub fn sooner(self, other: Next) -> Next {
        match (self, other) {
            (Next::Flying, _) | (_, Next::Flying) => Next::Flying,
            (Next::At(a), Next::At(b)) => Next::At(a.min(b)),
            (Next::Nothing, other) | (other, Next::Nothing) => other,
        }
    }
}

/// A flight that has fallen due and waits for its turn: its way, what it
/// lets go by itself, if anything, what it gives if it is caught, and
/// whether it is one of Christmas Eve's or Christmas Day's.
#[derive(Clone, Copy, Debug)]
struct Booked {
    way: Way,
    drop: Option<Load>,
    spare: Load,
    glows: bool,
}

/// What the clock says of the flights: one is due now, or the next is so
/// many seconds off.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Due {
    Now { which: usize, at: f64 },
    In(f64),
}

/// The flights: the one in the air, if there is one, and when the last
/// set out.
pub struct Santa {
    seed: u64,
    /// Whether it flies by the clock. Offscreen it does not: only when a
    /// test asks, so that it never crosses a picture taken of something
    /// else.
    hourly: bool,
    flight: Option<Flight>,
    /// The moment of the last flight by the clock, in seconds since 1970:
    /// a moment has one flight, and an earlier one none after it.
    flown: Option<f64>,
    /// Which hours of the clock are those of the day it is, when that is
    /// Christmas Eve or Day or one of the three days before, when it comes more
    /// often: none on any other day (see `eve`).
    span: Option<eve::Span>,
    /// The flight that waits for its turn, if one does. Never two: one
    /// that falls due while another waits is dropped.
    booked: Option<Booked>,
}

impl Santa {
    pub fn new(seed: u64, hourly: bool) -> Self {
        Self {
            seed,
            hourly,
            flight: None,
            flown: None,
            span: None,
            booked: None,
        }
    }

    /// What the clock says is due: a moment of this hour that has come in
    /// the last second or two and has not had its flight; otherwise how
    /// long until the next, in this hour or at the first of the one after.
    fn due(&self, wall: Wall) -> Due {
        let unflown = |at: f64| self.flown.is_none_or(|flown| wall.hour as f64 + at > flown);
        let now = |(_, at): &(usize, f64)| (0.0..LATE).contains(&(wall.into - at)) && unflown(*at);
        if let Some((which, at)) = self.flights(wall.hour).find(now) {
            return Due::Now { which, at };
        }
        let after = self
            .flights(wall.hour + 3600)
            .next()
            .map_or(3600.0, |(_, at)| at)
            + 3600.0;
        let next = self
            .flights(wall.hour)
            .map(|(_, at)| at)
            .find(|at| *at > wall.into);
        Due::In(next.unwrap_or(after) - wall.into)
    }

    /// Let time pass. `grounded` is why it cannot fly now, if it cannot:
    /// a flight falls due only if nothing keeps it down at its moment,
    /// and sets out when `turns` lets it go: at once, if nothing else is
    /// on. One in the air is over as soon as something keeps it down, or
    /// if it has not been looked at for a while; and while the window
    /// cannot be seen nothing is asked for at all, and one that waited is
    /// missed.
    pub fn tend_in_turn(
        &mut self,
        now: Instant,
        wall: Option<Wall>,
        grounded: Option<Grounded>,
        turns: &mut Turns,
    ) -> Next {
        if let Some(flight) = &mut self.flight {
            let over =
                grounded.is_some() || flight.along(now).is_none() || !flight.kept_up(now, wall);
            if !over {
                flight.looked = (now, wall.map(|wall| wall.secs()));
                // (One kept for a picture goes nowhere.)
                return if flight.held.is_some() {
                    Next::Nothing
                } else {
                    Next::Flying
                };
            }
            self.flight = None;
        }
        let Some(wall) = wall.filter(|_| grounded.is_none()) else {
            if self.booked.take().is_some() {
                turns.forget(Act::Sleigh);
            }
            return Next::Nothing;
        };
        if self.hourly
            && let Due::Now { which, at } = self.due(wall)
        {
            self.flown = Some(wall.hour as f64 + at);
            let (hour, way) = self.flight_of(wall.hour, which);
            let best = self.is_best(wall.hour);
            let drop = self.load_of(wall.hour, which);
            let booked = Booked {
                way: Way::of(self.seed, hour, way),
                drop,
                spare: drop.unwrap_or_else(|| self.has((hour, way))),
                glows: best,
            };
            match self.booked {
                // While one waits, the next is dropped: never two. (It
                // cannot be, as they come: see `turns::SLEIGH_WAITS`.
                // But at a midnight the Eve begins after an ordinary day,
                // as when it is told it is the Eve: the last flight of the
                // day before may still wait when the Eve's first falls
                // due, three minutes after midnight at the soonest. Then
                // one flies, in the turn the other waited for, and it is
                // the Eve's. After the twenty-third, whose last is seven
                // minutes before midnight at the least, it cannot be.)
                Some(waiting) if booked.glows && !waiting.glows => self.booked = Some(booked),
                Some(_) => {}
                None => {
                    if turns.due(Act::Sleigh, now) == Word::Go {
                        self.set_out(booked, now, Some(wall));
                        return Next::Flying;
                    }
                    self.booked = Some(booked);
                }
            }
        }
        if let Some(booked) = self.booked {
            match turns.word(Act::Sleigh) {
                Word::Go => {
                    self.booked = None;
                    self.set_out(booked, now, Some(wall));
                    return Next::Flying;
                }
                Word::Wait => {}
                Word::Gone => self.booked = None,
            }
        }
        if !self.hourly {
            return Next::Nothing;
        }
        match self.due(wall) {
            // The next moment is still to come: the ones gone by (the app
            // was not open, the window not seen) are not made up.
            Due::In(wait) => Next::At(now + Duration::from_secs_f64(wait)),
            Due::Now { .. } => Next::Flying,
        }
    }

    /// What one of the flights has, whether or not it lets it go, by what it is
    /// worked out from.
    fn has(&self, flight: (i64, usize)) -> Load {
        if cookie::instead(self.seed, flight) {
            Load::Cookie(cookie::Drop::sure(self.seed, flight))
        } else {
            Load::Present(present::Drop::sure(self.seed, flight.0, flight.1))
        }
    }

    /// What one of an hour's flights lets go by itself, if it does.
    fn load_of(&self, hour: i64, which: usize) -> Option<Load> {
        let flight = self.flight_of(hour, which);
        if !cookie::instead(self.seed, flight) {
            return self.drop_of(hour, which).map(Load::Present);
        }
        let goes = self.is_best(hour) || present::by_itself(self.seed, flight);
        goes.then(|| self.has(flight))
    }

    /// Let time pass with nothing else to take turns with: a flight sets
    /// out at its moment.
    #[cfg(test)]
    pub fn tend(&mut self, now: Instant, wall: Option<Wall>, grounded: Option<Grounded>) -> Next {
        self.tend_in_turn(now, wall, grounded, &mut Turns::default())
    }

    /// A flight sets out now.
    fn set_out(&mut self, booked: Booked, now: Instant, wall: Option<Wall>) {
        self.flight = Some(Flight {
            way: booked.way,
            began: now,
            looked: (now, wall.map(|wall| wall.secs())),
            held: None,
            drop: booked.drop,
            spare: Some(booked.spare),
            glows: booked.glows,
        });
    }

    /// For tests: a flight falls due now, on the way a seed gives, and
    /// sets out when it is its turn. (Not if one waits already.)
    pub fn book(&mut self, now: Instant, seed: u64, turns: &mut Turns) {
        if self.booked.is_some() {
            return;
        }
        let booked = Booked {
            way: Way::of(seed, 0, 0),
            drop: None,
            spare: Load::Present(present::Drop::sure(seed, 0, 0)),
            glows: self.span.is_some_and(|span| span.best()),
        };
        if turns.due(Act::Sleigh, now) == Word::Go {
            self.set_out(booked, now, None);
        } else {
            self.booked = Some(booked);
        }
    }

    /// Whether a flight is in the air: it is on, for the queue, until it
    /// is out of the window.
    pub fn flying(&self) -> bool {
        self.flight.is_some()
    }

    /// How long until the next flight falls due by the clock, in seconds;
    /// none if it does not fly by the clock.
    pub fn next_in(&self, wall: Option<Wall>) -> Option<f64> {
        match self.due(wall.filter(|_| self.hourly)?) {
            Due::Now { .. } => Some(0.0),
            Due::In(wait) => Some(wait),
        }
    }

    /// For tests: set out now on the way a seed gives, or be kept so far
    /// along it for a picture. (Kept nowhere that is a place, it is kept
    /// at the start.)
    pub fn fly(&mut self, now: Instant, seed: u64, held: Option<f32>) {
        let held = held.map(|along| if along.is_nan() { 0.0 } else { along });
        self.flight = Some(Flight {
            way: Way::of(seed, 0, 0),
            began: now,
            looked: (now, None),
            held: held.map(|along| along.clamp(0.0, 1.0)),
            drop: None,
            spare: Some(Load::Present(present::Drop::sure(seed, 0, 0))),
            glows: self.span.is_some_and(|span| span.best()),
        });
    }

    /// Whether the flight in the air has something still to let go by
    /// itself.
    #[cfg(test)]
    pub fn carries(&self) -> bool {
        self.flight
            .as_ref()
            .is_some_and(|flight| flight.drop.is_some())
    }

    /// Whether the flight in the air has its present or its cookie still to
    /// give, by itself or caught: only then can it be caught, and only then does
    /// where that could land need looking for.
    pub fn gives(&self) -> bool {
        self.flight
            .as_ref()
            .is_some_and(|flight| flight.spare.is_some())
    }

    /// What the flight in the air gives if it is caught now, as it
    /// leaves the sleigh where that is, or at the window's edge while its pile
    /// is outside (only the team before it has come in, or its end is all that
    /// is left): it is seen at once. It is still there until it `gave` it.
    pub fn caught(
        &self,
        now: Instant,
        viewport: (u32, u32),
        scale: f32,
    ) -> Option<present::Leaving> {
        let flight = self.flight.as_ref()?;
        let spare = flight.spare?;
        let pixel = pixel(viewport, scale)?;
        let sleigh = flight.way.place(flight.along(now)?, viewport, pixel);
        let left = spare.leaving(sleigh, pixel, now);
        Some(present::Leaving {
            from: (left.from.0.clamp(0.0, viewport.0 as f32), left.from.1),
            sure: true,
            ..left
        })
    }

    /// The flight in the air has given what it had, and has no more.
    pub fn gave(&mut self) {
        if let Some(flight) = &mut self.flight {
            (flight.drop, flight.spare) = (None, None);
        }
    }

    /// For tests: have the flight in the air let this present go on its
    /// way. (One set out by `fly` has none of its own.)
    pub fn carry(&mut self, drop: present::Drop) {
        if let Some(flight) = &mut self.flight {
            let load = Some(Load::Present(drop));
            (flight.drop, flight.spare) = (load, load);
        }
    }

    /// For tests: or this cookie.
    pub fn carry_cookie(&mut self, cookie: cookie::Drop) {
        if let Some(flight) = &mut self.flight {
            let load = Some(Load::Cookie(cookie));
            (flight.drop, flight.spare) = (load, load);
        }
    }

    /// What the flight lets go by itself, once it is as far along as
    /// it lets it go, and only once: where it leaves from and when that was.
    /// (If it is not taken, for want of a place, it can still be caught.) A
    /// flight that is over before then (cut short, as any flight may be)
    /// has let nothing go, and nothing is made up for it later.
    pub fn lets_go(
        &mut self,
        now: Instant,
        viewport: (u32, u32),
        scale: f32,
    ) -> Option<present::Leaving> {
        let flight = self.flight.as_mut()?;
        let pixel = pixel(viewport, scale)?;
        let drop = flight.drop.filter(|_| flight.held.is_none())?;
        let along = drop.along();
        if flight.along(now)? < along {
            return None;
        }
        flight.drop = None;
        let sleigh = flight.way.place(along, viewport, pixel);
        let at = flight.began + CROSSING.mul_f32(along);
        Some(present::Leaving {
            sure: flight.glows,
            ..drop.leaving(sleigh, pixel, at)
        })
    }

    /// For tests: fly by the clock from now on, as in the app, at the
    /// moments a seed gives.
    pub fn by_clock(&mut self, seed: u64) {
        *self = Self::new(seed, true);
    }

    /// Put it away, if it is in the air.
    pub fn land(&mut self) {
        self.flight = None;
    }

    /// What to draw, if it is in the air and the window has room for it.
    pub fn look(&self, now: Instant, viewport: (u32, u32), scale: f32) -> Option<Look> {
        let flight = self.flight.as_ref()?;
        let pixel = pixel(viewport, scale)?;
        let (x, y) = flight.way.place(flight.along(now)?, viewport, pixel);
        Some(Look {
            x,
            y,
            pixel,
            frame: frame(flight.since(now)),
        })
    }

    /// Where it is, or when it next sets out, or why it does not, in a
    /// line, for diagnostics.
    pub fn describe(
        &self,
        now: Instant,
        wall: Option<Wall>,
        grounded: Option<Grounded>,
        viewport: (u32, u32),
        scale: f32,
    ) -> String {
        if let Some(grounded) = grounded {
            return format!("santa: none: {}", grounded.why());
        }
        let flight = self.flight.as_ref();
        let look = self.look(now, viewport, scale);
        if let Some((flight, look)) = flight.zip(look) {
            return format!(
                "santa: flying along={:.2}{} at={:.0},{:.0} size={}x{} frame={}",
                flight.along(now).unwrap_or(1.0),
                if flight.held.is_some() { " (held)" } else { "" },
                look.x / scale,
                look.y / scale,
                (WIDTH as u32 * look.pixel) as f32 / scale,
                (HEIGHT as u32 * look.pixel) as f32 / scale,
                look.frame,
            );
        }
        let waits = if self.booked.is_some() {
            ", one waiting for its turn"
        } else {
            ""
        };
        match wall.filter(|_| self.hourly).map(|wall| self.due(wall)) {
            Some(Due::Now { .. }) => format!("santa: none{waits}, next now"),
            Some(Due::In(wait)) => format!("santa: none{waits}, next in {wait:.0}s"),
            None => format!("santa: none{waits}, and none by the clock"),
        }
    }
}

#[cfg(test)]
pub(crate) mod same;

#[cfg(test)]
mod tests {
    use super::*;

    /// A window of 1300 by 800 points at two pixels to a point.
    const WINDOW: (u32, u32) = (2600, 1600);
    /// An hour of the clock, some time in 2027.
    const HOUR: i64 = 1_800_000_000;

    fn wall(hour: i64, into: f64) -> Option<Wall> {
        Some(Wall { hour, into })
    }

    /// The first hour from `HOUR` on with one flight (or with two), and
    /// its moments.
    fn an_hour_with(two: bool) -> (i64, Moments) {
        (0..)
            .map(|hours| HOUR + hours * 3600)
            .map(|hour| (hour, Moments::of(SEED, hour)))
            .find(|(_, moments)| moments.second.is_some() == two)
            .unwrap()
    }

    #[test]
    fn every_hour_has_one_flight_or_two_anywhere_in_it_and_never_two_close_together() {
        // Twenty years of hours.
        let hours = 175_000;
        let (mut two, mut changed) = (0, 0);
        let mut minutes = [0usize; 60];
        let mut last = f64::MIN;
        let (mut by_hour, mut by_day) = (0.0, 0.0);
        for count in 0..hours {
            let hour = HOUR + count * 3600;
            let moments = Moments::of(SEED, hour);
            // The same whenever it is asked for.
            assert_eq!(moments, Moments::of(SEED, hour));
            assert!((0.0..3600.0).contains(&moments.first), "{moments:?}");
            if let Some(second) = moments.second {
                assert!(second < 3600.0 && second - moments.first >= APART);
                two += 1;
            }
            changed += usize::from(moments != Moments::drawn(SEED, hour));
            // No two flights anywhere are close together, in one hour
            // or either side of the turn of one.
            for (_, at) in moments.each() {
                let at = (count * 3600) as f64 + at;
                assert!(at - last >= APART - 1e-6, "{last} {at}");
                last = at;
                minutes[(at % 3600.0 / 60.0) as usize] += 1;
            }
            // One hour's are not the next one's, nor the same hour's a
            // day later.
            by_hour += (moments.first - Moments::of(SEED, hour + 3600).first).abs();
            by_day += (moments.first - Moments::of(SEED, hour + 86_400).first).abs();
            assert_ne!(moments.first, Moments::of(SEED, hour + 3600).first);
            assert_ne!(moments.first, Moments::of(SEED, hour + 86_400).first);
        }
        // About a third of the hours have two: one every forty-five minutes.
        let share = two as f64 / hours as f64;
        assert!((0.32..=0.35).contains(&share), "{share}");
        let every = 60.0 / (1.0 + share);
        assert!((44.5..=45.5).contains(&every), "{every}");
        // Every minute of the hour is as likely as any other: of some
        // 230,000 flights each has about 3,900. (The first two and the
        // last two have a few fewer: there a flight may come too close
        // to one of the next hour, or the last, and one of the two is
        // put elsewhere, which changes one hour in so many.)
        let flights: usize = minutes.iter().sum();
        for (minute, count) in minutes.iter().enumerate() {
            let share = *count as f64 * 60.0 / flights as f64;
            let least = if !(2..58).contains(&minute) {
                0.9
            } else {
                0.95
            };
            assert!((least..=1.05).contains(&share), "minute {minute}: {share}");
        }
        let changed = changed as f64 / hours as f64;
        assert!((0.005..=0.011).contains(&changed), "{changed}");
        // (Two chance moments in an hour are twenty minutes apart, give
        // or take; the earlier of two comes sooner than one alone.)
        let (by_hour, by_day) = (by_hour / hours as f64, by_day / hours as f64);
        assert!(by_hour > 900.0 && by_day > 900.0, "{by_hour} {by_day}");
        // Each hour has as many as chance gave it, whatever its
        // neighbours have.
        for count in 0..2000 {
            let hour = HOUR + count * 3600;
            let (drawn, moments) = (Moments::drawn(SEED, hour), Moments::of(SEED, hour));
            assert_eq!(drawn.second.is_some(), moments.second.is_some());
        }
        // Another seed has other moments, and the two flights of an hour
        // go different ways.
        assert_ne!(Moments::of(SEED, HOUR), Moments::of(SEED + 1, HOUR));
        assert_ne!(Way::of(SEED, HOUR, 0), Way::of(SEED, HOUR, 1));
        assert_eq!(Way::of(SEED, HOUR, 1), Way::of(SEED, HOUR, 1));
    }

    #[test]
    fn of_two_flights_too_close_either_side_of_the_hour_one_is_put_elsewhere_in_its_own() {
        let (mut earlier, mut later, mut both_ends) = (0, 0, 0);
        for count in 0..175_000 {
            let hour = HOUR + count * 3600;
            let before = (
                Moments::drawn(SEED, hour - 3600),
                Moments::of(SEED, hour - 3600),
            );
            let after = (Moments::drawn(SEED, hour), Moments::of(SEED, hour));
            let gap = after.0.first + 3600.0 - before.0.last();
            if gap >= APART {
                continue;
            }
            // One of the two is where chance had it, and the other is
            // not: it is somewhere in the middle fifty minutes of its
            // own hour, and its hour has as many flights as it had.
            let kept_before = before.1.each().any(|(_, at)| at == before.0.last());
            let kept_after = after.1.each().any(|(_, at)| at == after.0.first);
            assert!(kept_before != kept_after, "{before:?} {after:?}");
            let (drawn, moved) = if kept_after { before } else { after };
            assert_eq!(drawn.second.is_some(), moved.second.is_some());
            // (The hour's other flight, if it has one, stays.)
            let stays: Vec<f64> = match drawn.second {
                None => vec![],
                Some(_) if kept_after => vec![drawn.first],
                Some(second) => vec![second],
            };
            let new: Vec<f64> = moved
                .each()
                .map(|(_, at)| at)
                .filter(|at| !stays.contains(at))
                .collect();
            // (An hour with two may have both put elsewhere, one for
            // each end of it: that is rarer still.)
            if stays
                .iter()
                .all(|at| moved.each().any(|(_, moved)| moved == *at))
            {
                assert_eq!(new.len(), 1, "{drawn:?} {moved:?}");
            } else {
                both_ends += 1;
            }
            for at in new {
                assert!((APART..=3600.0 - APART).contains(&at), "{at}");
            }
            *if kept_after { &mut earlier } else { &mut later } += 1;
        }
        // Which of the two gives way is chance: about as often either.
        assert!(earlier > 500 && later > 500, "{earlier} {later}");
        assert!(both_ends < 20, "{both_ends}");
        // Elsewhere is anywhere in those fifty minutes that is five
        // minutes clear of the hour's other flight.
        assert_eq!(Moments::elsewhere(0.0, None), 300.0);
        assert_eq!(Moments::elsewhere(0.5, None), 1800.0);
        assert!(Moments::elsewhere(0.999_999, None) < 3300.0);
        for other in [0.0, 200.0, 450.0, 1800.0, 3100.0, 3599.0] {
            for step in 0..1000 {
                let at = Moments::elsewhere(f64::from(step) / 1000.0, Some(other));
                assert!((300.0..=3300.0).contains(&at), "{at}");
                assert!((at - other).abs() >= APART, "{at} by {other}");
            }
        }
    }

    #[test]
    fn it_sets_out_at_each_of_an_hours_moments_once_and_waits_for_the_next() {
        let start = Instant::now();
        let (hour, moments) = an_hour_with(true);
        let (first, second) = (moments.first, moments.second.unwrap());
        let mut santa = Santa::new(SEED, true);
        // Before a moment it waits for it, and asks for nothing sooner.
        let next = santa.tend(start, wall(hour, first - 100.0), None);
        assert_eq!(next, Next::At(start + Duration::from_secs(100)));
        assert_eq!(santa.look(start, WINDOW, 2.0), None);
        // At its moment it sets out, and is drawn until it is across.
        let began = start + Duration::from_secs(100);
        assert_eq!(santa.tend(began, wall(hour, first), None), Next::Flying);
        assert!(santa.look(began, WINDOW, 2.0).is_some());
        // (Looked at sixty times a second, as it is drawn.)
        let frame = Duration::from_micros(16_667);
        let mut now = began;
        while now + frame < began + CROSSING {
            now += frame;
            let into = first + (now - began).as_secs_f64();
            assert_eq!(santa.tend(now, wall(hour, into), None), Next::Flying);
        }
        // Then it is gone, and the next is the hour's second: not the
        // first again, and not the next hour's.
        let over = began + CROSSING;
        let next = santa.tend(over, wall(hour, first + 8.0), None);
        let wait = second - (first + 8.0);
        assert_eq!(next, Next::At(over + Duration::from_secs_f64(wait)));
        assert_eq!(santa.look(over, WINDOW, 2.0), None);
        // Not even if the clock were put back to its moment.
        assert_ne!(santa.tend(over, wall(hour, first), None), Next::Flying);
        // The second has its flight too, by another way.
        let again = over + Duration::from_secs_f64(wait);
        assert_eq!(santa.tend(again, wall(hour, second), None), Next::Flying);
        let (a, b) = (santa.look(again, WINDOW, 2.0), Way::of(SEED, hour, 1));
        assert_eq!(a.map(|look| look.y), Some(b.place(0.0, WINDOW, 6).1));
        // And after it, the next is the next hour's first.
        let over = again + CROSSING;
        let next = santa.tend(over, wall(hour, second + 8.0), None);
        let wait = 3600.0 - (second + 8.0) + Moments::of(SEED, hour + 3600).first;
        assert_eq!(next, Next::At(over + Duration::from_secs_f64(wait)));
        for at in [first, second] {
            assert_ne!(santa.tend(over, wall(hour, at), None), Next::Flying);
        }
        // An hour with one flight has one.
        let (hour, moments) = an_hour_with(false);
        let mut santa = Santa::new(SEED, true);
        assert_eq!(
            santa.tend(start, wall(hour, moments.first), None),
            Next::Flying
        );
        let over = start + CROSSING;
        let next = santa.tend(over, wall(hour, moments.first + 8.0), None);
        let wait = 3600.0 - (moments.first + 8.0) + Moments::of(SEED, hour + 3600).first;
        assert_eq!(next, Next::At(over + Duration::from_secs_f64(wait)));
    }

    #[test]
    fn a_flight_due_while_something_else_is_on_waits_its_turn_and_is_the_flight_it_would_have_been()
    {
        use crate::turns::{Facts, PAUSE};
        let start = Instant::now();
        let (hour, moments) = an_hour_with(false);
        let after = |secs: f64| start + Duration::from_secs_f64(secs);
        let at = |secs: f64| wall(hour, moments.first + secs);
        let mut reindeer = Facts::default();
        reindeer.on[Act::Reindeer.index()] = true;
        // The flight as it is with nothing else on.
        let mut alone = Santa::new(SEED, true);
        assert_eq!(alone.tend(start, at(0.0), None), Next::Flying);
        // A reindeer is crossing the bottom at its moment: it does not
        // set out, and asks for no frame of its own while it waits.
        let mut turns = Turns::default();
        let mut santa = Santa::new(SEED, true);
        turns.tend(start, &reindeer);
        let next = santa.tend_in_turn(start, at(0.0), None, &mut turns);
        assert!(matches!(next, Next::At(_)), "{next:?}");
        assert!(!santa.flying() && turns.waits(Act::Sleigh));
        for secs in [1.0, 5.0] {
            turns.tend(after(secs), &reindeer);
            let next = santa.tend_in_turn(after(secs), at(secs), None, &mut turns);
            assert!(matches!(next, Next::At(_)), "{next:?}");
            assert!(!santa.flying());
        }
        // The reindeer has gone: the pause, and then it flies, the way
        // it would have gone at its moment and with what it carried.
        let wake = match turns.settle(after(8.0), &Facts::default()) {
            Next::At(wake) => wake,
            next => panic!("{next:?}"),
        };
        let pause = wake.duration_since(after(8.0)).as_secs_f64();
        assert!((PAUSE.0..=PAUSE.1).contains(&pause), "{pause}");
        turns.tend(wake, &Facts::default());
        let next = santa.tend_in_turn(wake, at(8.0 + pause), None, &mut turns);
        assert_eq!(next, Next::Flying);
        assert!(santa.flying() && !turns.waits(Act::Sleigh));
        let two = Duration::from_secs(2);
        assert_eq!(
            santa.look(wake + two, WINDOW, 2.0),
            alone.look(start + two, WINDOW, 2.0)
        );
        assert!(santa.look(wake + two, WINDOW, 2.0).is_some());
        assert_eq!(santa.carries(), alone.carries());
        // The window is covered while one waits: it is missed, and does
        // not come when the window is seen again.
        let mut turns = Turns::default();
        let mut santa = Santa::new(SEED, true);
        turns.tend(start, &reindeer);
        santa.tend_in_turn(start, at(0.0), None, &mut turns);
        assert!(turns.waits(Act::Sleigh));
        let unseen = Some(Grounded::Unseen);
        let next = santa.tend_in_turn(after(1.0), at(1.0), unseen, &mut turns);
        assert_eq!(next, Next::Nothing);
        assert!(!turns.waits(Act::Sleigh));
        turns.tend(after(60.0), &Facts::default());
        let next = santa.tend_in_turn(after(60.0), at(60.0), None, &mut turns);
        assert!(matches!(next, Next::At(_)), "{next:?}");
        assert!(!santa.flying());
        // A step has one fall due while another flies: it waits, and a
        // second asked for meanwhile is not added to it.
        let mut turns = Turns::default();
        let mut santa = Santa::new(SEED, false);
        santa.fly(start, 3, None);
        let mut flying = Facts::default();
        flying.on[Act::Sleigh.index()] = true;
        turns.tend(start, &flying);
        santa.book(after(1.0), 5, &mut turns);
        santa.book(after(2.0), 6, &mut turns);
        assert!(turns.waits(Act::Sleigh));
        let line = turns.describe(after(3.0));
        assert!(line.contains("waiting=[sleigh 2.0s] next=sleigh"), "{line}");
    }

    #[test]
    fn the_eves_first_flight_takes_the_place_of_one_of_the_day_before_that_still_waits() {
        use crate::turns::Facts;
        let start = Instant::now();
        let after = |secs: f64| start + Duration::from_secs_f64(secs);
        let mut santa = Santa::new(SEED, true);
        santa.set_span(Some(Span {
            from: HOUR,
            to: HOUR + 86_400,
            till: 0,
            before: None,
            after: None,
        }));
        let (_, first) = santa.flights(HOUR).next().unwrap();
        // The last flight of the day before fell due seconds before
        // midnight with a reindeer crossing, and waits.
        let mut turns = Turns::default();
        let mut reindeer = Facts::default();
        reindeer.on[Act::Reindeer.index()] = true;
        turns.tend(start, &reindeer);
        assert_eq!(turns.due(Act::Sleigh, start), Word::Wait);
        santa.booked = Some(Booked {
            way: Way::of(SEED, HOUR - 3600, 0),
            drop: None,
            spare: Load::Present(present::Drop::sure(SEED, HOUR, 0)),
            glows: false,
        });
        // The Eve's first falls due while it does: still one flight
        // waits, since when the other did, and it is the Eve's.
        turns.tend(after(40.0), &Facts::default());
        let next = santa.tend_in_turn(after(40.0), wall(HOUR, first), None, &mut turns);
        assert!(matches!(next, Next::At(_)), "{next:?}");
        assert!(santa.booked.is_some_and(|booked| booked.glows));
        let line = turns.describe(after(40.0));
        assert!(
            line.contains("waiting=[sleigh 40.0s] next=sleigh"),
            "{line}"
        );
        let line = santa.describe(after(40.0), wall(HOUR, first + 1.0), None, WINDOW, 2.0);
        assert!(
            line.starts_with("santa: none, one waiting for its turn, next in "),
            "{line}"
        );
        // It flies when the pause is over, with the glow of the Eve.
        let wake = match turns.settle(after(40.0), &Facts::default()) {
            Next::At(wake) => wake,
            next => panic!("{next:?}"),
        };
        turns.tend(wake, &Facts::default());
        let into = first + wake.duration_since(after(40.0)).as_secs_f64();
        let next = santa.tend_in_turn(wake, wall(HOUR, into), None, &mut turns);
        assert_eq!(next, Next::Flying);
        assert!(santa.flight.as_ref().is_some_and(|flight| flight.glows));
        // One of the Eve's own that waits is not put out by the next of
        // them (which cannot come so soon: see `turns::SLEIGH_WAITS`).
        let mut other = Santa::new(SEED, true);
        other.set_span(santa.span);
        let waiting = Booked {
            way: Way::of(SEED, HOUR, 5),
            drop: None,
            spare: Load::Present(present::Drop::sure(SEED, HOUR, 0)),
            glows: true,
        };
        other.booked = Some(waiting);
        let mut turns = Turns::default();
        turns.tend(start, &reindeer);
        turns.due(Act::Sleigh, start);
        other.tend_in_turn(after(1.0), wall(HOUR, first), None, &mut turns);
        assert_eq!(other.booked.map(|booked| booked.way), Some(waiting.way));
    }

    #[test]
    fn a_moment_that_was_missed_is_not_made_up_and_the_next_is_not_missed_for_it() {
        let now = Instant::now();
        let (hour, moments) = an_hour_with(true);
        let (first, second) = (moments.first, moments.second.unwrap());
        // The app is opened after the hour's first moment: its second.
        let mut santa = Santa::new(SEED, true);
        let next = santa.tend(now, wall(hour, first + 60.0), None);
        assert_eq!(
            next,
            Next::At(now + Duration::from_secs_f64(second - first - 60.0))
        );
        assert_eq!(santa.tend(now, wall(hour, second), None), Next::Flying);
        // The window could not be seen at the moment: nothing is asked
        // for while it cannot, and seen again a little later, it waits for
        // the next.
        let mut santa = Santa::new(SEED, true);
        let unseen = Some(Grounded::Unseen);
        assert_eq!(santa.tend(now, wall(hour, first), unseen), Next::Nothing);
        assert_eq!(
            santa.tend(now, wall(hour, first + 0.5), unseen),
            Next::Nothing
        );
        let next = santa.tend(now, wall(hour, first + 5.0), None);
        assert_eq!(
            next,
            Next::At(now + Duration::from_secs_f64(second - first - 5.0))
        );
        assert_eq!(santa.look(now, WINDOW, 2.0), None);
        // Nor in a window too small for it.
        let mut santa = Santa::new(SEED, true);
        let small = Some(Grounded::Small);
        assert_eq!(santa.tend(now, wall(hour, first), small), Next::Nothing);
        assert_eq!(santa.look(now, WINDOW, 2.0), None);
        // A little late (the app was busy) it still sets out.
        let mut santa = Santa::new(SEED, true);
        assert_eq!(santa.tend(now, wall(hour, first + 1.0), None), Next::Flying);
        // After the hour's second moment, the next is the next hour's.
        let mut santa = Santa::new(SEED, true);
        let next = santa.tend(now, wall(hour, second + 60.0), None);
        let wait = 3600.0 - second - 60.0 + Moments::of(SEED, hour + 3600).first;
        assert_eq!(next, Next::At(now + Duration::from_secs_f64(wait)));
    }

    #[test]
    fn a_flight_is_over_once_the_window_is_not_seen_and_never_carries_on_from_mid_air() {
        let start = Instant::now();
        let (hour, moments) = an_hour_with(false);
        let at = moments.first;
        let secs = |secs: f64| Duration::from_secs_f64(secs);
        let flying = |santa: &mut Santa| {
            assert_eq!(santa.tend(start, wall(hour, at), None), Next::Flying);
            assert_eq!(
                santa.tend(start + secs(0.5), wall(hour, at + 0.5), None),
                Next::Flying
            );
        };
        // The window is covered two seconds into a flight: the flight is
        // over there and then, and uncovered a second later there is no
        // sleigh in the middle of it, nor a flight begun again.
        let mut santa = Santa::new(SEED, true);
        flying(&mut santa);
        let unseen = Some(Grounded::Unseen);
        assert_eq!(
            santa.tend(start + secs(1.0), wall(hour, at + 1.0), unseen),
            Next::Nothing
        );
        assert_eq!(santa.look(start + secs(1.0), WINDOW, 2.0), None);
        let next = santa.tend(start + secs(1.5), wall(hour, at + 1.5), None);
        assert!(matches!(next, Next::At(_)), "{next:?}");
        assert_eq!(santa.look(start + secs(1.5), WINDOW, 2.0), None);
        // The same when the window is made too small, or the snow is
        // turned off.
        for grounded in [Grounded::Small, Grounded::Off, Grounded::Season] {
            let mut santa = Santa::new(SEED, true);
            flying(&mut santa);
            let next = santa.tend(start + secs(1.0), wall(hour, at + 1.0), Some(grounded));
            assert_eq!(next, Next::Nothing);
            assert_eq!(santa.look(start + secs(1.0), WINDOW, 2.0), None);
        }
        // The Mac sleeps in the middle of a flight (the lid is closed):
        // the app's own time stands still, the clock on the wall does
        // not. Three hours later there is no sleigh in mid-air.
        let mut santa = Santa::new(SEED, true);
        flying(&mut santa);
        let woken = start + secs(0.6);
        let next = santa.tend(woken, wall(hour + 3 * 3600, at + 0.6), None);
        assert_ne!(next, Next::Flying);
        assert_eq!(santa.look(woken, WINDOW, 2.0), None);
        // The app stands still for more than a second (nothing was
        // drawn): over as well. For less, it carries on.
        let mut santa = Santa::new(SEED, true);
        flying(&mut santa);
        let next = santa.tend(start + secs(1.4), wall(hour, at + 1.4), None);
        assert_eq!(next, Next::Flying);
        let next = santa.tend(start + secs(2.5), wall(hour, at + 2.5), None);
        assert!(matches!(next, Next::At(_)), "{next:?}");
        assert_eq!(santa.look(start + secs(2.5), WINDOW, 2.0), None);
        // One kept somewhere for a picture stays however long it is
        // until the picture is taken, but not in a window that cannot
        // show it.
        let mut santa = Santa::new(SEED, false);
        santa.fly(start, 1, Some(0.5));
        assert_eq!(santa.tend(start + secs(60.0), None, None), Next::Nothing);
        assert!(santa.look(start + secs(60.0), WINDOW, 2.0).is_some());
        assert_eq!(santa.tend(start + secs(61.0), None, unseen), Next::Nothing);
        assert_eq!(santa.look(start + secs(61.0), WINDOW, 2.0), None);
    }

    #[test]
    fn it_never_flies_out_of_season_or_with_the_snow_off() {
        let now = Instant::now();
        for grounded in [Grounded::Season, Grounded::Off] {
            let mut santa = Santa::new(SEED, true);
            // Not at its moments, nor any other second of a day.
            for sec in 0..24 * 3600 {
                let wall = wall(HOUR + sec / 3600 * 3600, (sec % 3600) as f64);
                assert_eq!(santa.tend(now, wall, Some(grounded)), Next::Nothing);
                assert_eq!(santa.look(now, WINDOW, 2.0), None);
            }
            for hours in 0..48 {
                let hour = HOUR + hours * 3600;
                for (_, at) in Moments::of(SEED, hour).each() {
                    assert_eq!(
                        santa.tend(now, wall(hour, at), Some(grounded)),
                        Next::Nothing
                    );
                }
            }
        }
        // Offscreen there are none by the clock, only those asked for.
        let mut santa = Santa::new(SEED, false);
        for hours in 0..48 {
            let hour = HOUR + hours * 3600;
            for (_, at) in Moments::of(SEED, hour).each() {
                assert_eq!(santa.tend(now, wall(hour, at), None), Next::Nothing);
                assert_eq!(santa.look(now, WINDOW, 2.0), None);
            }
        }
        santa.fly(now, 7, None);
        assert_eq!(santa.tend(now, None, None), Next::Flying);
        assert_eq!(santa.tend(now + CROSSING, None, None), Next::Nothing);
        // Asked to, it does fly by the clock.
        santa.by_clock(SEED);
        let at = Moments::of(SEED, HOUR).first;
        assert_eq!(santa.tend(now, wall(HOUR, at), None), Next::Flying);
    }

    #[test]
    fn a_flight_asks_for_frames_and_between_flights_only_for_the_next_moment() {
        let now = Instant::now();
        assert_eq!(Next::Flying.asks(), (true, None));
        assert_eq!(Next::At(now).asks(), (false, Some(now)));
        assert_eq!(Next::Nothing.asks(), (false, None));
        // In the air, a frame at once; landed, none; and while it is
        // waiting, one at the moment it waits for.
        let mut santa = Santa::new(SEED, false);
        santa.fly(now, 1, None);
        assert_eq!(santa.tend(now, None, None).asks(), (true, None));
        santa.land();
        assert_eq!(santa.tend(now, None, None).asks(), (false, None));
        santa.fly(now, 1, None);
        assert_eq!(santa.tend(now + CROSSING, None, None).asks(), (false, None));
        let mut santa = Santa::new(SEED, true);
        let at = Moments::of(SEED, HOUR).first;
        let asks = santa.tend(now, wall(HOUR, at - 30.0), None).asks();
        assert_eq!(asks, (false, Some(now + Duration::from_secs(30))));
        // Nothing while the window cannot be seen.
        let asks = santa
            .tend(now, wall(HOUR, at - 30.0), Some(Grounded::Unseen))
            .asks();
        assert_eq!(asks, (false, None));
    }

    #[test]
    fn it_says_where_it_is_or_when_it_is_due_or_why_it_does_not_fly() {
        let now = Instant::now();
        let (hour, moments) = an_hour_with(false);
        let at = moments.first;
        let mut santa = Santa::new(SEED, true);
        let says = |santa: &Santa, into: f64, grounded: Option<Grounded>| {
            santa.describe(now, wall(hour, into), grounded, WINDOW, 2.0)
        };
        assert_eq!(says(&santa, at - 90.0, None), "santa: none, next in 90s");
        assert_eq!(says(&santa, at + 0.5, None), "santa: none, next now");
        // Why not, whatever the clock says: the first reason there is.
        for (grounded, why) in [
            (Grounded::Season, "santa: none: it is not the season"),
            (Grounded::Off, "santa: none: Snow is off"),
            (Grounded::Small, "santa: none: the window is too small"),
            (Grounded::Unseen, "santa: none: the window cannot be seen"),
        ] {
            for into in [at - 90.0, at + 0.5, at + 90.0] {
                assert_eq!(says(&santa, into, Some(grounded)), why);
            }
        }
        // In the air: how far along, where and how large in points, and
        // which frame.
        santa.tend(now, wall(hour, at), None);
        let line = says(&santa, at, None);
        assert!(
            line.starts_with("santa: flying along=0.00 at=-528,"),
            "{line}"
        );
        assert!(line.ends_with(" size=528x150 frame=0"), "{line}");
        // After it, the next hour's.
        santa.tend(now + CROSSING, wall(hour, at + 8.0), None);
        let wait = 3600.0 - at - 8.0 + Moments::of(SEED, hour + 3600).first;
        assert_eq!(
            says(&santa, at + 8.0, None),
            format!("santa: none, next in {wait:.0}s")
        );
        // Offscreen, none by the clock; one kept for a picture says so.
        let mut santa = Santa::new(SEED, false);
        assert_eq!(says(&santa, at, None), "santa: none, and none by the clock");
        santa.fly(now, 1, Some(0.5));
        let line = says(&santa, at, None);
        assert!(
            line.starts_with("santa: flying along=0.50 (held) at=386,"),
            "{line}"
        );
    }

    #[test]
    fn it_flies_from_low_on_the_left_to_high_on_the_right_out_of_sight_at_both_ends() {
        for seed in 0..500 {
            let way = Way::of(seed, HOUR + seed as i64 * 3600, seed as usize % 2);
            assert!((COMES_IN.0..=COMES_IN.1).contains(&way.from), "{way:?}");
            assert!((GOES_OUT.0..=GOES_OUT.1).contains(&way.to), "{way:?}");
            for (viewport, scale) in [(WINDOW, 2.0), ((1300, 800), 1.0), ((1400, 900), 2.0)] {
                let pixel = pixel(viewport, scale).unwrap();
                let (wide, high) = (
                    (WIDTH as u32 * pixel) as f32,
                    (HEIGHT as u32 * pixel) as f32,
                );
                let (width, height) = (viewport.0 as f32, viewport.1 as f32);
                // All of it is left of the window at the start, in its
                // lower part, and right of it at the end, in its upper.
                let (x, y) = way.place(0.0, viewport, pixel);
                assert!(x + wide <= 0.0, "{x}");
                assert!(y + high / 2.0 >= height * 0.59, "{y}");
                let (x, y) = way.place(1.0, viewport, pixel);
                assert!(x >= width, "{x}");
                assert!(y + high / 2.0 <= height * 0.41, "{y}");
                // On the way it is on whole pixels, goes steadily right
                // and up, and by the middle is in the middle.
                let steps = 480;
                let mut was = way.place(0.0, viewport, pixel);
                let stride = (width + wide) / steps as f32;
                for step in 1..=steps {
                    let now = way.place(step as f32 / steps as f32, viewport, pixel);
                    assert_eq!((now.0.fract(), now.1.fract()), (0.0, 0.0));
                    assert!((now.0 - was.0 - stride).abs() <= 1.0, "{was:?} {now:?}");
                    assert!(now.1 <= was.1 && was.1 - now.1 <= stride, "{was:?} {now:?}");
                    was = now;
                }
                let (x, _) = way.place(0.5, viewport, pixel);
                assert!((x + wide / 2.0 - width / 2.0).abs() <= 1.0);
            }
        }
        // Not every flight goes the same way.
        let (a, b) = (Way::of(SEED, 0, 0), Way::of(SEED, 3600, 0));
        assert!((a.from - b.from).abs() > 0.001 && (a.to - b.to).abs() > 0.001);
    }

    #[test]
    fn it_takes_eight_seconds_and_its_frames_follow_the_clock() {
        let now = Instant::now();
        let mut santa = Santa::new(SEED, false);
        santa.fly(now, 3, None);
        let look =
            |santa: &Santa, ms: u64| santa.look(now + Duration::from_millis(ms), WINDOW, 2.0);
        let frames: Vec<usize> = (0..10)
            .map(|n| look(&santa, n * 120).unwrap().frame)
            .collect();
        assert_eq!(frames, [0, 1, 2, 3, 0, 1, 2, 3, 0, 1]);
        assert_eq!(look(&santa, 119).unwrap().frame, 0);
        assert_eq!(frame(Duration::from_millis(7999)), 7999 / 120 % 4);
        // Steadily across: as far in each second as in any other.
        let xs: Vec<f32> = (0..8)
            .map(|sec| look(&santa, sec * 1000).unwrap().x)
            .collect();
        for pair in xs.windows(2) {
            assert!((pair[1] - pair[0] - (2600.0 + 1056.0) / 8.0).abs() <= 1.0);
        }
        assert!(look(&santa, 7999).is_some());
        assert_eq!(look(&santa, 8000), None);
        // Kept somewhere for a picture, it stays there.
        santa.fly(now, 3, Some(0.5));
        let held = look(&santa, 0).unwrap();
        assert_eq!(look(&santa, 60_000), Some(held));
        assert_eq!(held.x + 1056.0 / 2.0, 1300.0);
        assert_eq!(held.frame, frame(CROSSING / 2));
        santa.land();
        assert_eq!(look(&santa, 0), None);
    }

    #[test]
    fn kept_nowhere_that_is_a_place_it_is_at_the_start_of_its_way_and_nothing_breaks() {
        let now = Instant::now();
        let mut santa = Santa::new(SEED, false);
        santa.fly(now, 3, Some(0.0));
        let start = santa.look(now, WINDOW, 2.0);
        assert!(start.is_some());
        // Not a number at all: as at the start.
        santa.fly(now, 3, Some(f32::NAN));
        assert_eq!(santa.look(now, WINDOW, 2.0), start);
        santa.tend(now, None, None);
        assert_eq!(
            santa.look(now + Duration::from_secs(60), WINDOW, 2.0),
            start
        );
        // Past either end: at that end.
        santa.fly(now, 3, Some(f32::NEG_INFINITY));
        assert_eq!(santa.look(now, WINDOW, 2.0), start);
        santa.fly(now, 3, Some(1.0));
        let end = santa.look(now, WINDOW, 2.0);
        santa.fly(now, 3, Some(f32::INFINITY));
        assert_eq!(santa.look(now, WINDOW, 2.0), end);
    }

    #[test]
    fn a_click_is_on_it_where_it_is_drawn_or_near_and_not_in_the_empty_parts() {
        let look = Look {
            x: 100.0,
            y: 200.0,
            pixel: 6,
            frame: 0,
        };
        let rows = &art::FRAMES[0];
        let solid = |x: i64, y: i64| {
            let row = usize::try_from(y).ok().and_then(|y| rows.get(y));
            let at = usize::try_from(x).ok();
            row.zip(at)
                .and_then(|(row, x)| row.as_bytes().get(x))
                .is_some_and(|c| *c != b'.')
        };
        let near = NEAR as i64;
        let mut taken = 0;
        for y in -10..HEIGHT as i64 + 10 {
            for x in -10..WIDTH as i64 + 10 {
                let at = |n: i64, from: f32| from + (n as f32 + 0.5) * 6.0;
                let holds = look.holds((at(x, 100.0), at(y, 200.0)));
                let drawn = (-near..=near).any(|dy| (-near..=near).any(|dx| solid(x + dx, y + dy)));
                assert_eq!(holds, drawn, "{x},{y}");
                taken += usize::from(holds && (0..WIDTH as i64).contains(&x));
            }
        }
        // (A good part of its picture is empty, and takes none.)
        assert!(taken < WIDTH * HEIGHT * 3 / 4, "{taken}");
        for nowhere in [f32::NAN, f32::INFINITY, -1e30] {
            assert!(!look.holds((nowhere, 300.0)) && !look.holds((300.0, nowhere)));
        }
    }

    #[test]
    fn caught_it_gives_what_that_flight_has_from_where_it_is_and_one_only() {
        let start = Instant::now();
        let (mut designs, mut cookies) = ([false; present::DESIGNS], 0);
        for count in 0..60 {
            let hour = HOUR + count * 3600;
            let at = Moments::of(SEED, hour).first;
            let mut santa = Santa::new(SEED, true);
            assert!(santa.caught(start, WINDOW, 2.0).is_none() && !santa.gives());
            santa.tend(start, Some(Wall { hour, into: at }), None);
            for after in [0.4, 2.0, 4.0, 7.5, 7.98] {
                let now = start + Duration::from_secs_f64(after);
                let left = santa.caught(now, WINDOW, 2.0).unwrap();
                // The one it would let go, or would have.
                match santa.has((hour, 0)) {
                    Load::Present(own) => {
                        let left = (left.design, left.aim, left.baked);
                        assert_eq!(left, (own.design, own.aim, None));
                    }
                    Load::Cookie(own) => {
                        let kind = present::Kind::of(left.design);
                        assert_eq!(kind, present::Kind::Cookie);
                        assert_eq!((left.aim, left.baked), (own.aim, Some(own.seed)));
                    }
                }
                assert!(left.sure && left.at == now);
                // From the pile, or the window's edge while that is outside.
                let along = after as f32 / CROSSING.as_secs_f32();
                let sleigh = Way::of(SEED, hour, 0).place(along, WINDOW, 6);
                let pile = present::Leaving::off(sleigh, 6, left.design, now).from;
                let edge = pile.0.clamp(0.0, WINDOW.0 as f32);
                let off = (left.from.0 - edge).abs() + (left.from.1 - pile.1).abs();
                assert!(off < 1.0, "{after}: {left:?} {pile:?}");
                match designs.get_mut(left.design) {
                    Some(design) => *design = true,
                    None => cookies += 1,
                }
            }
            // Asked is not given; and given, there is no other, by itself
            // or caught.
            assert!(santa.gives());
            santa.gave();
            assert!(!santa.gives() && !santa.carries());
            assert!(santa.caught(start, WINDOW, 2.0).is_none());
            let late = start + Duration::from_secs_f64(7.9);
            assert_eq!(santa.lets_go(late, WINDOW, 2.0), None);
        }
        assert_eq!(designs, [true; present::DESIGNS]);
        assert!((5 * 12..5 * 32).contains(&cookies), "{cookies}");
    }

    #[test]
    fn it_is_three_points_a_pixel_and_smaller_in_a_small_window() {
        // By the window's size in points, at two pixels to a point and at
        // one: how many pixels each of its own is.
        let at = |width: u32, height: u32, scale: u32| {
            pixel((width * scale, height * scale), scale as f32)
        };
        assert_eq!(at(1300, 800, 2), Some(6));
        assert_eq!(at(1300, 800, 1), Some(3));
        assert_eq!(at(3000, 1800, 2), Some(6));
        // No wider than half the window: smaller by whole pixels.
        assert_eq!(at(1000, 700, 2), Some(5));
        assert_eq!(at(800, 600, 2), Some(4));
        assert_eq!(at(800, 600, 1), Some(2));
        assert_eq!(at(600, 500, 2), Some(3));
        // Nor higher than half of it.
        assert_eq!(at(1300, 250, 2), Some(5));
        // Below a point and a half to a pixel it does not fly.
        assert_eq!(at(520, 500, 2), None);
        assert_eq!(at(600, 500, 1), None);
        assert_eq!(at(1300, 140, 2), None);
        assert_eq!(at(0, 0, 2), None);
        for (viewport, scale) in [((2600, 1600), 2.0), ((1950, 1200), 1.5), ((1300, 800), 1.0)] {
            let pixel = pixel(viewport, scale).unwrap();
            assert!((WIDTH as u32 * pixel) as f32 <= viewport.0 as f32 * SHARE);
            assert!((pixel as f32 / scale - PIXEL).abs() <= 0.5);
        }
        // With no room there is nothing to draw, flight or no.
        let now = Instant::now();
        let mut santa = Santa::new(SEED, false);
        santa.fly(now, 1, Some(0.5));
        assert_eq!(santa.look(now, (1040, 1000), 2.0), None);
    }

    #[test]
    fn every_frame_is_as_large_as_it_says_and_of_the_palettes_colours() {
        assert_eq!((WIDTH, HEIGHT, art::FRAME_MS), (176, 50, 120));
        assert_eq!(art::FRAMES.len(), 4);
        for (index, frame) in art::FRAMES.iter().enumerate() {
            assert_eq!(frame.len(), HEIGHT);
            for row in frame {
                assert_eq!(row.len(), WIDTH, "frame {index}");
                assert!(
                    row.chars()
                        .all(|c| c == '.' || art::PALETTE.iter().any(|(key, _)| *key == c)),
                    "frame {index}: {row}"
                );
            }
            // Nothing is drawn on its edge: it is cut off nowhere.
            let edge = |row: &str| row.starts_with('.') && row.ends_with('.');
            assert!(frame.iter().all(|row| edge(row)));
            assert!(frame[0].chars().all(|c| c == '.'));
            assert!(frame[HEIGHT - 1].chars().all(|c| c == '.'));
        }
        // No colour twice, and none that no frame uses.
        for (index, (key, _)) in art::PALETTE.iter().enumerate() {
            assert!(art::PALETTE[..index].iter().all(|(other, _)| other != key));
            let used = |frame: &art::Frame| frame.iter().any(|row| row.contains(*key));
            assert!(art::FRAMES.iter().any(used), "{key}");
        }
    }

    #[test]
    fn its_pictures_are_as_they_were_drawn() {
        // Every picture of it is the same to the last byte as the art it
        // was made from (this number is worked out from that, not from
        // the frames here).
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for frame in 0..art::FRAMES.len() {
            let rgba = picture(frame);
            assert_eq!(rgba.len(), WIDTH * HEIGHT * 4);
            for byte in rgba {
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        assert_eq!(hash, 0x3b41_11ff_8d85_36e3);
        // A few places in the first one, by hand.
        let rgba = picture(0);
        let at = |x: usize, y: usize| -> [u8; 4] {
            rgba[(y * WIDTH + x) * 4..][..4].try_into().unwrap()
        };
        // A corner is see-through.
        assert_eq!(at(0, 0), [0, 0, 0, 0]);
        assert_eq!(at(WIDTH - 1, HEIGHT - 1), [0, 0, 0, 0]);
        // The first reindeer's nose, at the very front, is red.
        assert_eq!(at(170, 12), [0xff, 0x4d, 0x4d, 0xff]);
        assert_eq!(at(171, 13), [0xff, 0x4d, 0x4d, 0xff]);
        // The sleigh is the red of the pets' hat, and has a gold star.
        assert_eq!(at(12, 31), [0xd9, 0x3b, 0x3f, 0xff]);
        assert_eq!(at(38, 35), [0xf3, 0xcb, 0x6b, 0xff]);
        // The beard is white.
        assert_eq!(at(40, 19), [0xff, 0xff, 0xff, 0xff]);
        // The frames differ (it moves) and come round.
        assert_ne!(picture(0), picture(1));
        assert_eq!(picture(0), picture(4));
    }

    #[test]
    fn the_hour_is_the_clocks_own_even_half_an_hour_off_greenwich() {
        // 08:00:00 at Greenwich on the fifteenth of January 2027, and
        // twelve minutes, thirty-four and a quarter seconds after.
        let since = |secs: u64, millis: u32| Duration::new(HOUR as u64 + secs, millis * 1_000_000);
        let on_the_hour = Wall::at(since(0, 0), 0);
        assert_eq!((on_the_hour.hour, on_the_hour.into), (HOUR, 0.0));
        let later = Wall::at(since(754, 250), 0);
        assert_eq!((later.hour, later.into), (HOUR, 754.25));
        // A whole number of hours off Greenwich, the hours turn together.
        for ahead in [-8 * 3600, 3600, 9 * 3600] {
            assert_eq!(Wall::at(since(754, 250), ahead), later);
        }
        // In India (five and a half hours ahead) it is 13:42:34 then: the
        // clock's hour began at 13:00 there, half an hour before 08:00 at
        // Greenwich, and is 42 minutes old.
        let india = Wall::at(since(754, 250), 19_800);
        assert_eq!((india.hour, india.into), (HOUR - 1800, 2554.25));
        // In Newfoundland (three and a half hours behind) it is 04:42:34.
        let newfoundland = Wall::at(since(754, 250), -12_600);
        assert_eq!(
            (newfoundland.hour, newfoundland.into),
            (HOUR - 1800, 2554.25)
        );
        // In Nepal (five and three quarters ahead) it is 13:57:34.
        let nepal = Wall::at(since(754, 250), 20_700);
        assert_eq!((nepal.hour, nepal.into), (HOUR - 2700, 3454.25));
        // The last second of an hour, and the first of the next.
        let last = Wall::at(since(3599, 999), 0);
        assert_eq!((last.hour, last.into), (HOUR, 3599.999));
        assert_eq!(Wall::at(since(3600, 0), 0).hour, HOUR + 3600);
        // And this Mac's clock says a time within its hour.
        let wall = Wall::now().unwrap();
        assert!((0.0..3600.0).contains(&wall.into), "{wall:?}");
    }
}
