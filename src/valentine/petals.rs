//! Petals: a few that drift down behind everything, with a small heart
//! among them here and there, and those that lie along the bottom of the
//! window with the climbing roses.
//!
//! They drift as the snow does, in whole steps of a pixel of their own ten
//! times a second, and are drawn where the snow would be: behind the
//! windows, and never across anything that is read. But not all the time:
//! they come in spells, a few let go over half a minute and gone when the last
//! is down, and then there are none for some minutes and nothing asks for a
//! frame. Where each is, is worked out from how long the window has been seen
//! and nothing else. None appears or goes in sight: each comes in at the
//! top and goes out at the bottom.

use std::time::Duration;

use super::{Canvas, Look, art, chance};
use crate::snow::{Flake, Sky};

/// How often those that drift move.
pub const TICK: Duration = Duration::from_millis(100);
/// From one spell to the next, when the first is, and over how long its
/// petals set out, in seconds of the window being seen.
pub const EVERY: f64 = 300.0;
const FIRST: f64 = 6.0;
const SETS_OUT: f64 = 30.0;
/// How fast they fall, in points a second.
const SPEED: (f64, f64) = (18.0, 32.0);
/// How far one sways to either side, in points, and how long it takes to
/// and fro, in seconds.
const SWAY: (f64, f64) = (6.0, 16.0);
const SWAYS: (f64, f64) = (3.0, 6.0);
/// How long one lies one way before it turns over, in seconds.
const TURNS: f64 = 0.7;
/// How large a picture is, a pixel being a point, and how much of a petal
/// is seen: they are behind everything.
pub const SIZE: usize = 8;
const SEEN: f32 = 0.62;
/// Of ten petals, this many fall where the sessions' windows leave a
/// strip, if there is one: the rest across the whole window.
const BESIDE: f64 = 0.75;

/// How many a spell has: with the hearts, few; with the roses, more.
fn many(look: Look) -> u64 {
    match look {
        Look::Hearts => 9,
        Look::Roses => 20,
    }
}

/// Which pictures are petals, which turn over as they fall, and which are
/// not (the two hearts and the half petal).
const PETALS: usize = 3;

/// A picture of one, `SIZE` pixels square.
pub fn picture(kind: usize) -> Canvas {
    let mut canvas = Canvas::new(SIZE, SIZE);
    canvas.put(0, 0, art::PETALS[kind % art::PETALS.len()]);
    canvas
}

pub fn kinds() -> usize {
    art::PETALS.len()
}

/// Which spell it is so long into the season as the window has seen it,
/// and how far into it. (Before the first there is none.)
fn spell(seen: f64) -> Option<(u64, f64)> {
    let since = seen - FIRST;
    (since >= 0.0).then(|| ((since / EVERY) as u64, since % EVERY))
}

/// Where a petal of a spell is, so far into it, in a window like that: none
/// if it has not set out or is down.
fn petal(seed: u64, look: Look, (spell, into): (u64, f64), index: u64, sky: Sky) -> Option<Flake> {
    let count = many(look);
    let roll = |salt: u64| chance(seed, spell * 64 + index, salt);
    let between = |(least, most): (f64, f64), salt: u64| least + (most - least) * roll(salt);
    let sets_out = SETS_OUT * (index as f64 + roll(1)) / count as f64;
    let falling = into - sets_out;
    if falling < 0.0 {
        return None;
    }
    let scale = f64::from(sky.scale);
    let (width, height) = (f64::from(sky.width) / scale, f64::from(sky.height) / scale);
    let down = falling * between(SPEED, 2) - SIZE as f64;
    let room = match sky.strip {
        Some(strip) if roll(3) < BESIDE => (f64::from(strip) / scale).clamp(0.0, width),
        _ => width,
    };
    let sway = between(SWAY, 4)
        * (falling / between(SWAYS, 5) + roll(6))
            .fract()
            .mul_add(std::f64::consts::TAU, 0.0)
            .sin();
    let across = roll(7) * (room - SIZE as f64).max(0.0) + sway;
    if down >= height {
        return None;
    }
    // (Three in four are petals; the rest a heart, or half a petal.)
    let kind = (roll(8) * 12.0) as usize;
    let kind = match kind {
        0..=8 => (kind + (falling / TURNS) as usize) % PETALS,
        rest => PETALS + (rest - 9),
    };
    let pixel = scale.round().max(1.0);
    Some(Flake {
        x: (across.round() * pixel) as f32,
        y: (down.round() * pixel) as f32,
        size: (SIZE as f64 * pixel) as f32,
        opacity: SEEN,
        kind,
    })
}

/// The petals in the air when the window has been seen for so long, by
/// their pictures.
pub fn falling(seed: u64, look: Look, seen: f64, sky: Sky) -> Vec<Flake> {
    let Some(spell) = spell(seen) else {
        return Vec::new();
    };
    let mut all: Vec<Flake> = (0..many(look))
        .filter_map(|index| petal(seed, look, spell, index, sky))
        .collect();
    all.sort_by_key(|petal| petal.kind);
    all
}

/// How long a spell can last in a window so high, in points: until the last
/// to set out, falling as slowly as any, is down.
fn lasts(high: f64) -> f64 {
    SETS_OUT + (high + SIZE as f64) / SPEED.0
}

/// How long until the next frame they need, in seconds: a tick while they
/// may be falling, and otherwise until the next spell.
pub fn next(seen: f64, sky: Sky) -> f64 {
    match spell(seen) {
        None => FIRST - seen,
        Some((_, into)) => {
            let high = f64::from(sky.height) / f64::from(sky.scale);
            // (In a window so high that one spell is not over when the next
            // begins, they fall all the time.)
            if into < lasts(high) {
                TICK.as_secs_f64()
            } else {
                EVERY - into
            }
        }
    }
}

/// How much of the bottom edge one picture of those that lie there is, and
/// how high it is, in their own pixels, which are two points each.
pub const LYING_WIDE: usize = 640;
pub const LYING_HIGH: usize = 7;
/// How many lie on that much of it on a day of the season: some more each
/// day, and on the fifteenth all that have come off.
fn lie(day: u32) -> u64 {
    match super::grown(day) {
        (days, false) => 6 + 3 * u64::from(days),
        (_, true) => 170,
    }
}

/// The petals along a stretch of the bottom edge, the `stretch`th from the
/// left. Those there on one day lie where they lay the next.
pub fn lying(seed: u64, stretch: usize, day: u32) -> Canvas {
    let mut canvas = Canvas::new(LYING_WIDE, LYING_HIGH);
    for petal in (0..lie(day)).rev() {
        let roll = |salt: u64| chance(seed, (stretch as u64) << 32 | petal, salt);
        let rows = art::FALLEN[(roll(11) * art::FALLEN.len() as f64) as usize];
        // (A heap is a little higher.)
        let up = if petal < lie(super::THE_DAY) {
            3.0
        } else {
            5.0
        };
        let x = roll(12) * (LYING_WIDE - 3) as f64;
        let y = LYING_HIGH as f64 - 3.0 - (roll(13) * roll(14) * up);
        canvas.put(x as i32, y.round() as i32, rows);
    }
    canvas
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEED: u64 = 5;

    fn sky() -> Sky {
        Sky {
            width: 2600.0,
            height: 1600.0,
            strip: Some(420.0),
            scale: 2.0,
        }
    }

    #[test]
    fn they_come_in_spells_with_minutes_between_in_which_there_are_none() {
        for look in Look::ALL {
            let mut most = 0;
            let mut ticking = 0.0;
            let mut seen = 0.0;
            // An hour, by the frames it asks for.
            while seen < 3600.0 {
                let there = falling(SEED, look, seen, sky()).len();
                most = most.max(there);
                let wait = next(seen, sky());
                assert!(wait > 0.0, "{seen}");
                if wait > 0.11 {
                    // None at all until then, and none is missed.
                    for part in 0..20 {
                        let at = seen + wait * f64::from(part) / 20.0;
                        assert!(falling(SEED, look, at, sky()).is_empty(), "{at}");
                    }
                } else {
                    ticking += wait;
                }
                seen += wait;
            }
            assert!(most <= many(look) as usize);
            assert!(most >= many(look) as usize * 2 / 3, "{look:?}: {most}");
            // About a minute and a quarter in every five.
            assert!((840.0..960.0).contains(&ticking), "{look:?}: {ticking}");
        }
        assert!(many(Look::Hearts) < many(Look::Roses));
    }

    #[test]
    fn none_comes_or_goes_in_sight_and_each_moves_little_at_a_time() {
        let sky = sky();
        for spell in 0..12 {
            for index in 0..many(Look::Roses) {
                let mut last: Option<Flake> = None;
                for tick in 0..1000 {
                    let into = f64::from(tick) * 0.1;
                    let now = petal(SEED, Look::Roses, (spell, into), index, sky);
                    match (last, now) {
                        // In at the top, above the window.
                        (None, Some(now)) => assert!(now.y + now.size <= 8.0, "{now:?}"),
                        // Out at the bottom.
                        (Some(was), None) => assert!(was.y + 8.0 >= sky.height, "{was:?}"),
                        (Some(was), Some(now)) => {
                            let (x, y) = ((now.x - was.x).abs(), now.y - was.y);
                            assert!((0.0..=8.0).contains(&y) && x <= 8.0, "{was:?} {now:?}");
                            // On whole pixels of its own.
                            assert_eq!((now.x % 2.0, now.y % 2.0), (0.0, 0.0));
                        }
                        (None, None) => {}
                    }
                    last = now;
                }
                assert_eq!(last, None, "one never came down");
            }
        }
    }

    #[test]
    fn most_fall_beside_the_sessions_windows_where_they_can_be_seen() {
        let (mut beside, mut all) = (0, 0);
        for spell in 0..60 {
            for index in 0..many(Look::Roses) {
                let into = SETS_OUT + 10.0;
                if let Some(petal) = petal(SEED, Look::Roses, (spell, into), index, sky()) {
                    all += 1;
                    beside += usize::from(petal.x < 460.0);
                }
            }
        }
        assert!(beside * 10 > all * 7 && beside < all, "{beside} of {all}");
    }

    #[test]
    fn those_on_the_ground_stay_where_they_lay_and_more_come_each_day() {
        let on = |canvas: &Canvas| {
            let cells =
                (0..LYING_HIGH as i32).flat_map(|y| (0..LYING_WIDE as i32).map(move |x| (x, y)));
            cells
                .filter(|(x, y)| canvas.get(*x, *y) != b'.')
                .collect::<Vec<_>>()
        };
        let mut before = on(&lying(SEED, 0, 1));
        assert!(!before.is_empty());
        for day in 2..=15 {
            let now = on(&lying(SEED, 0, day));
            assert!(now.len() > before.len(), "{day}");
            assert!(before.iter().all(|at| now.contains(at)), "{day}");
            before = now;
        }
        assert!(before.len() > 2 * on(&lying(SEED, 0, 14)).len());
        // The next stretch along is another.
        assert_ne!(lying(SEED, 1, 9), lying(SEED, 0, 9));
        // All of each is in the picture.
        assert!(
            art::FALLEN
                .iter()
                .all(|rows| rows[0].len() <= 3 && rows.len() == 2)
        );
    }
}
