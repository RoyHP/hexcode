//! Christmas Eve: the sleigh comes every five minutes, and the first
//! reindeer's red nose glows.
//!
//! Each hour of the Eve has twelve flights, one in each of its five-minute
//! stretches, at a moment within the first minute and a half of the
//! stretch: half a minute into it at the earliest, and a minute after
//! that at the latest. So he comes every five minutes, give or take a
//! minute, and never sooner than four after the last. The moments are
//! worked out from the seed and the hour, as an ordinary hour's are, and
//! the rest is as it is on any day: only with the window seen, a moment
//! missed is not made up, and one flight in two lets a present go, as on
//! any day: about six an hour. Each of the twelve has its own even chance,
//! drawn as the first flight of an hour that began where its stretch does
//! is (see `flight`), so it shares nothing with any other flight.
//!
//! The half minute at the start keeps the first flight of the Eve clear of
//! the last of the day before, which may come in that day's last second;
//! and the last of the Eve is over three minutes before Christmas Day's
//! first can be. No two flights are ever in the air together.
//!
//! What the window found the Eve to be (`Span`) is all the sleigh is told:
//! which hours of the clock are the Eve's. `flights` is the one place that
//! says when the flights of an hour are, the Eve's or another day's.
//!
//! No two flights running that let a present go let the same one go, on
//! the Eve as on any other day, and across its two midnights too. The
//! presents of the days either side are what they would be anyway; the
//! Eve's keep clear of them, and of each other.
//!
//! The glow is a soft red halo about the nose, drawn behind the sleigh,
//! which swells and fades slowly. It is a picture of its own, smooth where
//! the sleigh is drawn pixel for pixel: it is light, not a thing. It comes
//! into the window with the nose and goes out with it, never before. The
//! sleigh's own pictures are the same every day.

use std::time::{Duration, Instant};

use super::{Flight, Moments, Santa, art, chance, pixel, present::DESIGNS, present::Drop};

/// How many flights an hour of the Eve has, and how far apart the
/// stretches they come in begin, in seconds.
pub const FLIGHTS: usize = 12;
const STRETCH: f64 = 300.0;
/// How far into its stretch a flight comes at the earliest, and how much
/// later than that it may come, in seconds.
const FROM: f64 = 30.0;
const WITHIN: f64 = 60.0;
/// How far apart two flights of the Eve fall due at the least, in seconds.
pub const APART: f64 = STRETCH - WITHIN;
/// How many hours either side of the Eve are looked through for the
/// nearest flight of another day that lets a present go. (About one in
/// two does: it is never far.)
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

/// Christmas Eve by the clock the window goes by: from when it began to
/// when it is over, in seconds since 1970. Both are the start of an hour
/// of that clock (`Wall::hour`), so an hour is the Eve's or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub from: i64,
    pub to: i64,
}

impl Span {
    /// Whether an hour of the clock (when it began) is one of the Eve's.
    pub fn holds(&self, hour: i64) -> bool {
        (self.from..self.to).contains(&hour)
    }
}

/// When in an hour of the clock the sleigh sets out, in seconds from the
/// hour's start, the earliest first, each with which of the hour's it is:
/// once or twice on any day, every five minutes on the Eve. `hour` is when
/// the hour began (`Wall::hour`), and `eve` the Eve as the window found it,
/// none on any other day (`Santa::flights` knows it). The same for the
/// same seed, hour and Eve, whenever it is asked.
pub fn flights(
    seed: u64,
    hour: i64,
    eve: Option<Span>,
) -> impl Iterator<Item = (usize, f64)> + use<> {
    let mut all = [None; FLIGHTS];
    if eve.is_some_and(|eve| eve.holds(hour)) {
        for (slot, at) in all.iter_mut().zip(moments(seed, hour)) {
            *slot = Some(at);
        }
    } else {
        for (slot, (_, at)) in all.iter_mut().zip(Moments::of(seed, hour).each()) {
            *slot = Some(at);
        }
    }
    all.into_iter().flatten().enumerate()
}

/// When in an hour of the Eve it sets out, in seconds from the hour's
/// start, the earliest first.
fn moments(seed: u64, hour: i64) -> [f64; FLIGHTS] {
    std::array::from_fn(|which| {
        STRETCH * which as f64 + FROM + WITHIN * chance(seed, hour, 100 + which as u64)
    })
}

/// What one flight of the Eve is worked out from: its way, and whether it
/// lets a present go, are those of the first flight of an hour that began
/// where its stretch does. (So no two of an hour's twelve share anything,
/// and none shares anything with an ordinary hour's second flight.)
fn flight(hour: i64, which: usize) -> (i64, usize) {
    (hour + (STRETCH as i64) * which as i64, 0)
}

/// The present of the nearest flight of another day that lets one go,
/// before the Eve begins (or from when it is over, `later`): what that
/// flight lets go whatever the Eve does.
fn beyond(seed: u64, edge: i64, later: bool) -> Option<usize> {
    (0..FAR).find_map(|step| {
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
    })
}

/// The Eve's flights that let a present go, in order, each by what it is
/// worked out from, with the present it lets go. Each has the present
/// chance gives it, unless that is the one let go just before it (for the
/// first of them, by the last flight of the day before that let one go),
/// or, for the last of them, the one the first flight after the Eve that
/// lets one go lets go: then another that is neither, any of those as
/// likely as another.
fn presents(seed: u64, eve: Span) -> Vec<((i64, usize), usize)> {
    let mut each = Vec::new();
    for hour in (eve.from..eve.to).step_by(3600) {
        for which in 0..FLIGHTS {
            let key = flight(hour, which);
            if let Some(drop) = Drop::of(seed, key.0, key.1) {
                each.push((key, drop.design));
            }
        }
    }
    let after = beyond(seed, eve.to, true);
    let mut last = beyond(seed, eve.from, false);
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

/// What one of the Eve's flights lets go, if it lets anything go.
fn drop(seed: u64, eve: Span, hour: i64, which: usize) -> Option<Drop> {
    let key = flight(hour, which);
    let drop = Drop::of(seed, key.0, key.1)?;
    let design = presents(seed, eve)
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
    /// Which hours of the clock are Christmas Eve's, as the window found
    /// it: none on any other day.
    pub fn set_eve(&mut self, eve: Option<Span>) {
        self.eve = eve;
    }

    /// When in an hour of the clock it sets out, as it is now: on the Eve
    /// as the window found it, every five minutes (see `flights`).
    pub fn flights(&self, hour: i64) -> impl Iterator<Item = (usize, f64)> + use<> {
        flights(self.seed, hour, self.eve)
    }

    /// What one of an hour's flights goes by, as far as its way goes: the
    /// hour and which of the hour's it is, or on the Eve, the stretch of
    /// five minutes it is in.
    pub(super) fn flight_of(&self, hour: i64, which: usize) -> (i64, usize) {
        match self.eve {
            Some(eve) if eve.holds(hour) => flight(hour, which),
            _ => (hour, which),
        }
    }

    /// What one of an hour's flights lets go, if it lets anything go.
    pub(super) fn drop_of(&self, hour: i64, which: usize) -> Option<Drop> {
        match self.eve {
            Some(eve) if eve.holds(hour) => drop(self.seed, eve, hour, which),
            _ => Drop::of(self.seed, hour, which),
        }
    }

    /// Whether the flight in the air set out on the Eve: its nose glows.
    pub fn glowing(&self) -> bool {
        self.flight.as_ref().is_some_and(|flight| flight.eve)
    }

    /// The glow about the first reindeer's nose, while a flight of the
    /// Eve is in the air and the window has room for it.
    pub fn glow(&self, now: Instant, viewport: (u32, u32), scale: f32) -> Option<Glow> {
        let flight: &Flight = self.flight.as_ref().filter(|flight| flight.eve)?;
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
        }
    }

    /// Every moment a sleigh sets out over so many hours from `HOUR` on,
    /// in seconds from `HOUR`, ticked as the app ticks it: twice a second
    /// while it waits and while it flies.
    fn flown(hours: i64, eve: Option<Span>) -> Vec<f64> {
        let start = Instant::now();
        let mut santa = Santa::new(SEED, true);
        santa.set_eve(eve);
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
    fn on_the_eve_every_five_minutes_of_the_day_has_a_flight_and_no_two_are_close() {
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
            assert_eq!(moments, super::moments(SEED, hour));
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
        santa.set_eve(Some(span));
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
                santa.set_eve(eve);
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
        told.set_eve(Some(eve(HOUR, 24)));
        told.set_eve(None);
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
        santa.set_eve(span);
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
        let next = santa.tend(now, wall(HOUR, moments[11] + 30.0), None);
        let wait = 3600.0 - moments[11] - 30.0 + super::moments(SEED, HOUR + 3600)[0];
        assert_eq!(next, Next::At(now + Duration::from_secs_f64(wait)));
        // Out of season, or with the snow off, not one in the whole day.
        for grounded in [Grounded::Season, Grounded::Off] {
            let mut santa = Santa::new(SEED, true);
            santa.set_eve(span);
            for sec in 0..24 * 3600 {
                let wall = wall(HOUR + sec / 3600 * 3600, (sec % 3600) as f64);
                assert_eq!(santa.tend(now, wall, Some(grounded)), Next::Nothing);
            }
        }
        // Offscreen there are none by the clock on the Eve either.
        let mut santa = Santa::new(SEED, false);
        santa.set_eve(span);
        for at in moments {
            assert_eq!(santa.tend(now, wall(HOUR, at), None), Next::Nothing);
        }
    }

    #[test]
    fn on_the_eve_one_flight_in_two_lets_a_present_go_as_on_any_day() {
        let mut lets_go = 0;
        let flights = 3000 * FLIGHTS;
        for count in 0..3000 {
            for which in 0..FLIGHTS {
                let (key, which) = flight(HOUR + count * 3600, which);
                lets_go += usize::from(Drop::of(SEED, key, which).is_some());
            }
        }
        let share = lets_go as f64 / flights as f64;
        assert!((0.48..=0.52).contains(&share), "{share}");
        // And over the flights of one whole Eve, as the sleigh has them:
        // about six presents an hour.
        let mut santa = Santa::new(SEED, true);
        santa.set_eve(Some(eve(HOUR, 24)));
        let (mut flown, mut with) = (0, 0);
        for count in 0..24 {
            let hour = HOUR + count * 3600;
            for (which, _) in santa.flights(hour) {
                flown += 1;
                with += usize::from(santa.drop_of(hour, which).is_some());
            }
        }
        assert_eq!(flown, 24 * FLIGHTS);
        let share = with as f64 / flown as f64;
        assert!((0.43..=0.57).contains(&share), "{share}");
        // A flight of the Eve carries the present its moment gives it.
        let now = Instant::now();
        let span = eve(HOUR, 24);
        let mut santa = Santa::new(SEED, true);
        santa.set_eve(Some(span));
        let which = (0..FLIGHTS)
            .find(|which| santa.drop_of(HOUR, *which).is_some())
            .unwrap();
        let at = moments(SEED, HOUR)[which];
        assert_eq!(santa.tend(now, wall(HOUR, at), None), Next::Flying);
        assert!(santa.carries());
        assert_eq!(
            santa.flight.as_ref().and_then(|flight| flight.drop),
            drop(SEED, span, HOUR, which)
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
            santa.set_eve(Some(span));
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
        // About half of a whole Eve's flights (some six an hour), and
        // each present about as often as any other.
        let per_eve = eve_presents as f64 / 120.0;
        assert!((135.0..=153.0).contains(&per_eve), "{per_eve}");
        for count in seen {
            let share = count as f64 * DESIGNS as f64 / eve_presents as f64;
            assert!((0.9..=1.1).contains(&share), "{seen:?}");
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
        santa.set_eve(Some(span));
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
            santa.set_eve(eve);
            let first = Moments::of(SEED, HOUR).first;
            assert_eq!(santa.tend(start, wall(HOUR, first), None), Next::Flying);
            santa.set_eve(Some(span));
            assert!(!santa.glowing());
            assert_eq!(santa.glow(start, WINDOW, 2.0), None);
        }
        // One flown for a picture on the Eve glows; on another day not.
        let mut santa = Santa::new(SEED, false);
        santa.set_eve(Some(span));
        santa.fly(start, 1, Some(0.5));
        assert!(santa.glow(start, WINDOW, 2.0).unwrap().opacity > 0.5);
        santa.set_eve(None);
        santa.fly(start, 1, Some(0.5));
        assert_eq!(santa.glow(start, WINDOW, 2.0), None);
    }
}
