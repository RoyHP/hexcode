//! The days leading up to Christmas, Christmas Eve and Christmas Day: the
//! sleigh comes more often each day, building up to every five minutes on
//! the Eve and the Day, when every flight lets something go and the first
//! reindeer's red nose glows.
//!
//! On the twenty-first of December it comes every thirty minutes, on the
//! twenty-second every twenty, on the twenty-third every fifteen, and on the
//! Eve every five: two, three, four and twelve flights an hour. The Day is
//! as the Eve is in everything, but for what the pet says. Each of
//! those days is cut into stretches of that length (each hour into whole
//! ones), and each stretch has one flight, at a moment that is somewhere
//! in a window of its own (`Pace`), a fifth as long as the stretch, so
//! that he comes every so many minutes, give or take a fifth of that: on
//! the Eve never sooner than four after the last. The moments
//! are worked out from the seed and the hour, as an ordinary hour's are,
//! and the rest is as it is on any day: only with the window seen, a
//! moment missed is not made up, and before the Eve one flight in two lets
//! a present go (`gives`). Each flight has its own even chance, drawn as
//! the first flight of an hour that began where its stretch does is (see
//! `flight`), so it shares nothing with any other flight.
//!
//! Where each window sits in its stretch keeps the flights clear across
//! every midnight of those days too: the first of the twenty-first is
//! five minutes after the last of the day before at the least, which may
//! come in that day's last second; each midnight up to the Eve has five
//! minutes or more between the flights either side, and the one between the
//! Eve and the Day four, as within them; and the last of the Day is over
//! three minutes before the first of the day after can be. No two flights
//! are ever in the air together.
//!
//! What the window found the day to be (`Span`) is all the sleigh is
//! told: which hours of the clock are that day's, which of the five it is,
//! and whether the days either side are among them. `flights` is the one
//! place that says when the flights of an hour are, on these days or any
//! other.
//!
//! No two flights running that let a present go let the same one go, on
//! these days as on any other, and across their midnights too. The
//! presents of the days either side are what they would be anyway; these
//! days' keep clear of them, and of each other.
//!
//! The glow is only on the Eve and the Day. It is a soft red halo about the nose, drawn
//! behind the sleigh, which swells and fades slowly. It is a picture of its
//! own, smooth where the sleigh is drawn pixel for pixel: it is light, not
//! a thing. It comes into the window with the nose and goes out with it,
//! never before. The sleigh's own pictures are the same every day.

use std::time::{Duration, Instant};

use super::{Flight, Moments, Santa, art, chance, cookie, pixel, present::DESIGNS, present::Drop};

/// The most flights an hour has: twelve, on the Eve.
pub const FLIGHTS: usize = 12;

/// How the flights of one of the five days come, in seconds: how far
/// apart the stretches they come in begin, how far into its stretch a
/// flight comes at the earliest, and how much later than that it may
/// come.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pace {
    stretch: f64,
    from: f64,
    within: f64,
}

impl Pace {
    /// How many flights an hour has.
    const fn count(self) -> usize {
        (3600.0 / self.stretch) as usize
    }

    /// How far apart two flights of the day fall due at the least.
    const fn apart(self) -> f64 {
        self.stretch - self.within
    }

    /// How long before its stretch is over a flight is at the least.
    const fn last(self) -> f64 {
        self.stretch - self.from - self.within
    }
}

/// The days, by how many days before the Eve each is: the Eve (and the Day,
/// which has the same), the twenty-third, the twenty-second and the
/// twenty-first.
const PACES: [Pace; 4] = [
    Pace {
        stretch: 300.0,
        from: 30.0,
        within: 60.0,
    },
    Pace {
        stretch: 900.0,
        from: 300.0,
        within: 180.0,
    },
    Pace {
        stretch: 1200.0,
        from: 300.0,
        within: 240.0,
    },
    Pace {
        stretch: 1800.0,
        from: 300.0,
        within: 360.0,
    },
];
/// How far apart two flights of any one of the five days fall due at the
/// least: on the Eve, four minutes.
pub const APART: f64 = PACES[0].apart();

// Every hour has whole stretches, and at most `FLIGHTS` of them. On the
// three days before the Eve, five minutes between two flights at the
// least (`super::APART`, as on any day), within a day and across each
// midnight: from an ordinary day (whose last may come in its last
// second) into the twenty-first, and from each of the days into the next.
// The Eve's and the Day's are four minutes apart at the least, across the
// midnight between them too, and the Day's last is over three minutes before
// the first of the day after.
const _: () = {
    let mut till = 0;
    while till < PACES.len() {
        let pace = PACES[till];
        assert!(3600.0 % pace.stretch == 0.0 && pace.count() <= FLIGHTS);
        assert!(pace.from >= 0.0 && pace.within > 0.0 && pace.last() >= 0.0);
        assert!(pace.apart() >= APART);
        if till > 0 {
            assert!(pace.apart() >= super::APART);
            assert!(pace.last() + PACES[till - 1].from >= super::APART);
        }
        till += 1;
    }
    assert!(PACES[PACES.len() - 1].from >= super::APART);
    assert!(PACES[0].last() + PACES[0].from >= APART);
    assert!(PACES[0].last() > 180.0);
};

/// How many hours either side of one of the five days are looked through
/// for the nearest flight of an ordinary day that lets a present go.
/// (About one in two does: it is never far.)
const FAR: i64 = 200;
/// How long the glow takes to swell and fade once, in seconds, and how
/// strong it is at its faintest and at its strongest (0 to 1).
const PULSE: f32 = 2.4;
const GLOW: (f32, f32) = (0.55, 1.0);
/// How far the halo reaches from the middle of the nose, in the sleigh's
/// art pixels; how many texels across its picture is (it is drawn larger,
/// and smoothly); how strong it is in the middle; and its colour, a red a
/// little warmer and lighter than the nose's.
const HALO: f32 = 14.0;
const HALO_TEXELS: u32 = 64;
const HALO_MIDDLE: f32 = 0.9;
const HALO_COLOUR: [f32; 3] = [255.0, 96.0, 86.0];

/// One of the five days by the clock the window goes by: from when it
/// began to when it is over, in seconds since 1970; how many days before
/// the Eve it is (0 is the Eve, 3 the twenty-first, and one less than none
/// is Christmas Day); and the same of the
/// days before it and after it, if they are among the five as well. From
/// and to are the start of an hour of that clock (`Wall::hour`), so an
/// hour is the day's or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub from: i64,
    pub to: i64,
    pub till: i8,
    pub before: Option<i8>,
    pub after: Option<i8>,
}

impl Span {
    /// Whether an hour of the clock (when it began) is one of the day's.
    pub fn holds(&self, hour: i64) -> bool {
        (self.from..self.to).contains(&hour)
    }

    /// Whether it is the Eve.
    pub fn eve(&self) -> bool {
        self.till == 0
    }

    /// Whether it is the Eve or the Day: the first reindeer's nose glows,
    /// and every flight lets a present go.
    pub fn best(&self) -> bool {
        is_best(self.till)
    }

    /// How often the sleigh comes, in minutes.
    pub fn every(&self) -> u32 {
        pace(self.till).stretch as u32 / 60
    }
}

fn is_best(till: i8) -> bool {
    till <= 0
}

/// How the flights come on the day so many days before the Eve.
fn pace(till: i8) -> Pace {
    PACES[(till.max(0) as usize).min(PACES.len() - 1)]
}

/// The present a flight of the day so many days before the Eve lets go, by what
/// it is worked out from, as chance has it: on the Eve and the Day each that has
/// one lets it go, and on the others one in two. (Those that have none have a
/// cookie: see `cookie::instead`.)
fn gives(seed: u64, till: i8, (hour, which): (i64, usize)) -> Option<Drop> {
    if is_best(till) {
        (!cookie::instead(seed, (hour, which))).then(|| Drop::sure(seed, hour, which))
    } else {
        Drop::of(seed, hour, which)
    }
}

/// When in an hour of the clock the sleigh sets out, in seconds from the
/// hour's start, the earliest first, each with which of the hour's it is:
/// once or twice on an ordinary day, and on the five days once in each of
/// its stretches. `hour` is when the hour
/// began (`Wall::hour`), and `span` the day as the window found it, if it
/// is one of the five (`Santa::flights` knows it). The same for the same
/// seed, hour and span, whenever it is asked.
pub fn flights(
    seed: u64,
    hour: i64,
    span: Option<Span>,
) -> impl Iterator<Item = (usize, f64)> + use<> {
    let mut all = [None; FLIGHTS];
    if let Some(span) = span.filter(|span| span.holds(hour)) {
        for (slot, at) in all.iter_mut().zip(moments(seed, hour, pace(span.till))) {
            *slot = Some(at);
        }
    } else {
        for (slot, (_, at)) in all.iter_mut().zip(Moments::of(seed, hour).each()) {
            *slot = Some(at);
        }
    }
    all.into_iter().flatten().enumerate()
}

/// When in an hour of one of the five days it sets out, in seconds from
/// the hour's start, the earliest first.
fn moments(seed: u64, hour: i64, pace: Pace) -> impl Iterator<Item = f64> {
    (0..pace.count()).map(move |which| {
        pace.stretch * which as f64
            + pace.from
            + pace.within * chance(seed, hour, 100 + which as u64)
    })
}

/// What one flight of the five days is worked out from: its way, and
/// whether it lets a present go, are those of the first flight of an hour
/// that began where its stretch does. (So no two of an hour's share
/// anything, and none shares anything with an ordinary hour's second
/// flight.)
fn flight(pace: Pace, hour: i64, which: usize) -> (i64, usize) {
    (hour + (pace.stretch as i64) * which as i64, 0)
}

/// The present of the nearest flight that lets one go before the day
/// begins (or from when it is over, `later`), as that flight lets it go.
/// On an ordinary day, what chance gives it. After the day, on another of
/// the five, what chance gives the first of that day's that lets one go:
/// which it keeps, since this day's last keeps clear of it. Before the
/// day, on another of the five, none: that day's last kept clear of this
/// one's first.
fn beyond(seed: u64, span: Span, later: bool) -> Option<usize> {
    let next = if later { span.after } else { span.before };
    match next {
        Some(_) if !later => None,
        Some(till) => (0..24).find_map(|step| {
            let hour = span.to + step * 3600;
            (0..pace(till).count()).find_map(|which| {
                let key = flight(pace(till), hour, which);
                gives(seed, till, key).map(|drop| drop.design)
            })
        }),
        None => (0..FAR).find_map(|step| {
            let edge = if later { span.to } else { span.from };
            let hour = if later {
                edge + step * 3600
            } else {
                edge - (step + 1) * 3600
            };
            let mut each: Vec<usize> = Moments::of(seed, hour)
                .each()
                .map(|(which, _)| which)
                .collect();
            if !later {
                each.reverse();
            }
            each.into_iter()
                .find_map(|which| Drop::of(seed, hour, which))
                .map(|drop| drop.design)
        }),
    }
}

/// The day's flights that let a present go, in order, each by what it is
/// worked out from, with the present it lets go. Each has the present
/// chance gives it, unless that is the one let go just before it (for the
/// first of them, by the last flight of the day before that let one go),
/// or, for the last of them, the one the first flight after the day that
/// lets one go lets go: then another that is neither, any of those as
/// likely as another. (So the first of a day after another of the five
/// keeps what chance gives it, unless it is the day's only one as well,
/// which with seventy flights or more in a day it never is.)
fn presents(seed: u64, span: Span) -> Vec<((i64, usize), usize)> {
    let pace = pace(span.till);
    let mut each = Vec::new();
    for hour in (span.from..span.to).step_by(3600) {
        for which in 0..pace.count() {
            let key = flight(pace, hour, which);
            if let Some(drop) = gives(seed, span.till, key) {
                each.push((key, drop.design));
            }
        }
    }
    let after = beyond(seed, span, true);
    let mut last = beyond(seed, span, false);
    let count = each.len();
    for (index, (key, design)) in each.iter_mut().enumerate() {
        let next = after.filter(|_| index + 1 == count);
        let shut = |other: usize| Some(other) == last || Some(other) == next;
        if shut(*design) {
            let others: Vec<usize> = (0..DESIGNS).filter(|other| !shut(*other)).collect();
            let pick = (chance(seed, key.0, 99) * others.len() as f64) as usize;
            *design = others[pick.min(others.len() - 1)];
        }
        last = Some(*design);
    }
    each
}

/// The present one of the day's flights lets go, if it lets one go.
fn drop(seed: u64, span: Span, hour: i64, which: usize) -> Option<Drop> {
    let key = flight(pace(span.till), hour, which);
    let drop = gives(seed, span.till, key)?;
    let design = presents(seed, span)
        .into_iter()
        .find_map(|(each, design)| (each == key).then_some(design));
    Some(Drop {
        design: design.unwrap_or(drop.design),
        ..drop
    })
}

/// The middle of the first reindeer's red nose in a frame, in the
/// sleigh's art pixels from the top-left corner of its picture. (Its head
/// goes up and down as it runs.)
fn nose(frame: usize) -> (f32, f32) {
    let rows = art::FRAMES[frame % art::FRAMES.len()];
    let red = rows.iter().enumerate().flat_map(|(y, row)| {
        row.bytes()
            .enumerate()
            .filter(|(_, c)| *c == b'N')
            .map(move |(x, _)| (x as f32 + 0.5, y as f32 + 0.5))
    });
    let (count, sum) = red.fold((0.0, (0.0, 0.0)), |(count, sum), (x, y)| {
        (count + 1.0, (sum.0 + x, sum.1 + y))
    });
    (sum.0 / count, sum.1 / count)
}

/// The halo as a picture: its width (and height) in texels, and its RGBA,
/// each colour already taken by how much it covers. Strongest in the
/// middle, it fades smoothly to nothing well before its edge, so that no
/// edge of it is ever seen.
pub fn halo() -> (u32, Vec<u8>) {
    let size = HALO_TEXELS;
    let half = size as f32 / 2.0;
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (dx, dy) = (x as f32 + 0.5 - half, y as f32 + 0.5 - half);
            let out = ((dx * dx + dy * dy).sqrt() / half).min(1.0);
            // (Soft all the way: a bell that comes down to nothing at
            // nine tenths of the way out.)
            let left = 1.0 - (out / 0.9).min(1.0);
            let cover = HALO_MIDDLE * (left * left * (3.0 - 2.0 * left)).powf(1.5);
            let [r, g, b] = HALO_COLOUR.map(|c| (c * cover).round() as u8);
            rgba.extend([r, g, b, (255.0 * cover).round() as u8]);
        }
    }
    (size, rgba)
}

/// How strongly the nose glows so long after its flight set out: it
/// swells and fades, slowly, and never goes out.
fn pulse(since: Duration) -> f32 {
    let turn = since.as_secs_f32() / PULSE * std::f32::consts::TAU;
    GLOW.0 + (GLOW.1 - GLOW.0) * (0.5 - 0.5 * turn.cos())
}

/// How much of the glow is shown with the middle of the nose so far
/// inside the window from its nearer side (less than nothing: outside
/// it), when the halo reaches `reach`: none until the nose comes in, all
/// of it once the nose is that far in, and smoothly between; and on the
/// way out the same.
fn shown(inside: f32, reach: f32) -> f32 {
    let part = (inside / reach.max(1.0)).clamp(0.0, 1.0);
    part * part * (3.0 - 2.0 * part)
}

/// The glow as it is to be drawn now: the middle of the nose and how far
/// the halo reaches from it (in physical pixels), and how strongly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glow {
    pub x: f32,
    pub y: f32,
    pub reach: f32,
    pub opacity: f32,
}

impl Santa {
    /// Which hours of the clock are one of the five days', as the window
    /// found it, and which of them it is: none on any other day.
    pub fn set_span(&mut self, span: Option<Span>) {
        self.span = span;
    }

    /// When in an hour of the clock it sets out, as it is now: on the
    /// five days as the window found them, in each stretch (see
    /// `flights`).
    pub fn flights(&self, hour: i64) -> impl Iterator<Item = (usize, f64)> + use<> {
        flights(self.seed, hour, self.span)
    }

    /// The day's span, if an hour is one of its hours.
    fn busy(&self, hour: i64) -> Option<Span> {
        self.span.filter(|span| span.holds(hour))
    }

    /// Whether an hour of the clock is one of the Eve's or the Day's: one
    /// that sets out in it has the glow.
    pub(super) fn is_best(&self, hour: i64) -> bool {
        self.busy(hour).is_some_and(|span| span.best())
    }

    /// What one of an hour's flights goes by, as far as its way goes: the
    /// hour and which of the hour's it is, or on the five days, the
    /// stretch it is in.
    pub(super) fn flight_of(&self, hour: i64, which: usize) -> (i64, usize) {
        match self.busy(hour) {
            Some(span) => flight(pace(span.till), hour, which),
            None => (hour, which),
        }
    }

    /// The present one of an hour's flights lets go by itself, if it does.
    pub(super) fn drop_of(&self, hour: i64, which: usize) -> Option<Drop> {
        match self.busy(hour) {
            Some(span) => drop(self.seed, span, hour, which),
            None => Drop::of(self.seed, hour, which),
        }
    }

    /// Whether the flight in the air set out on the Eve or the Day: its
    /// nose glows.
    pub fn glowing(&self) -> bool {
        self.flight.as_ref().is_some_and(|flight| flight.glows)
    }

    /// The glow about the first reindeer's nose, while a flight of the Eve
    /// or the Day is in the air and the window has room for it.
    pub fn glow(&self, now: Instant, viewport: (u32, u32), scale: f32) -> Option<Glow> {
        let flight: &Flight = self.flight.as_ref().filter(|flight| flight.glows)?;
        let look = self.look(now, viewport, scale)?;
        let size = pixel(viewport, scale)? as f32;
        let (x, y) = nose(look.frame);
        let (x, y) = (look.x + x * size, look.y + y * size);
        let reach = HALO * size;
        let inside = x.min(viewport.0 as f32 - x);
        Some(Glow {
            x,
            y,
            reach,
            opacity: pulse(flight.since(now)) * shown(inside, reach),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::{CROSSING, Grounded, Next, SEED, Wall, Way};
    use super::*;

    /// An hour of the clock, some time in 2027.
    const HOUR: i64 = 1_800_000_000;
    const WINDOW: (u32, u32) = (2600, 1600);

    fn wall(hour: i64, into: f64) -> Option<Wall> {
        Some(Wall { hour, into })
    }

    fn eve(from: i64, hours: i64) -> Span {
        Span {
            from,
            to: from + hours * 3600,
            till: 0,
            before: None,
            after: None,
        }
    }

    /// The Eve's stretches and windows.
    const STRETCH: f64 = 300.0;
    const FROM: f64 = 30.0;
    const WITHIN: f64 = 60.0;
    const EVE: Pace = Pace {
        stretch: STRETCH,
        from: FROM,
        within: WITHIN,
    };

    /// The moments of an hour of the Eve.
    fn moments(seed: u64, hour: i64) -> Vec<f64> {
        super::moments(seed, hour, EVE).collect()
    }

    /// What a flight of the Eve is worked out from.
    fn flight(hour: i64, which: usize) -> (i64, usize) {
        super::flight(EVE, hour, which)
    }

    /// Every moment a sleigh sets out over so many hours from `HOUR` on,
    /// in seconds from `HOUR`, ticked as the app ticks it: twice a second
    /// while it waits and while it flies.
    fn flown(hours: i64, eve: Option<Span>) -> Vec<f64> {
        let start = Instant::now();
        let mut santa = Santa::new(SEED, true);
        santa.set_span(eve);
        let mut set_out = Vec::new();
        for tick in 0..hours * 3600 * 2 {
            let secs = tick as f64 / 2.0;
            let hour = HOUR + (secs as i64) / 3600 * 3600;
            let now = start + Duration::from_secs_f64(secs);
            let was = santa.look(now, WINDOW, 2.0).is_some();
            let next = santa.tend(now, wall(hour, secs % 3600.0), None);
            if next == Next::Flying && !was {
                set_out.push(secs);
            }
        }
        set_out
    }

    /// Every moment of the flights over so many hours from `HOUR` on, as
    /// `flights` gives them, in seconds from `HOUR`.
    fn wanted(hours: i64, eve: Option<Span>) -> Vec<f64> {
        let mut wanted = Vec::new();
        for count in 0..hours {
            let offset = (count * 3600) as f64;
            wanted.extend(flights(SEED, HOUR + count * 3600, eve).map(|(_, at)| offset + at));
        }
        wanted
    }

    #[test]
    fn on_the_eve_every_five_minutes_of_the_day_have_a_flight_and_no_two_are_close() {
        // A whole day of the Eve, as the app would see it.
        let set_out = flown(24, Some(eve(HOUR, 24)));
        assert_eq!(set_out.len(), 24 * FLIGHTS);
        for (index, at) in set_out.iter().enumerate() {
            // One in each stretch of five minutes, from half a minute to
            // a minute and a half into it (to the tick it is seen at).
            let stretch = index as f64 * STRETCH;
            assert!(
                (stretch + FROM..=stretch + FROM + WITHIN + 0.5).contains(at),
                "{at}"
            );
        }
        // Four to six minutes apart: never so close that two are in the
        // air together, and never a gap longer than six minutes.
        for pair in set_out.windows(2) {
            let gap = pair[1] - pair[0];
            assert!(
                (STRETCH - WITHIN - 0.5..=STRETCH + WITHIN + 0.5).contains(&gap),
                "{gap}"
            );
            assert!(gap > CROSSING.as_secs_f64());
        }
    }

    #[test]
    fn the_eves_moments_are_the_same_whenever_asked_and_differ_by_hour_and_seed() {
        let mut spread = [0usize; 6];
        for count in 0..20_000 {
            let hour = HOUR + count * 3600;
            let moments = moments(SEED, hour);
            assert_eq!(PACES[0], EVE);
            assert_eq!(moments, self::moments(SEED, hour));
            for (which, at) in moments.iter().enumerate() {
                let into = at - STRETCH * which as f64;
                assert!((FROM..FROM + WITHIN).contains(&into), "{at}");
                // Any moment of the minute is as likely as any other.
                spread[((into - FROM) / 10.0) as usize] += 1;
            }
            assert!(
                moments
                    .windows(2)
                    .all(|pair| pair[1] - pair[0] >= STRETCH - WITHIN)
            );
        }
        let each = 20_000.0 * FLIGHTS as f64 / 6.0;
        for count in spread {
            assert!((count as f64 / each - 1.0).abs() < 0.03, "{spread:?}");
        }
        assert_ne!(moments(SEED, HOUR), moments(SEED, HOUR + 3600));
        assert_ne!(moments(SEED, HOUR), moments(SEED + 1, HOUR));
        // Each flight of an hour goes its own way.
        let ways: Vec<Way> = (0..FLIGHTS)
            .map(|which| {
                let (key, which) = flight(HOUR, which);
                Way::of(SEED, key, which)
            })
            .collect();
        for (index, way) in ways.iter().enumerate() {
            assert!(!ways[..index].contains(way));
        }
    }

    #[test]
    fn at_the_edges_of_the_eve_the_day_before_and_the_day_after_keep_their_own_flights() {
        // The hours before the Eve, the Eve, and the hours after it: every
        // flight is where its own hour has it, and none is in the air at
        // the same time as another.
        let span = Some(eve(HOUR + 5 * 3600, 3));
        let set_out = flown(11, span);
        let wanted = wanted(11, span);
        assert_eq!(set_out.len(), wanted.len());
        for (got, wanted) in set_out.iter().zip(&wanted) {
            assert!((got - wanted).abs() <= 0.5, "{got} {wanted}");
        }
        for pair in set_out.windows(2) {
            assert!(pair[1] - pair[0] > CROSSING.as_secs_f64(), "{pair:?}");
        }
        // However the hours either side fall: the last of an ordinary
        // hour (which may be its last second) is half a minute before the
        // Eve's first at the least, and the Eve's last is more than three
        // minutes before the next ordinary hour begins.
        for count in 0..50_000 {
            let hour = HOUR + count * 3600;
            let before = Moments::of(SEED, hour - 3600);
            let last = before.second.unwrap_or(before.first) - 3600.0;
            assert!(moments(SEED, hour)[0] - last >= FROM);
            assert!(3600.0 - moments(SEED, hour)[FLIGHTS - 1] > 3.0 * 60.0);
        }
        // Between flights it waits for the right one across both edges:
        // in the last hour before the Eve, for the Eve's first; in its
        // last hour, for the next day's first.
        let now = Instant::now();
        let span = eve(HOUR, 24);
        let mut santa = Santa::new(SEED, true);
        santa.set_span(Some(span));
        let next = santa.tend(now, wall(HOUR - 3600, 3599.0), None);
        let wait = 1.0 + moments(SEED, HOUR)[0];
        assert_eq!(next, Next::At(now + Duration::from_secs_f64(wait)));
        let last = span.to - 3600;
        let next = santa.tend(now, wall(last, 3599.0), None);
        let wait = 1.0 + Moments::of(SEED, span.to).first;
        assert_eq!(next, Next::At(now + Duration::from_secs_f64(wait)));
    }

    #[test]
    fn on_ordinary_days_it_flies_as_it_always_has() {
        // With no Eve, or one on another day, an hour's flights are its
        // ordinary ones, and what each lets go is what it always was.
        let elsewhere = Some(eve(HOUR + 100 * 3600, 24));
        for hours in 0..2000 {
            let hour = HOUR + hours * 3600;
            let ordinary: Vec<(usize, f64)> = Moments::of(SEED, hour).each().collect();
            for eve in [None, elsewhere] {
                if eve.is_some_and(|eve| eve.holds(hour)) {
                    continue;
                }
                assert_eq!(flights(SEED, hour, eve).collect::<Vec<_>>(), ordinary);
                let mut santa = Santa::new(SEED, true);
                santa.set_span(eve);
                for (which, _) in &ordinary {
                    assert_eq!(santa.flight_of(hour, *which), (hour, *which));
                    assert_eq!(santa.drop_of(hour, *which), Drop::of(SEED, hour, *which));
                }
            }
        }
        // As the app flies them, over a few hours.
        let set_out = flown(6, None);
        let wanted = wanted(6, None);
        assert_eq!(set_out.len(), wanted.len());
        for (got, wanted) in set_out.iter().zip(&wanted) {
            assert!((got - wanted).abs() <= 0.5);
        }
        // And what it waits for is the same as a sleigh never told.
        let now = Instant::now();
        let (mut told, mut never) = (Santa::new(SEED, true), Santa::new(SEED, true));
        told.set_span(Some(eve(HOUR, 24)));
        told.set_span(None);
        for into in [0.0, 500.0, 1800.0, 3599.0] {
            assert_eq!(
                told.tend(now, wall(HOUR, into), None),
                never.tend(now, wall(HOUR, into), None)
            );
        }
    }

    #[test]
    fn on_the_eve_a_moment_missed_is_not_made_up_and_none_comes_out_of_season_or_with_snow_off() {
        let now = Instant::now();
        let span = Some(eve(HOUR, 24));
        let moments = moments(SEED, HOUR);
        let mut santa = Santa::new(SEED, true);
        santa.set_span(span);
        // Not seen at a moment: nothing is asked for; seen a few seconds
        // later, it waits for the next.
        let unseen = Some(Grounded::Unseen);
        assert_eq!(
            santa.tend(now, wall(HOUR, moments[3]), unseen),
            Next::Nothing
        );
        let next = santa.tend(now, wall(HOUR, moments[3] + 5.0), None);
        let wait = moments[4] - moments[3] - 5.0;
        assert_eq!(next, Next::At(now + Duration::from_secs_f64(wait)));
        // Between flights it asks only for the next moment.
        let next = santa.tend(now, wall(HOUR, moments[FLIGHTS - 1] + 30.0), None);
        let wait = 3600.0 - moments[FLIGHTS - 1] - 30.0 + self::moments(SEED, HOUR + 3600)[0];
        assert_eq!(next, Next::At(now + Duration::from_secs_f64(wait)));
        // Out of season, or with the snow off, not one in the whole day.
        for grounded in [Grounded::Season, Grounded::Off] {
            let mut santa = Santa::new(SEED, true);
            santa.set_span(span);
            for sec in 0..24 * 3600 {
                let wall = wall(HOUR + sec / 3600 * 3600, (sec % 3600) as f64);
                assert_eq!(santa.tend(now, wall, Some(grounded)), Next::Nothing);
            }
        }
        // Offscreen there are none by the clock on the Eve either.
        let mut santa = Santa::new(SEED, false);
        santa.set_span(span);
        for at in moments {
            assert_eq!(santa.tend(now, wall(HOUR, at), None), Next::Nothing);
        }
    }

    #[test]
    fn on_the_eve_and_the_day_every_flight_lets_something_go_and_before_them_one_in_two() {
        for till in -1..=3 {
            let mut santa = Santa::new(SEED, true);
            let span = day(till, 0);
            santa.set_span(Some(span));
            let (mut flown, mut with) = (0, 0);
            for count in 0..24 {
                let hour = span.from + count * 3600;
                for (which, _) in santa.flights(hour) {
                    flown += 1;
                    with += usize::from(santa.load_of(hour, which).is_some());
                }
            }
            assert_eq!(flown, 24 * pace(till).count());
            let share = with as f64 / flown as f64;
            match till {
                -1 | 0 => assert_eq!((flown, with), (24 * FLIGHTS, 24 * FLIGHTS)),
                _ => assert!((0.35..=0.65).contains(&share), "{till}: {share}"),
            }
        }
        // A flight of the Eve that has a present carries the one its moment gives it.
        let now = Instant::now();
        let span = eve(HOUR, 24);
        let mut santa = Santa::new(SEED, true);
        santa.set_span(Some(span));
        let which = (0..FLIGHTS)
            .find(|which| santa.drop_of(HOUR, *which).is_some())
            .unwrap();
        let at = moments(SEED, HOUR)[which];
        assert_eq!(santa.tend(now, wall(HOUR, at), None), Next::Flying);
        assert!(santa.carries());
        assert_eq!(
            santa.flight.as_ref().and_then(|flight| flight.drop),
            drop(SEED, span, HOUR, which).map(super::super::Load::Present)
        );
    }

    #[test]
    fn no_two_flights_running_let_the_same_present_go_through_a_whole_eve_and_its_edges() {
        // For many seeds and Eves: every flight that lets a present go,
        // from a day and a half before the Eve to a day and a half after,
        // in the order they fly, with what each lets go.
        let mut seen = [0usize; DESIGNS];
        let mut eve_presents = 0;
        for seed in 0..120u64 {
            let from = HOUR + (seed as i64 % 37) * 3600;
            let span = eve(from, 24);
            let mut santa = Santa::new(seed, true);
            santa.set_span(Some(span));
            let mut order = Vec::new();
            for hours in -36..60 {
                let hour = from + hours * 3600;
                for (which, _) in santa.flights(hour) {
                    if let Some(drop) = santa.drop_of(hour, which) {
                        order.push((hour, drop.design));
                        if span.holds(hour) {
                            seen[drop.design] += 1;
                            eve_presents += 1;
                        } else {
                            // The days either side are as they always are.
                            assert_eq!(Some(drop), Drop::of(seed, hour, which));
                        }
                    }
                }
            }
            for pair in order.windows(2) {
                assert_ne!(pair[0].1, pair[1].1, "seed {seed}: {pair:?}");
            }
            // Asked flight by flight, as the sleigh asks, the same as for
            // the whole Eve at once.
            for ((hour, which), design) in presents(seed, span).into_iter().take(5) {
                let found = (0..FLIGHTS).find(|each| flight(span.from, *each) == (hour, which));
                if let Some(each) = found {
                    assert_eq!(drop(seed, span, span.from, each).unwrap().design, design);
                }
            }
        }
        // All of a whole Eve's flights but those that have a cookie, and each
        // present about as often as any other.
        let share = eve_presents as f64 / (120 * 24 * FLIGHTS) as f64;
        assert!((0.62..=0.665).contains(&share), "{share}");
        for count in seen {
            let share = count as f64 * DESIGNS as f64 / eve_presents as f64;
            assert!((0.9..=1.1).contains(&share), "{seen:?}");
        }
    }

    /// How many may lie there at once, presents and cookies, if every flight lets
    /// one go and none is opened: there is room for them all but on the Eve,
    /// where the sleigh leaves no more while `MOST` lie there.
    #[test]
    fn there_is_room_for_all_that_may_lie_there_before_the_eve() {
        use super::super::present::{MOST, STAYS};
        let stays = STAYS.as_secs_f64();
        // The most flights after one that may come while its present is
        // still there: each a stretch on, sooner by the window at most.
        let together = PACES.map(|pace| {
            let after = (1..=FLIGHTS)
                .filter(|&on| on as f64 * pace.stretch - pace.within < stays)
                .count();
            1 + after
        });
        assert_eq!(together, [7, 3, 2, 2]);
        assert!(together[1] <= MOST && MOST < together[0]);
    }

    /// Midnight at Greenwich at the start of the twentieth of December
    /// 2027, and how long a day is.
    const TWENTIETH: i64 = 1_798_761_600 + 353 * 86_400;
    const DAY: i64 = 86_400;

    /// One of the five days of 2027 at Greenwich (3 is the twenty-first,
    /// 0 the Eve, -1 Christmas Day), as the calendar finds it, `shift` hours
    /// on.
    fn day(till: i8, shift: i64) -> Span {
        let from = TWENTIETH + (4 - i64::from(till)) * DAY + shift * 3600;
        Span {
            from,
            to: from + DAY,
            till,
            before: (till < 3).then_some(till + 1),
            after: (till > -1).then_some(till - 1),
        }
    }

    /// The moments of an hour: of one of the five days, or of an
    /// ordinary one.
    fn hours_moments(seed: u64, hour: i64, till: Option<i8>) -> Vec<f64> {
        match till {
            Some(till) => super::moments(seed, hour, pace(till)).collect(),
            None => Moments::of(seed, hour).each().map(|(_, at)| at).collect(),
        }
    }

    #[test]
    fn each_of_the_five_days_has_its_flights_evenly_spread_and_none_close_together() {
        // The twenty-first, the twenty-second, the twenty-third, the Eve
        // and, as that, the Day: every thirty, twenty, fifteen and five minutes; two, three,
        // four and twelve an hour; each in its own window of its stretch,
        // give or take a fifth.
        let built = [(3, 1800.0, 300.0, 360.0), (2, 1200.0, 300.0, 240.0)];
        let built = built
            .into_iter()
            .chain([(1, 900.0, 300.0, 180.0), (0, 300.0, 30.0, 60.0)])
            .chain([(-1, 300.0, 30.0, 60.0)]);
        for (till, stretch, from, within) in built {
            let pace = pace(till);
            assert_eq!(
                pace,
                Pace {
                    stretch,
                    from,
                    within
                }
            );
            let span = day(till, 0);
            assert_eq!(span.every() as f64 * 60.0, stretch);
            assert_eq!(span.eve(), till == 0);
            let count = (3600.0 / stretch) as usize;
            let mut all = Vec::new();
            for hours in 0..24 {
                let hour = span.from + hours * 3600;
                let each: Vec<(usize, f64)> = flights(SEED, hour, Some(span)).collect();
                assert_eq!(each.len(), count);
                for (which, (index, at)) in each.into_iter().enumerate() {
                    assert_eq!(index, which);
                    let into = at - stretch * which as f64;
                    assert!((from..from + within).contains(&into), "{till}: {at}");
                    all.push((hour - span.from) as f64 + at);
                }
            }
            // Never sooner than five minutes after the last (on the Eve and
            // the Day, four), and on average as far apart as a stretch is
            // long.
            let least = if till <= 0 {
                APART
            } else {
                super::super::APART
            };
            let gaps: Vec<f64> = all.windows(2).map(|pair| pair[1] - pair[0]).collect();
            assert!(
                gaps.iter()
                    .all(|gap| *gap >= least && *gap <= stretch + within)
            );
            let mean = gaps.iter().sum::<f64>() / gaps.len() as f64;
            assert!((mean / stretch - 1.0).abs() < 0.02, "{till}: {mean}");
            // As the app flies them over the whole day.
            let set_out = flown(
                24,
                Some(day(till, 0)).map(|span| Span {
                    from: HOUR,
                    to: HOUR + DAY,
                    ..span
                }),
            );
            assert_eq!(set_out.len(), 24 * count, "{till}");
        }
        // Over many hours: the same whenever asked, never two close, and
        // nowhere in a stretch's window likelier than anywhere else.
        for till in 1..=3 {
            let pace = pace(till);
            let mut spread = [0usize; 4];
            for count in 0..20_000 {
                let hour = HOUR + count * 3600;
                let moments = hours_moments(SEED, hour, Some(till));
                assert_eq!(moments, hours_moments(SEED, hour, Some(till)));
                for (which, at) in moments.iter().enumerate() {
                    let into = at - pace.stretch * which as f64 - pace.from;
                    spread[(4.0 * into / pace.within) as usize] += 1;
                }
                let next = hours_moments(SEED, hour + 3600, Some(till))[0] + 3600.0;
                let last = moments[moments.len() - 1];
                assert!(next - last >= super::super::APART);
            }
            let each = 20_000.0 * pace.count() as f64 / 4.0;
            for count in spread {
                assert!((count as f64 / each - 1.0).abs() < 0.05, "{spread:?}");
            }
        }
    }

    #[test]
    fn across_every_midnight_from_the_twentieth_to_the_twenty_sixth_no_two_are_close() {
        // However the hours either side fall, for each midnight: from an
        // ordinary day into the twenty-first, from each of the five into
        // the next, and from Christmas Day into the day after.
        let midnights = [(None, Some(3)), (Some(3), Some(2)), (Some(2), Some(1))];
        let midnights = midnights.into_iter().chain([
            (Some(1), Some(0)),
            (Some(0), Some(-1)),
            (Some(-1), None),
        ]);
        for (before, after) in midnights {
            let mut least = f64::INFINITY;
            for count in 0..50_000 {
                let midnight = HOUR + count * 3600;
                let last = *hours_moments(SEED, midnight - 3600, before).last().unwrap();
                let first = hours_moments(SEED, midnight, after)[0];
                least = least.min(first + 3600.0 - last);
            }
            // Five minutes at the least, but from the Eve into Christmas
            // Day four, as within them, and out of that over three.
            let wanted = match before {
                Some(0) => APART,
                Some(-1) => 180.0,
                _ => 300.0,
            };
            assert!(least >= wanted, "{before:?} {after:?}: {least}");
        }
        // As the app has it from the twentieth to the twenty-seventh, the
        // calendar finding each day as the clock reaches it, ticked twice
        // a second: each day has its flights, every flight is where its
        // hour has it, none comes close to another, and only the Eve's and
        // Christmas Day's glow.
        let start = Instant::now();
        let mut calendar = crate::days::Calendar::new(true);
        let mut santa = Santa::new(SEED, true);
        let mut set_out: Vec<(i64, f64, bool)> = Vec::new();
        let mut spans = Vec::new();
        for tick in 0..7 * DAY * 2 {
            let secs = tick as f64 / 2.0;
            let reading = crate::days::Reading {
                since: TWENTIETH as f64 + secs,
                ahead: 0,
            };
            calendar.today(reading);
            let span = calendar.span();
            if spans.last() != Some(&span) {
                spans.push(span);
            }
            santa.set_span(span);
            let now = start + Duration::from_secs_f64(secs);
            let was = santa.look(now, WINDOW, 2.0).is_some();
            if santa.tend(now, Some(reading.wall()), None) == Next::Flying && !was {
                set_out.push((tick / 2 / DAY, secs, santa.glowing()));
            }
        }
        // The days as the calendar found them: an ordinary one, the five,
        // and an ordinary one.
        let found: Vec<Option<Span>> = [None]
            .into_iter()
            .chain((-1..=3).rev().map(|till| Some(day(till, 0))))
            .chain([None])
            .collect();
        assert_eq!(spans, found);
        let mut wanted = Vec::new();
        for hours in 0..7 * 24 {
            let hour = TWENTIETH + hours * 3600;
            let span = (-1..=3)
                .map(|till| day(till, 0))
                .find(|span| span.holds(hour));
            let offset = (hours * 3600) as f64;
            wanted.extend(flights(SEED, hour, span).map(|(_, at)| offset + at));
        }
        assert_eq!(set_out.len(), wanted.len());
        for ((_, got, _), wanted) in set_out.iter().zip(&wanted) {
            assert!((got - wanted).abs() <= 0.5, "{got} {wanted}");
        }
        let per_day = |day: i64| set_out.iter().filter(|each| each.0 == day).count();
        assert_eq!([1, 2, 3, 4, 5].map(per_day), [48, 72, 96, 288, 288]);
        assert!((24..=48).contains(&per_day(0)) && (24..=48).contains(&per_day(6)));
        for pair in set_out.windows(2) {
            let gap = pair[1].1 - pair[0].1;
            let least = match (pair[0].0, pair[1].0) {
                (4 | 5, 4 | 5) => APART,
                (5, 6) => 180.0,
                _ => super::super::APART,
            };
            assert!(gap >= least - 0.5, "{pair:?}");
        }
        assert!((set_out.iter()).all(|(day, _, glows)| *glows == matches!(day, 4 | 5)));
        // One flown for a picture glows only on those two.
        for till in -1..=3 {
            let mut santa = Santa::new(SEED, false);
            santa.set_span(Some(day(till, 0)));
            santa.fly(start, 1, Some(0.5));
            assert_eq!(santa.glowing(), till <= 0);
        }
    }

    #[test]
    fn on_the_five_days_ordinary_hours_are_as_they_always_were() {
        // Every hour outside the day is an ordinary one, with its ordinary
        // moments and what each always let go.
        for till in -1..=3 {
            let span = day(till, 0);
            let mut santa = Santa::new(SEED, true);
            santa.set_span(Some(span));
            for hours in -500..500 {
                let hour = span.from + hours * 3600;
                if span.holds(hour) {
                    continue;
                }
                let ordinary: Vec<(usize, f64)> = Moments::of(SEED, hour).each().collect();
                assert_eq!(santa.flights(hour).collect::<Vec<_>>(), ordinary);
                for (which, _) in ordinary {
                    assert_eq!(santa.flight_of(hour, which), (hour, which));
                    assert_eq!(santa.drop_of(hour, which), Drop::of(SEED, hour, which));
                }
            }
        }
    }

    #[test]
    fn no_two_flights_running_let_the_same_present_go_from_the_twentieth_to_the_twenty_sixth() {
        // For many seeds: every flight that lets a present go from a day
        // and a half before the twenty-first to a day and a half after
        // Christmas Day, each day's as the sleigh has it on that day, in the
        // order they fly.
        let mut seen = [0usize; DESIGNS];
        let (mut flown, mut presents) = ([0usize; 5], [0usize; 5]);
        let which_day = |span: Span| (span.till + 1) as usize;
        for seed in 0..120u64 {
            let shift = seed as i64 % 37;
            let days = [3, 2, 1, 0, -1].map(|till| day(till, shift));
            let mut santa = Santa::new(seed, true);
            let mut order = Vec::new();
            for hours in -36..5 * 24 + 36 {
                let hour = days[0].from + hours * 3600;
                let span = days.into_iter().find(|span| span.holds(hour));
                santa.set_span(span);
                for (which, _) in santa.flights(hour) {
                    if let Some(span) = span {
                        flown[which_day(span)] += 1;
                    }
                    let Some(drop) = santa.drop_of(hour, which) else {
                        continue;
                    };
                    order.push((hour, drop.design));
                    match span {
                        Some(span) => {
                            presents[which_day(span)] += 1;
                            seen[drop.design] += 1;
                        }
                        // The days either side are as they always are.
                        None => assert_eq!(Some(drop), Drop::of(seed, hour, which)),
                    }
                }
            }
            for pair in order.windows(2) {
                assert_ne!(pair[0].1, pair[1].1, "seed {seed}: {pair:?}");
            }
        }
        // Every flight on the Eve and the Day that has no cookie, about one in two
        // of those on each of the days before, and each present about as often as
        // any other.
        for (nth, (flown, presents)) in flown.iter().zip(presents).enumerate() {
            let share = presents as f64 / *flown as f64;
            let range = if nth < 2 { 0.62..=0.665 } else { 0.3..=0.345 };
            assert!(range.contains(&share), "{nth}: {share}");
        }
        let all: usize = presents.iter().sum();
        for count in seen {
            let share = count as f64 * DESIGNS as f64 / all as f64;
            assert!((0.93..=1.07).contains(&share), "{seen:?}");
        }
    }

    #[test]
    fn the_nose_is_where_the_red_is_and_its_glow_swells_and_fades_slowly() {
        for frame in 0..art::FRAMES.len() {
            let (x, y) = nose(frame);
            // At the front of the sleigh, near its top, on a red pixel or
            // between red pixels.
            assert!(x > 165.0 && x < 175.0 && y > 10.0 && y < 15.0, "{x} {y}");
            let rows = art::FRAMES[frame];
            let near = |dx: i32, dy: i32| {
                let (col, row) = ((x + dx as f32) as usize, (y + dy as f32) as usize);
                rows[row].as_bytes()[col] == b'N'
            };
            assert!((-1..=1).any(|dx| (-1..=1).any(|dy| near(dx, dy))));
        }
        // The head bobs: the nose is not in the same place in every frame.
        assert_ne!(nose(0), nose(2));
        // The halo is red, strongest in the middle, fading outward all
        // the way, and nothing at all at its edges and corners.
        let (size, rgba) = halo();
        assert_eq!(rgba.len(), (size * size * 4) as usize);
        let at = |x: u32, y: u32| -> [u8; 4] {
            rgba[((y * size + x) * 4) as usize..][..4]
                .try_into()
                .unwrap()
        };
        let middle = at(size / 2, size / 2);
        assert!(middle[3] > 150 && middle[0] > middle[1] && middle[0] > middle[2]);
        for x in size / 2..size - 1 {
            assert!(at(x + 1, size / 2)[3] <= at(x, size / 2)[3]);
        }
        for edge in 0..size {
            for [x, y] in [[edge, 0], [0, edge], [edge, size - 1], [size - 1, edge]] {
                assert_eq!(at(x, y), [0; 4]);
            }
        }
        // (Each colour no more than it covers: it is drawn over what is
        // behind it, never darker or brighter than its own red.)
        assert!(
            rgba.chunks(4)
                .all(|texel| texel[..3].iter().all(|c| *c <= texel[3]))
        );
        // Faint and strong in turn, never out, and slowly: a second and a
        // bit from the one to the other, and round again.
        let at = |secs: f32| pulse(Duration::from_secs_f32(secs));
        assert!((at(0.0) - GLOW.0).abs() < 1e-6);
        assert!((at(PULSE / 2.0) - GLOW.1).abs() < 1e-6);
        assert!((at(PULSE) - GLOW.0).abs() < 1e-5);
        for step in 0..1000 {
            let secs = step as f32 / 100.0;
            assert!((GLOW.0 - 1e-6..=GLOW.1 + 1e-6).contains(&at(secs)));
            // No jumps from one frame to the next.
            assert!((at(secs + 1.0 / 60.0) - at(secs)).abs() < 0.02);
        }
    }

    #[test]
    fn the_glow_comes_in_with_the_nose_and_goes_out_with_it_and_only_on_the_eve() {
        let start = Instant::now();
        let span = eve(HOUR, 24);
        let at = moments(SEED, HOUR)[0];
        let mut santa = Santa::new(SEED, true);
        santa.set_span(Some(span));
        // There from the very frame it sets out, and nothing of it seen:
        // the nose is still outside the window.
        assert_eq!(santa.tend(start, wall(HOUR, at), None), Next::Flying);
        assert!(santa.glowing());
        let glow = santa.glow(start, WINDOW, 2.0).unwrap();
        assert!(glow.x < 0.0, "{glow:?}");
        assert_eq!(glow.opacity, 0.0);
        // It comes up smoothly as the nose comes in, and is whole (as the
        // pulse has it) once the nose is as far in as the halo reaches;
        // it goes down the same way at the other side, and is nothing
        // once the nose has gone.
        let (mut was, mut whole, mut gone) = (0.0f32, false, false);
        for ms in (0..CROSSING.as_millis() as u64).step_by(16) {
            let now = start + Duration::from_millis(ms);
            santa.tend(now, wall(HOUR, at + ms as f64 / 1000.0), None);
            let Some(glow) = santa.glow(now, WINDOW, 2.0) else {
                continue;
            };
            let inside = glow.x.min(WINDOW.0 as f32 - glow.x);
            if inside <= 0.0 {
                assert_eq!(glow.opacity, 0.0);
                gone |= glow.x > 0.0;
            } else if inside >= glow.reach {
                assert!(glow.opacity >= GLOW.0 - 1e-6);
                whole = true;
            }
            assert!((glow.opacity - was).abs() < 0.2, "{was} {glow:?}");
            was = glow.opacity;
        }
        assert!(whole && gone);
        // A flight on any other day has none, nor one set out the day
        // before the Eve that is still in the air on it.
        for eve in [None, Some(eve(HOUR + 3600, 24))] {
            let mut santa = Santa::new(SEED, true);
            santa.set_span(eve);
            let first = Moments::of(SEED, HOUR).first;
            assert_eq!(santa.tend(start, wall(HOUR, first), None), Next::Flying);
            santa.set_span(Some(span));
            assert!(!santa.glowing());
            assert_eq!(santa.glow(start, WINDOW, 2.0), None);
        }
        // One flown for a picture on the Eve glows; on another day not.
        let mut santa = Santa::new(SEED, false);
        santa.set_span(Some(span));
        santa.fly(start, 1, Some(0.5));
        assert!(santa.glow(start, WINDOW, 2.0).unwrap().opacity > 0.5);
        santa.set_span(None);
        santa.fly(start, 1, Some(0.5));
        assert_eq!(santa.glow(start, WINDOW, 2.0), None);
    }
}
