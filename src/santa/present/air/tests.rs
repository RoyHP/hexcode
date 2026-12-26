use super::super::super::{Grounded, Next, SEED, Santa, Span, Way as Flown};
use super::super::{
    DESIGNS, Drop, FADES, HEIGHT, Ledge, Look, MOST, Pose, Present, STAYS, Stage, stands_at,
};
use super::*;

/// A window of 1300 by 800 points at two pixels to a point, a present's
/// pixels there and the sleigh's; and the smallest the sleigh flies in, with
/// its own.
pub(in crate::santa::present) const VIEW: (f32, f32) = (2600.0, 1600.0);
pub(in crate::santa::present) const PIXEL: u32 = 4;
pub(in crate::santa::present) const SLEIGH: u32 = 6;
const SMALL: (u32, u32) = (1056, 300);
/// The clock on the wall at the start of a test.
pub(in crate::santa::present) const WALL: f64 = 1_800_000_000.0;

pub(in crate::santa::present) fn secs(secs: f64) -> Duration {
    Duration::from_secs_f64(secs)
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn block(from: (f32, f32), to: (f32, f32)) -> Block {
    Block { from, to }
}

pub(in crate::santa::present) fn meet(a: &Block, b: &Block) -> bool {
    a.from.0 < b.to.0 && b.from.0 < a.to.0 && a.from.1 < b.to.1 && b.from.1 < a.to.1
}

/// Numbers from 0 to 1, the same each run.
pub(in crate::santa::present) struct Dice(pub u64);

impl Dice {
    pub fn roll(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn between(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * self.roll()
    }
}

/// A window of that size with one session up beside the stack: its edges,
/// the previews and the button of the stack, the window's own buttons, the
/// line typed at near its foot, and so many lines of words from its top,
/// each as long as `long` says, as a share of all there is.
fn window(view: (f32, f32), lines: usize, mut long: impl FnMut(usize) -> f32) -> Ground {
    let left = (view.0 * 0.16).max(300.0);
    let (top, foot) = (118.0f32.min(view.1 * 0.3), view.1 - 64.0);
    let (from, to) = (left + 19.0, view.0 - 59.0);
    let rows = ((foot - top - 38.0) / 34.0) as usize;
    let row = |y: usize| top + 19.0 + 34.0 * y as f32;
    let typed = row(rows.saturating_sub(2));
    let words = (0..lines.min(rows.saturating_sub(3)))
        .map(|y| (y, long(y)))
        .filter(|(_, long)| *long > 0.0)
        .map(|(y, long)| {
            let end = from + (to - from) * long.min(1.0);
            block((from, row(y)), (end, row(y + 1)))
        });
    Ground {
        ledges: vec![
            Ledge {
                home: Home::Window(1),
                y: top,
                from: left + 20.0,
                to: view.0 - 60.0,
            },
            Ledge {
                home: Home::Floor,
                y: view.1,
                from: 20.0,
                to: view.0 - 20.0,
            },
        ],
        lain_on: vec![
            block((left + 10.0, top - 44.0), (left + 220.0, top - 14.0)),
            block((view.0 - 700.0, top - 44.0), (view.0 - 100.0, top - 14.0)),
            block((64.0, 180.0), (left - 40.0, 400.0)),
            // The tag under it.
            block((left + 12.0, foot + 14.0), (left + 420.0, foot + 44.0)),
        ],
        written: vec![block((from, top + 19.0), (to, foot - 19.0))],
        // (And what is said under the line typed at.)
        words: words
            .chain([block((from, typed + 34.0), (to, typed + 68.0))])
            .collect(),
        taken: vec![block((0.0, 0.0), (144.0, 56.0))],
        passing: vec![block(
            (left, typed + 3.0),
            (view.0 - 40.0, typed + 34.0 - 3.0),
        )],
        sessions: vec![1],
        view,
        sinks: 19.0,
        written_to: foot - 19.0,
    }
}

/// As Claude leaves it: a good many lines, some long, most of them not, and
/// some empty.
pub(in crate::santa::present) fn usual(view: (f32, f32)) -> Ground {
    window(view, 22, |y| {
        [0.35, 0.0, 0.5, 0.2, 0.0, 0.42, 0.0, 0.3][y % 8]
    })
}

/// Written full from side to side and from top to bottom.
pub(in crate::santa::present) fn full(view: (f32, f32)) -> Ground {
    window(view, 1000, |_| 1.0)
}

fn floats(design: usize, from: (f32, f32), at: Instant) -> Leaving {
    Leaving {
        design: design % super::super::DESIGNS,
        from,
        sleigh: SLEIGH,
        at,
        sure: false,
        aim: Aim::FLOATS,
        baked: None,
    }
}

pub(in crate::santa::present) fn clock(now: Instant, at: Instant) -> f64 {
    WALL + at.saturating_duration_since(now).as_secs_f64()
}

pub(in crate::santa::present) fn tend(
    present: &mut Present,
    ground: &Ground,
    now: Instant,
    at: Instant,
) -> Next {
    present.tend(at, clock(now, at), None, ground, Some(PIXEL), 2.0)
}

pub(in crate::santa::present) fn looks(
    present: &Present,
    ground: &Ground,
    now: Instant,
    at: Instant,
) -> Vec<Look> {
    present.looks(at, clock(now, at), ground, Some(PIXEL), 2.0)
}

/// Each present's middle of its foot at its lowest, kept by which it is.
fn places(present: &Present, ground: &Ground) -> Vec<Option<(f32, f32)>> {
    let places = present.places(ground, PIXEL).into_iter();
    places
        .map(|place| place.map(|place| stands_at(place, PIXEL)))
        .collect()
}

/// That each is where it may be: all of it in the window with the room it
/// keeps, off the window's buttons, and clear of every other; and as long as
/// nothing has changed since they were let go (`now`), over nothing else that
/// they do not come to rest over.
pub(in crate::santa::present) fn all_well(present: &Present, ground: &Ground, now: bool) {
    let taken: Vec<Block> = (present.gifts.iter())
        .zip(places(present, ground))
        .filter_map(|(gift, at)| {
            let (at, size) = (at?, Size::of(gift.design, PIXEL));
            let floats = matches!(gift.home, Home::Air(..));
            Some(if floats {
                Berth::of(gift.design, PIXEL).at(at)
            } else {
                block(
                    (at.0 - size.half, at.1 - size.high),
                    (at.0 + size.half, at.1),
                )
            })
        })
        .collect();
    for (index, room) in taken.iter().enumerate() {
        assert!(room.from.0 >= 0.0 && room.from.1 >= 0.0, "{room:?}");
        assert!(room.to.0 <= ground.view.0 && room.to.1 <= ground.view.1 + 8.0);
        let passing = ground.passing.iter().filter(|_| now);
        for never in ground.taken.iter().chain(passing) {
            // (One on an edge may reach into it by next to nothing.)
            let least = block(room.from, (room.to.0, room.to.1 - 6.0));
            let least = block((least.from.0, least.from.1 + 6.0), least.to);
            assert!(!meet(&least, never), "{room:?} {never:?}");
        }
        for other in &taken[index + 1..] {
            // (By so little as well into the room of one that floats.)
            let other = block(
                (other.from.0, other.from.1 + 6.0),
                (other.to.0, other.to.1 - 6.0),
            );
            assert!(!meet(room, &other), "{room:?} {other:?}");
        }
    }
}

#[test]
fn two_in_three_float_and_which_is_the_same_whenever_asked() {
    let (mut all, mut float, mut differ) = (0, 0, 0);
    let (mut on, mut down) = (Vec::new(), Vec::new());
    for count in 0..6000 {
        let hour = 1_800_000_000 + count * 3600;
        let drop = Drop::sure(SEED, hour, 0);
        assert_eq!(drop, Drop::sure(SEED, hour, 0));
        all += 1;
        float += usize::from(drop.aim.floats);
        differ += usize::from(drop.aim.floats != Drop::sure(SEED, hour, 1).aim.floats);
        on.push(drop.aim.on);
        down.push(drop.aim.down);
        // One that lets go by itself does what it would do caught.
        if let Some(own) = Drop::of(SEED, hour, 0) {
            assert_eq!(own.aim, drop.aim);
        }
    }
    let share = f64::from(float as u32) / f64::from(all);
    assert!((0.64..=0.69).contains(&share), "{share}");
    // The two flights of an hour are settled apart, and where each aims is
    // anywhere there is to aim.
    assert!(differ > 2000, "{differ}");
    for of in [on, down] {
        assert!(of.iter().all(|part| (0.0..=1.0).contains(part)));
        let low = of.iter().filter(|part| **part < 0.25).count();
        let high = of.iter().filter(|part| **part > 0.75).count();
        assert!(low > 1300 && high > 1300, "{low} {high}");
    }
}

/// How much of the room of one with its foot there is over something it may
/// lie over, as a share of it.
fn covers(ground: &Ground, design: usize, at: (f32, f32)) -> f32 {
    let room = Berth::of(design, PIXEL).at(at);
    let over = ground.lain_on.iter().chain(&ground.words).map(|block| {
        let wide = block.to.0.min(room.to.0) - block.from.0.max(room.from.0);
        let high = block.to.1.min(room.to.1) - block.from.1.max(room.from.1);
        wide.max(0.0) * high.max(0.0)
    });
    let all = (room.to.0 - room.from.0) * (room.to.1 - room.from.1);
    over.sum::<f32>() / all
}

/// Whether one may hover with its foot there: in sight, and over nothing it
/// is never over.
fn may(ground: &Ground, design: usize, at: (f32, f32)) -> bool {
    let room = Berth::of(design, PIXEL).at(at);
    let mut never = ground.taken.iter().chain(&ground.passing);
    room.from.0 >= 0.0
        && room.from.1 >= 0.0
        && room.to.0 <= ground.view.0
        && room.to.1 <= ground.view.1
        && !never.any(|never| meet(never, &room))
}

/// Whether one with its foot there is across the top or the foot of the
/// session's window.
fn across(ground: &Ground, design: usize, at: (f32, f32)) -> bool {
    let (room, window) = (Berth::of(design, PIXEL).at(at), ground.written[0]);
    let beside = room.from.0 < window.to.0 && window.from.0 < room.to.0;
    let over = |edge: f32| room.from.1 < edge && edge < room.to.1;
    beside && (over(window.from.1 - ground.sinks) || over(window.to.1 + ground.sinks))
}

fn stops(ground: &Ground, leaving: &Leaving) -> Option<(f32, f32)> {
    let Home::Air(across, down) = ground.in_the_air(leaving, PIXEL, true)? else {
        panic!("it floats");
    };
    let at = ground.hovers((across, down), leaving.design, PIXEL)?;
    // (What is kept of it is where it is, to the pixel.)
    assert_eq!((at.0.fract(), at.1.fract()), (0.0, 0.0));
    Some(at)
}

#[test]
fn it_goes_to_an_empty_place_ahead_or_a_little_behind_and_covers_the_words_only_if_there_is_none() {
    let now = Instant::now();
    let mut dice = Dice(0x2545_f491_4f6c_dd1d);
    let (mut empty, mut behind, mut over, mut none) = (0, 0, 0, 0);
    for round in 0..400 {
        // Windows of all sizes from the smallest there are presents in, with
        // no words, a few, a good many, and as many as there is room for;
        // and here and there something more that it is never over.
        let view = (
            dice.between(SMALL.0 as f32, 3456.0).floor(),
            dice.between(SMALL.1 as f32, 2234.0).floor(),
        );
        let lines = [0, 8, 25, 1000][round % 4];
        let least = [0.0, 0.0, 0.3, 1.0][round % 4];
        let mut lengths = Dice(round as u64 * 7919 + 1);
        let mut ground = window(view, lines, |_| lengths.between(least, 1.1));
        for _ in 0..round % 3 {
            let at = (dice.between(0.0, view.0), dice.between(0.0, view.1));
            let size = (dice.between(40.0, 900.0), dice.between(20.0, 300.0));
            let to = (at.0 + size.0, at.1 + size.1);
            ground.passing.push(block(at, to));
        }
        let design = round % DESIGNS;
        let from = (
            dice.between(0.15, 1.0) * view.0,
            dice.between(0.2, 0.85) * view.1,
        );
        let aim = Aim {
            floats: true,
            on: dice.roll(),
            down: dice.roll(),
        };
        let leaving = Leaving {
            aim,
            ..floats(design, from, now)
        };
        // Every place there is, a little apart: ahead, a little behind, and
        // further behind.
        let aims_at = (
            from.0 + between(ON, aim.on) * SLEIGH as f32,
            from.1 + between(DOWN, aim.down) * view.1,
        );
        let cost = |at: (f32, f32)| {
            let far = (at.0 - aims_at.0).hypot(at.1 - aims_at.1) / (view.0 + view.1);
            let covers = covers(&ground, design, at);
            let words = f32::from(u8::from(covers > NOTHING));
            let edge = f32::from(u8::from(across(&ground, design, at)));
            COST_OF_BEING_FAR * far
                + words * (COST_OF_COVERING + COST_OF_ALL_OF_IT * covers)
                + edge * COST_OF_AN_EDGE
        };
        let mut least = [f32::MAX; 3];
        let part = |x: f32| match from.0 - x {
            back if back <= 0.0 => 0,
            back if back <= BEHIND * PIXEL as f32 => 1,
            _ => 2,
        };
        let mut y = 0.0;
        while y < view.1 {
            let mut x = 0.0;
            while x < view.0 {
                if may(&ground, design, (x, y)) {
                    let least = &mut least[part(x)];
                    *least = least.min(cost((x, y)));
                }
                x += 24.0;
            }
            y += 12.0;
        }
        let is_empty = |least: f32| least < COST_OF_COVERING;
        let Some(at) = stops(&ground, &leaving) else {
            // (Ahead; and behind it only goes for an empty one.)
            assert!(least[0] == f32::MAX && !is_empty(least[1]), "{round}");
            // One that is sure to come has the best there is a little behind,
            // or if there is none, further behind.
            let sure = Leaving {
                sure: true,
                ..leaving
            };
            if least[1].min(least[2]) < f32::MAX {
                let at = stops(&ground, &sure).unwrap();
                assert!(cost(at) <= least[part(at.0)] + 0.15, "{round}");
                assert!(part(at.0) == 1 || least[1] == f32::MAX, "{round}");
            }
            none += 1;
            continue;
        };
        // Never over what it is never over, and all of it in sight.
        assert!(may(&ground, design, at), "{round}: {at:?}");
        // To an empty place ahead, or if there is none, to one a little
        // behind; and only if there is none there either over something, and
        // that ahead. And there is none much better there: emptier and as
        // near, or as empty and nearer. (They are looked at a few pixels
        // apart.)
        let which = part(at.0);
        let wanted = if is_empty(least[0]) {
            0
        } else {
            usize::from(is_empty(least[1]))
        };
        if which != wanted {
            // (To an empty one between those looked at here.)
            assert!(
                is_empty(cost(at)) && !(which > 0 && is_empty(least[0])),
                "{round}: {at:?} {which} {wanted} {least:?} {from:?} {design}"
            );
        }
        assert!(cost(at) <= least[which] + 0.15, "{round}: {at:?} {least:?}");
        match (which, is_empty(cost(at))) {
            (0, true) => empty += 1,
            (0, false) => over += 1,
            (_, is_empty) => {
                assert!(is_empty, "{round}: {at:?}");
                behind += 1;
            }
        }
    }
    println!("{empty} ahead, {behind} behind, {over} over something, {none} nowhere");
    assert!(empty > 180 && behind > 20 && over > 20 && (3..60).contains(&none));
}

#[test]
fn of_the_empty_places_it_takes_one_near_where_it_aims_and_none_across_a_windows_edge() {
    let now = Instant::now();
    let ground = usual(VIEW);
    let aimed = |on: f32, down: f32, from: (f32, f32)| {
        let floats = true;
        let leaving = Leaving {
            aim: Aim { floats, on, down },
            ..floats_at(from, now)
        };
        stops(&ground, &leaving).unwrap()
    };
    fn floats_at(from: (f32, f32), now: Instant) -> Leaving {
        floats(0, from, now)
    }
    // Nothing is written far to the right: it is just where it aims, and
    // that is near the sleigh, a little below it or a little above.
    let from = (1700.0, 600.0);
    let mut seen = std::collections::HashSet::new();
    for on in 0..=10 {
        for down in 0..=10 {
            let (on, down) = (on as f32 / 10.0, down as f32 / 10.0);
            let at = aimed(on, down, from);
            let wanted = (
                from.0 + between(ON, on) * SLEIGH as f32,
                from.1 + between(DOWN, down) * VIEW.1,
            );
            assert_eq!(at, (wanted.0.round(), wanted.1.round()));
            seen.insert((at.0 as i32, at.1 as i32));
        }
    }
    assert_eq!(seen.len(), 121);
    // The words are where it aims: it goes to the end of them, on or down,
    // and no further than that.
    let at = aimed(0.0, 0.2, (700.0, 300.0));
    assert!(covers(&ground, 0, at) <= NOTHING);
    let off = (at.0 - 820.0).hypot(at.1 - 300.0 - between(DOWN, 0.2) * VIEW.1);
    assert!((30.0..700.0).contains(&off), "{at:?} {off}");
    // Across the top or the foot of a session's window it would look as if
    // it had landed there and badly: it goes above that or below it.
    let mut high = window(VIEW, 0, |_| 0.0);
    high.lain_on.clear();
    for y in [200.0, 160.0, 120.0, 90.0, 1200.0, 1280.0, 1340.0] {
        let leaving = Leaving {
            aim: Aim {
                down: 0.15,
                ..Aim::FLOATS
            },
            ..floats(0, (900.0, y), now)
        };
        let at = stops(&high, &leaving).unwrap();
        assert!(!across(&high, 0, at), "{y}: {at:?}");
    }
    // Nor across those of the second of two windows side by side.
    let mut two = high.clone();
    let (from, to) = (two.written[0].from, two.written[0].to);
    two.written = vec![block(from, (1450.0, to.1)), block((1510.0, from.1), to)];
    let mut near = 0;
    for x in (800..2300).step_by(100) {
        for y in [100.0, 160.0, 1440.0, 1540.0] {
            // (It aims just as far down as it is let go.)
            let down = -DOWN.0 / (DOWN.1 - DOWN.0);
            let leaving = Leaving {
                aim: Aim {
                    down,
                    ..Aim::FLOATS
                },
                ..floats(0, (x as f32, y), now)
            };
            let across = |at: (f32, f32)| {
                let room = Berth::of(0, PIXEL).at(at);
                two.written.iter().any(|window| {
                    let beside = room.from.0 < window.to.0 && window.from.0 < room.to.0;
                    let over = |edge: f32| room.from.1 < edge && edge < room.to.1;
                    beside && (over(window.from.1 - two.sinks) || over(window.to.1 + two.sinks))
                })
            };
            near += usize::from(across((x as f32 + 300.0, y)));
            let at = stops(&two, &leaving).unwrap();
            assert!(!across(at), "{x} {y}: {at:?}");
        }
    }
    assert!(near > 10, "{near}");
    // In a window written full it is over the words near there, and not off to
    // the strip over the window or the one under it.
    let ground = full(VIEW);
    let leaving = floats(0, (1000.0, 700.0), now);
    let at = stops(&ground, &leaving).unwrap();
    assert!(!across(&ground, 0, at));
    assert!((1000.0..1800.0).contains(&at.0), "{at:?}");
    assert!((600.0..1400.0).contains(&at.1), "{at:?}");
    assert!(covers(&ground, 0, at) > 0.5, "{at:?}");
}

#[test]
fn one_sure_to_come_finds_a_place_behind_or_on_an_edge_or_in_the_air() {
    let now = Instant::now();
    // The sleigh lets go so far on that there is nothing ahead, in a window
    // written full: only one that is sure to come is let go.
    let ground = full(VIEW);
    let far = floats(0, (2590.0, 700.0), now);
    assert_eq!(ground.landing(&far, PIXEL), None);
    let sure = Leaving { sure: true, ..far };
    let at = stops(&ground, &sure).unwrap();
    // It goes back a little, over the words; but to an empty place there, if
    // there is one, though that is not the nearest. (One that is empty and far
    // behind, as the one under the stack is, is no use to it.)
    assert!(at.0 > 2200.0 && covers(&ground, 0, at) > NOTHING, "{at:?}");
    let mut gap = full(VIEW);
    let hole = block((2050.0, 500.0), (2250.0, 900.0));
    let mut cut = Vec::new();
    for words in &gap.words {
        if words.from.1 < hole.to.1 && words.to.1 > hole.from.1 {
            cut.push(block(words.from, (hole.from.0, words.to.1)));
            cut.push(block((hole.to.0, words.from.1), words.to));
        } else {
            cut.push(*words);
        }
    }
    gap.words = cut;
    let at = stops(&gap, &sure).unwrap();
    assert!(covers(&gap, 0, at) <= NOTHING, "{at:?}");
    assert!((2050.0..2250.0).contains(&at.0), "{at:?}");
    // Where there is no place even that far behind, it is however far.
    let mut shut = full(VIEW);
    shut.passing.push(block((1000.0, 0.0), VIEW));
    let at = stops(&shut, &sure).unwrap();
    assert!(at.0 < 1000.0 && covers(&shut, 0, at) <= NOTHING, "{at:?}");
    // But not before an edge ahead of it: it lands there, rather than fly all
    // the way back.
    let mut edge = full(VIEW);
    edge.passing = vec![block((700.0, 0.0), (VIEW.0, VIEW.1 - 100.0))];
    let early = Leaving {
        sure: true,
        ..floats(0, (1500.0, 700.0), now)
    };
    let (home, _) = edge.landing(&early, PIXEL).unwrap();
    assert_eq!(home, Home::Floor);
    let at = stops(&edge, &early).unwrap();
    assert!(at.0 < 700.0, "{at:?}");
    let ground = usual(VIEW);
    // No place in the air at all, for a question over everything but the
    // bottom: on an edge, if it is sure to come, and else not at all.
    let mut asked = usual(VIEW);
    asked.passing = vec![block((0.0, 0.0), (2600.0, 1500.0))];
    let left = floats(0, (900.0, 700.0), now);
    assert_eq!(asked.landing(&left, PIXEL), None);
    let sure = Leaving { sure: true, ..left };
    let (home, _) = asked.landing(&sure, PIXEL).unwrap();
    assert_eq!(home, Home::Floor);
    // And the other way about: one that is to land, with something along
    // both edges, floats.
    let mut shut = usual(VIEW);
    let wall = |y: f32| block((0.0, y), (2600.0, y + 20.0));
    shut.taken.extend([wall(80.0), wall(1560.0)]);
    let aim = Aim::LANDS;
    let lands = |sure: bool| Leaving { aim, sure, ..left };
    assert_eq!(shut.landing(&lands(false), PIXEL), None);
    let (home, _) = shut.landing(&lands(true), PIXEL).unwrap();
    assert!(matches!(home, Home::Air(..)));
    // One that has a place for what it is to do does that.
    let (home, _) = ground.landing(&lands(true), PIXEL).unwrap();
    assert!(!matches!(home, Home::Air(..)));
    // From nowhere that is a place, nothing comes.
    let nowhere = floats(0, (f32::NAN, 500.0), now);
    assert_eq!(ground.in_the_air(&nowhere, PIXEL, true), None);
}

/// One floating, stopped there.
fn floating(ground: &Ground, now: Instant, at: (f32, f32), design: usize) -> Present {
    let mut present = Present::default();
    let home = ground.air(at, design, PIXEL).unwrap();
    present.rest(now, WALL, design, home, 0.0);
    present
}

#[test]
fn one_that_is_opened_does_not_stir_the_one_right_above_it() {
    let now = Instant::now();
    let ground = window(VIEW, 0, |_| 0.0);
    let mut present = floating(&ground, now, (1300.0, 900.0), 0);
    // The other has the nearest place there is above it.
    let high = Berth::of(0, PIXEL).at((1300.0, 900.0));
    let home = ground.air((1300.0, high.from.1), 1, PIXEL).unwrap();
    assert!(present.rest_another(now, WALL, (1, home, 0.0), &ground, PIXEL));
    let was = places(&present, &ground);
    let mut up = 0;
    for step in 0..60 {
        let at = now + secs(1.0 + f64::from(step) * 0.1);
        tend(&mut present, &ground, now, at);
        let look = looks(&present, &ground, now, at)[0];
        let before = present.gifts.clone();
        assert!(present.open(at, &look, None));
        assert_eq!(places(&present, &ground)[1], was[1], "{step}");
        present.gifts = before;
        up += usize::from(stands_at((look.x, look.y), PIXEL).1 < was[0].unwrap().1);
    }
    // (It was opened as it was up as well.)
    assert!(up > 5, "{up}");
}

#[test]
fn once_it_has_stopped_it_stays_whatever_is_written_there_and_whatever_becomes_of_the_sessions() {
    let now = Instant::now();
    let empty = window(VIEW, 0, |_| 0.0);
    let mut present = floating(&empty, now, (1500.0, 700.0), 2);
    let was = places(&present, &empty);
    assert_eq!(was, [Some((1500.0, 700.0))]);
    // Claude writes all over the window: it is where it was, look after
    // look.
    for ground in [usual(VIEW), full(VIEW), empty.clone()] {
        tend(&mut present, &ground, now, now + secs(1.0));
        assert_eq!(places(&present, &ground), was);
    }
    // Another session is shown, or two; the last is closed or popped out,
    // and there is none in the window.
    let mut other = usual(VIEW);
    other.sessions = vec![7];
    other.ledges[0].home = Home::Window(7);
    let mut two = usual(VIEW);
    two.ledges[0].to = 1300.0;
    two.sessions = vec![1, 7];
    let mut none = usual(VIEW);
    none.ledges.remove(0);
    (none.sessions, none.passing, none.written) = Default::default();
    for ground in [other, two, none] {
        tend(&mut present, &ground, now, now + secs(2.0));
        assert!(present.lies());
        assert_eq!(places(&present, &ground), was);
    }
    present.follow(1, 9);
    assert_eq!(places(&present, &empty), was);
    // Its thirty-two minutes are as any other's.
    let last = now + STAYS - ms(10);
    assert_eq!(tend(&mut present, &empty, now, last), Next::Flying);
    tend(&mut present, &empty, now, now + STAYS);
    assert!(!present.lies());
}

#[test]
fn whatever_comes_to_be_under_it_it_goes_where_it_was_going_and_stays_there() {
    let now = Instant::now();
    let ground = usual(VIEW);
    // The line typed at at any height, a question all over the session's
    // window, and all over the app's.
    let lines = (400..1000).step_by(40).map(|y| {
        let y = y as f32;
        block((400.0, y), (2560.0, y + 28.0))
    });
    let questions = [
        block((416.0, 137.0), (2560.0, 1517.0)),
        block((0.0, 0.0), VIEW),
    ];
    for passing in lines.chain(questions) {
        let mut comes = ground.clone();
        comes.passing = vec![passing];
        // At rest it is where it was, to the pixel.
        let mut present = floating(&ground, now, (1500.0, 700.0), 0);
        tend(&mut present, &comes, now, now + secs(1.0));
        assert_eq!(places(&present, &comes), [Some((1500.0, 700.0))]);
        assert_eq!(looks(&present, &comes, now, now + secs(1.0)).len(), 1);
        // On its way down it goes on as it went: every frame of it is as if
        // nothing had come.
        let (mut calm, mut crossed) = (Present::default(), Present::default());
        for present in [&mut calm, &mut crossed] {
            let leaving = floats(0, (1300.0, 600.0), now);
            assert!(present.let_go(leaving, WALL, &ground, PIXEL, None));
        }
        let takes = calm
            .falls_for(super::super::Kind::Present, &ground, PIXEL, 2.0)
            .unwrap();
        for frame in 0..(takes.as_millis() / 16 + 60) as u64 {
            let at = now + ms(16 * frame);
            let is = if frame < 100 { &ground } else { &comes };
            tend(&mut calm, &ground, now, at);
            tend(&mut crossed, is, now, at);
            let (is, was) = (looks(&crossed, is, now, at), looks(&calm, &ground, now, at));
            assert_eq!(is, was, "{frame}");
        }
    }
}

#[test]
fn where_a_smaller_window_has_no_room_for_all_they_make_way_and_are_back_when_it_is_larger() {
    let now = Instant::now();
    // Three near one another in the middle of a window of 1300 by 800 points,
    // which is made as small as 640 by 420, and large again; at once, and as
    // it is when it is dragged, a little at a time.
    for steps in [1, 40] {
        let large = usual(VIEW);
        let mut present = floating(&large, now, (1800.0, 800.0), 0);
        for (nth, at) in [(1960.0, 800.0), (1800.0, 960.0)].into_iter().enumerate() {
            let home = large.air(at, nth + 1, PIXEL).unwrap();
            assert!(present.rest_another(now, WALL, (nth + 1, home, 0.0), &large, PIXEL));
        }
        let was = places(&present, &large);
        let mut pushed = 0;
        for step in (0..=steps).chain((0..=steps).rev()) {
            let part = step as f32 / steps as f32;
            let view = (
                between((VIEW.0, 1280.0), part).round(),
                between((VIEW.1, 840.0), part).round(),
            );
            let ground = usual(view);
            tend(&mut present, &ground, now, now + secs(1.0));
            all_well(&present, &ground, false);
            let alone = present.gifts.iter().map(|gift| {
                let place = ground.place(gift.home, gift.share, gift.design, PIXEL);
                place.map(|place| stands_at(place, PIXEL))
            });
            let alone: Vec<Option<(f32, f32)>> = alone.collect();
            pushed += usize::from(alone != places(&present, &ground));
        }
        assert!(pushed > steps / 3, "{pushed}");
        assert_eq!(places(&present, &large), was);
    }
    // The window's own buttons are where one would be in a small window: it
    // is beside them, and back.
    let large = usual(VIEW);
    let mut present = floating(&large, now, (150.0, 130.0), 0);
    let was = places(&present, &large);
    let mut small = usual((1056.0, 300.0));
    small.taken = vec![block((0.0, 0.0), (144.0, 110.0))];
    tend(&mut present, &small, now, now + secs(1.0));
    all_well(&present, &small, false);
    assert!(places(&present, &small)[0].is_some());
    assert_eq!(places(&present, &large), was);
    // Where there is no room for it at all it is out of sight, and there
    // again when there is.
    small.taken = vec![block((0.0, 0.0), (1056.0, 300.0))];
    tend(&mut present, &small, now, now + secs(1.0));
    assert!(looks(&present, &small, now, now + secs(1.0)).is_empty());
    let line = present.describe(
        super::super::Kind::Present,
        (now, WALL),
        None,
        &small,
        Some(PIXEL),
        2.0,
    );
    assert!(
        line.contains("out of sight: no room for it there"),
        "{line}"
    );
    assert_eq!(places(&present, &large), was);
}

#[test]
fn one_that_stops_behind_is_left_behind_and_not_thrown_back_and_none_goes_faster_than_the_sleigh() {
    let now = Instant::now();
    let from = (1500.0, 700.0);
    // How it goes sideways, in points a second, over its whole way.
    let speeds = |x: f32, y: f32| -> Vec<f32> {
        let drift = Drift::new(&floats(0, from, now), (x, y), PIXEL, 2.0);
        assert!(drift.takes() <= LONGEST + 1.5, "{}", drift.takes());
        let frames = (drift.takes() * 60.0) as u32;
        let at = |frame: u32| drift.at(frame as f32 / 60.0).at.0;
        assert_eq!(at(0), from.0);
        (0..frames)
            .map(|frame| (at(frame + 1) - at(frame)) * 30.0)
            .collect()
    };
    let fastest = |speeds: &[f32]| speeds.iter().fold(0.0f32, |most, is| most.max(is.abs()));
    for y in [500.0, 800.0, 1100.0] {
        // (Its swaying is as much as this by itself.)
        let sways = fastest(&speeds(from.0, y));
        assert!(sways < 60.0, "{sways}");
        // Ahead, as far as the window goes: as fast as the sleigh at the
        // most, but where it would take too long.
        for far in (100..=1200).step_by(100) {
            let speeds = speeds(from.0 + far as f32, y);
            assert!(fastest(&speeds) <= GOES_ON + sways + 5.0, "{far}");
        }
        // Behind, as far as it goes there of itself: on with the sleigh at
        // first, and then back, far slower than that came.
        for far in (60..=600).step_by(60) {
            let speeds = speeds(from.0 - far as f32, y);
            let first: f32 = speeds[..20].iter().sum();
            assert!(first > 0.0, "{far}: {first}");
            assert!(fastest(&speeds) <= 150.0, "{far}: {}", fastest(&speeds));
        }
    }
}

#[test]
fn however_much_is_written_there_is_little_to_look_through_for_a_place() {
    // A screen of 200 rows, a word every five columns or so of its 640: more
    // than twenty thousand.
    let mut ground = window((5400.0, 3400.0), 0, |_| 0.0);
    let written = ground.written[0];
    let berth = Berth::of(0, PIXEL);
    let words = |gap: f32| -> Vec<Block> {
        let rows = (0..200).flat_map(|row| {
            let y = written.from.1 + row as f32 * 16.0;
            let along = (0..).map(move |nth| written.from.0 + gap * nth as f32);
            let along = along.take_while(|x| x + 16.0 < written.to.0);
            along.map(move |x| block((x, y), (x + 16.0, y + 16.0)))
        });
        rows.collect()
    };
    ground.words = words(41.0);
    assert!(ground.words.len() > 20_000);
    // To one that has no room between two words they are one thing: a row is
    // one thing to it.
    let there = There::new(&ground, &berth);
    assert!(there.over.len() <= 200 + ground.lain_on.len());
    // Where it has room between them, they are not.
    let room = 2.0 * berth.half;
    ground.words = words(room + 20.0);
    let there = There::new(&ground, &berth);
    assert_eq!(there.over.len(), ground.words.len() + ground.lain_on.len());
    // What is covered from one end to another is summed up right, place after
    // place.
    let over = [
        ((10.0, 20.0), 4.0),
        ((15.0, 40.0), 2.0),
        ((60.0, 61.0), 8.0),
    ];
    let ends = Covered::ends(&over);
    let mut covered = Covered::new(&ends);
    for (x, wanted) in [
        (5.0, 0.0),
        (12.0, 8.0),
        (20.0, 50.0),
        (30.0, 70.0),
        (50.0, 90.0),
        (100.0, 98.0),
    ] {
        assert_eq!(covered.upto(x), wanted, "{x}");
    }
}

#[test]
fn one_that_gave_way_to_another_stays_where_it_is_when_that_goes() {
    let now = Instant::now();
    let ground = usual(VIEW);
    // Two that are clear of each other, until the window is made so small
    // that they would not be: the later makes way.
    let mut present = floating(&ground, now, (1500.0, 700.0), 0);
    let home = ground.air((1640.0, 760.0), 1, PIXEL).unwrap();
    assert!(present.rest_another(now, WALL, (1, home, 0.0), &ground, PIXEL));
    let small = usual((1400.0, 840.0));
    let alone = |present: &Present, which: usize| {
        let gift = &present.gifts[which];
        let place = small.place(gift.home, gift.share, gift.design, PIXEL);
        place.map(|place| stands_at(place, PIXEL))
    };
    assert_ne!(places(&present, &small)[1], alone(&present, 1));
    assert_eq!(places(&present, &small)[0], alone(&present, 0));
    all_well(&present, &small, false);
    let made_way = places(&present, &small)[1];
    tend(&mut present, &small, now, now + secs(1.0));
    // The first goes: the other does not jump back.
    present.gifts.remove(0);
    tend(&mut present, &small, now, now + secs(2.0));
    assert_eq!(places(&present, &small), [made_way]);
}

#[test]
fn in_a_window_of_any_size_it_is_all_in_sight_at_the_same_share_of_it() {
    let now = Instant::now();
    let mut dice = Dice(77);
    for design in 0..DESIGNS {
        for at in [
            (0.0, 0.0),
            (2600.0, 0.0),
            (2600.0, 1600.0),
            (0.0, 1600.0),
            (1300.0, 800.0),
            (2100.0, 500.0),
        ] {
            let mut ground = window(VIEW, 0, |_| 0.0);
            (ground.taken, ground.passing) = Default::default();
            let mut present = floating(&ground, now, at, design);
            let was = places(&present, &ground)[0].unwrap();
            let share = |at: (f32, f32), view: (f32, f32)| {
                let within = Berth::of(design, PIXEL).within(view).unwrap();
                let of = |at: f32, from: f32, to: f32| (at - from) / (to - from);
                (
                    of(at.0, within.from.0, within.to.0),
                    of(at.1, within.from.1, within.to.1),
                )
            };
            let kept = share(was, VIEW);
            // Dragged from one size to another, a good many times over.
            for _ in 0..60 {
                let view = (
                    dice.between(SMALL.0 as f32, 5000.0).floor(),
                    dice.between(SMALL.1 as f32, 3000.0).floor(),
                );
                ground.view = view;
                tend(&mut present, &ground, now, now + secs(1.0));
                let at = places(&present, &ground)[0].unwrap();
                assert!(may(&ground, design, at), "{view:?} {at:?}");
                let is = share(at, view);
                let off = (is.0 - kept.0).abs().max((is.1 - kept.1).abs());
                assert!(off < 0.01, "{view:?}: {is:?} {kept:?}");
            }
            // As large as it was, it is where it was.
            ground.view = VIEW;
            assert_eq!(places(&present, &ground), [Some(was)]);
        }
    }
}

#[test]
fn as_many_as_may_be_are_there_each_clear_of_the_others_in_the_air_and_on_the_edges() {
    let now = Instant::now();
    let mut dice = Dice(4242);
    let mut mixed = 0;
    for round in 0..150 {
        let small = round % 5 == 4;
        let view = if small {
            (1400.0, 840.0)
        } else {
            (
                dice.between(1800.0, 3400.0).floor(),
                dice.between(1000.0, 2200.0).floor(),
            )
        };
        let ground = if round % 2 == 0 {
            usual(view)
        } else {
            full(view)
        };
        let mut present = Present::default();
        let mut at = now;
        for nth in 0..MOST + 1 {
            let from = (
                dice.between(0.2, 0.75) * view.0,
                dice.between(0.25, 0.8) * view.1,
            );
            let leaving = Leaving {
                aim: Aim {
                    floats: dice.roll() < 0.67,
                    on: dice.roll(),
                    down: dice.roll(),
                },
                sure: true,
                ..floats(nth + round, from, at)
            };
            let before = places(&present, &ground);
            let taken = present.let_go(leaving, clock(now, at), &ground, PIXEL, None);
            assert_eq!(taken, nth < MOST, "{round} {nth}");
            // None of those there makes way for it, in the air or after.
            for after in [0.5, 2.0, 4.0, 8.0] {
                tend(&mut present, &ground, now, at + secs(after));
                assert_eq!(places(&present, &ground)[..before.len()], before);
                all_well(&present, &ground, true);
            }
            at += secs(9.0);
        }
        let air = present.floating().count();
        mixed += usize::from((1..MOST).contains(&air));
        assert_eq!(looks(&present, &ground, now, at).len(), MOST);
        // The window is made smaller, and small: none meets another, and none
        // is out of the window.
        for part in [0.8, 0.6, 0.5] {
            let view = (
                (view.0 * part).max(SMALL.0 as f32).floor(),
                (view.1 * part).max(SMALL.1 as f32).floor(),
            );
            let ground = usual(view);
            tend(&mut present, &ground, now, at);
            all_well(&present, &ground, false);
        }
    }
    assert!(mixed > 80, "{mixed}");
}

/// The twenty-fourth and the twenty-fifth of December 2026, by a clock so
/// many hours ahead of Greenwich.
fn best_days(ahead: i64) -> [Span; 2] {
    // (Midnight at Greenwich at the start of the twenty-fourth.)
    const EVE: i64 = 1_798_070_400;
    const DAY: i64 = 86_400;
    let day = |from: i64, till: i8| Span {
        from: from - ahead * 3600,
        to: from + DAY - ahead * 3600,
        till,
        before: Some(till + 1),
        after: (till == 0).then_some(-1),
    };
    [day(EVE, 0), day(EVE + DAY, -1)]
}

#[test]
fn on_the_eve_and_the_day_every_present_of_the_apps_own_flights_finds_its_place() {
    let start = Instant::now();
    for (ahead, view, words) in [
        (0, VIEW, 0),
        (1, VIEW, 1),
        (-5, (3456.0, 2234.0), 0),
        (-8, (1400.0, 840.0), 1),
        (10, (1700.0, 1040.0), 0),
    ] {
        let ground = if words == 0 { usual(view) } else { full(view) };
        let size = (view.0 as u32, view.1 as u32);
        let sleighs = super::super::super::pixel(size, 2.0).unwrap();
        let mut santa = Santa::new(SEED, true);
        let mut present = Present::default();
        let days = best_days(ahead);
        let began = days[0].from;
        let (mut flown, mut floated, mut landed, mut most) = (0, 0, 0, 0);
        for span in days {
            santa.set_span(Some(span));
            for hour in (span.from..span.to).step_by(3600) {
                for (which, into) in santa.flights(hour).collect::<Vec<_>>() {
                    // (One in three or so has a cookie, and no present.)
                    let Some(drop) = santa.drop_of(hour, which) else {
                        continue;
                    };
                    let (key, way) = santa.flight_of(hour, which);
                    let along = Flown::of(SEED, key, way);
                    let sleigh = along.place(drop.along, size, sleighs);
                    let at = start + secs((hour - began) as f64 + into);
                    let leaving = Leaving {
                        aim: drop.aim,
                        sure: santa.is_best(hour),
                        ..Leaving::off(sleigh, sleighs, drop.design, at)
                    };
                    tend(&mut present, &ground, start, at);
                    let before = present.each().count();
                    let taken = present.let_go(leaving, clock(start, at), &ground, PIXEL, None);
                    flown += 1;
                    // None is lost but where three are there already,
                    assert_eq!(taken, before < MOST, "{ahead} {hour} {which}: {before}");
                    if !taken {
                        continue;
                    }
                    match present.gifts.last().unwrap().home {
                        Home::Air(..) => floated += 1,
                        _ => landed += 1,
                    }
                    // each is as its flight has it, where there is room,
                    let floats = matches!(present.gifts.last().unwrap().home, Home::Air(..));
                    assert_eq!(floats, drop.aim.floats, "{ahead} {hour} {which}");
                    // and none meets another or is out of sight.
                    for after in [1.0, 10.0] {
                        tend(&mut present, &ground, start, at + secs(after));
                        all_well(&present, &ground, true);
                        assert!(places(&present, &ground).iter().all(Option::is_some));
                    }
                    most = most.max(present.each().count());
                }
            }
        }
        assert!((330..410).contains(&flown), "{flown}");
        assert_eq!(most, MOST);
        let share = f64::from(landed) / f64::from(landed + floated);
        assert!((0.27..=0.40).contains(&share), "{floated} {landed}");
    }
}

#[test]
fn it_comes_down_slowly_from_the_pile_swaying_and_stops_where_it_hovers() {
    let now = Instant::now();
    let ground = usual(VIEW);
    let mut higher = 0;
    for nth in 0..60u64 {
        let mut dice = Dice(nth * 7919 + 3);
        let from = (dice.between(700.0, 2100.0), dice.between(350.0, 1100.0));
        let leaving = Leaving {
            aim: Aim {
                floats: true,
                on: dice.roll(),
                down: dice.roll(),
            },
            ..floats(nth as usize, from, now)
        };
        let mut present = Present::default();
        assert!(present.let_go(leaving, WALL, &ground, PIXEL, None));
        // (Its hover is at another point of its round for each.)
        present.gifts[0].hover = Hover::new(nth);
        let takes = present
            .falls_for(super::super::Kind::Present, &ground, PIXEL, 2.0)
            .unwrap();
        assert!((2.6..=7.5).contains(&takes.as_secs_f64()), "{takes:?}");
        let look = |present: &Present, after: Duration| {
            let looks = looks(present, &ground, now, now + after);
            looks[0]
        };
        let foot = |look: &Look| {
            let (wide, high) = look.size();
            (look.x + wide / 2.0, look.y + high)
        };
        let first = look(&present, Duration::ZERO);
        let off = (foot(&first).0 - from.0).hypot(foot(&first).1 - from.1);
        assert!(off < 1.5 && first.over && first.grown < 0.7, "{first:?}");
        assert_eq!(first.shadow, None);
        let steps = (takes.as_secs_f64() * 60.0) as u32;
        let (mut was, mut top, mut fastest) = (first, from.1, 0.0f32);
        let (mut swayed, mut before) = (0, 0.0f32);
        for step in 1..=steps {
            let after = takes * step / steps;
            assert_eq!(
                tend(&mut present, &ground, now, now + after - ms(1)),
                Next::Flying
            );
            let is = look(&present, after - ms(1));
            let (at, had) = (foot(&is), foot(&was));
            // On whole pixels, in the window, over everything, and never a
            // jump: no faster on than twenty points in a tenth of a second
            // or so.
            assert_eq!((is.x.fract(), is.y.fract()), (0.0, 0.0));
            let bounds = is.bounds();
            assert!(bounds.from.0 >= 0.0 && bounds.from.1 >= 0.0, "{is:?}");
            assert!(bounds.to.0 <= VIEW.0 && bounds.to.1 <= VIEW.1);
            assert!(is.over && !is.holds((at.0, at.1 - 20.0)));
            assert!((at.0 - had.0).abs() <= 9.0, "{was:?} {is:?}");
            assert!(is.grown >= was.grown);
            if at.1 <= top {
                top = at.1;
            } else {
                fastest = fastest.max((at.1 - had.1) * 60.0);
            }
            // (Its lean goes over from one side to the other as it sways.)
            let lean = f32::from(is.pose.lean);
            if lean != 0.0 && lean != before {
                (swayed, before) = (swayed + 1, lean);
            }
            was = is;
        }
        // From the top of its toss it only comes down: at least some fifty
        // points, and far slower than one that falls, which is at four
        // hundred points a second in the end.
        let to = places(&present, &ground)[0].unwrap();
        assert!(to.1 - top >= 0.9 * DRIFTS * PIXEL as f32 || top < 100.0);
        assert!((60.0..=460.0).contains(&fastest), "{fastest}");
        // Its shadow is there once it comes down to it, and not before; the
        // nearer it is, the stronger.
        let shades = |after: Duration| look(&present, after).shadow.map(|one| one.opacity);
        assert!(shades(takes - ms(100)).is_some_and(|strong| strong > 0.6));
        assert!(shades(takes - ms(700)) < shades(takes - ms(100)));
        assert_eq!(shades(takes / 8), None);
        assert!(swayed >= 2, "{swayed}");
        higher += usize::from(to.1 < from.1);
        // It eases to its stop: in the last fifth of a second it moves by
        // hardly a pixel of its own; and it is there and goes on from there
        // when it hovers, to the pixel, and only now takes a click.
        let last = look(&present, takes - ms(200));
        let (end, last) = (look(&present, takes), foot(&last));
        let (at, up) = (foot(&end), present.gifts[0].hover.up(PIXEL));
        assert!((at.0 - last.0).hypot(at.1 - last.1) <= 9.0, "{last:?}");
        assert_eq!(at, (to.0, to.1 - up));
        assert_eq!((end.grown, end.pose.lean), (1.0, 0));
        assert!(!present.open(now + takes, &end, None));
        tend(&mut present, &ground, now, now + takes + ms(1));
        let rests = look(&present, takes + ms(1));
        assert_eq!((rests.x, rests.y, rests.over), (end.x, end.y, false));
        assert_eq!(rests.shadow, end.shadow, "{nth} {end:?}");
        let (from, to) = (rests.bounds().from, rests.bounds().to);
        let middle = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
        assert!(rests.holds(middle));
        for beside in [
            (from.0 - 1.0, middle.1),
            (to.0 + 1.0, middle.1),
            (middle.0, from.1 - 1.0),
            (middle.0, to.1 + 1.0),
        ] {
            assert!(!rests.holds(beside), "{beside:?}");
        }
        assert!(present.open(now + takes + ms(2), &rests, None));
    }
    // Some stop higher than the sleigh was.
    assert!(higher > 3, "{higher}");
}

#[test]
fn one_not_watched_on_its_way_down_is_simply_there() {
    let now = Instant::now();
    let ground = usual(VIEW);
    let mut present = Present::default();
    let leaving = floats(1, (1500.0, 500.0), now);
    assert!(present.let_go(leaving, WALL, &ground, PIXEL, None));
    assert_eq!(
        tend(&mut present, &ground, now, now + ms(300)),
        Next::Flying
    );
    let hidden = Some(Grounded::Unseen);
    let next = present.tend(
        now + ms(400),
        clock(now, now + ms(400)),
        hidden,
        &ground,
        Some(PIXEL),
        2.0,
    );
    assert_eq!(next, Next::Nothing);
    tend(&mut present, &ground, now, now + ms(600));
    assert!(matches!(present.gifts[0].stage, Stage::Resting { .. }));
    let look = looks(&present, &ground, now, now + ms(600))[0];
    assert!(!look.over && look.floats());
}

/// Where each floating is above its lowest, in physical pixels, as drawn.
fn heights(present: &Present, ground: &Ground, now: Instant, at: Instant) -> Vec<f32> {
    let looks = looks(present, ground, now, at);
    let lowest = present.places(ground, PIXEL).into_iter();
    lowest
        .zip(&looks)
        .map(|(lowest, look)| lowest.unwrap().1 - look.y)
        .collect()
}

/// As many as there may be, floating side by side, that make no moves but their
/// hovering.
fn several(ground: &Ground, now: Instant) -> Present {
    let mut present = floating(ground, now, (600.0, 1200.0), 0);
    for (nth, x) in [900.0, 1200.0].into_iter().enumerate() {
        let home = ground.air((x, 1200.0), nth + 1, PIXEL).unwrap();
        assert!(present.rest_another(now, WALL, (nth + 1, home, 0.0), ground, PIXEL));
    }
    present.calm();
    assert_eq!(present.floating().count(), MOST);
    present
}

#[test]
fn it_hovers_by_whole_pixels_and_asks_for_few_frames_and_none_where_it_snows_or_is_hidden() {
    let now = Instant::now();
    let ground = usual(VIEW);
    let mut present = several(&ground, now);
    // A frame when one is asked for, and none between, for a minute.
    let (mut at, mut frames, mut seen) = (now, 0, Vec::new());
    while at < now + secs(60.0) {
        let next = tend(&mut present, &ground, now, at);
        seen.push((at, heights(&present, &ground, now, at)));
        let Next::At(due) = next else {
            panic!("{next:?}");
        };
        assert!(due > at);
        (at, frames) = (due, frames + 1);
    }
    // Four a second at the most for all of them, and each shows something new.
    assert!((180..=241).contains(&frames), "{frames}");
    for pair in seen.windows(2) {
        assert_ne!(pair[0].1, pair[1].1);
        for (was, is) in pair[0].1.iter().zip(&pair[1].1) {
            // By half a pixel of its own at a time, up to two in all: whole
            // ones of the screen's.
            assert!((was - is).abs() <= PIXEL as f32 / 2.0);
            assert!(is.fract() == 0.0 && (0.0..=2.0 * PIXEL as f32).contains(is));
        }
    }
    for which in 0..MOST {
        let own = seen.iter().map(|(_, heights)| heights[which]);
        let (low, high) = own.fold((f32::MAX, 0.0f32), |(low, high), is| {
            (low.min(is), high.max(is))
        });
        assert_eq!((low, high), (0.0, 8.0));
        // Once round in three seconds: as it was then, it is again.
        for (at, heights) in &seen {
            let later = seen.iter().rev().find(|(then, _)| *then <= *at + secs(3.0));
            let (_, later) = later.unwrap();
            if *at + secs(3.0) < now + secs(59.0) {
                assert_eq!(heights[which], later[which]);
            }
        }
        // No two keep step.
        for other in 0..which {
            assert!(
                seen.iter()
                    .any(|(_, heights)| heights[which] != heights[other])
            );
        }
    }
    // At other sizes of a pixel it is on whole ones of the screen's too.
    for pixel in [2, 3, 5] {
        for ticks in 0..12 {
            let hover = Hover { ticks, upto: None };
            assert_eq!(hover.up(pixel).fract(), 0.0);
            assert!(hover.up(pixel) <= 2.0 * pixel as f32);
        }
    }
    // One alone asks for less than three a second.
    let mut one = floating(&ground, now, (1500.0, 700.0), 0);
    one.calm();
    let (mut at, mut frames) = (now, 0);
    while let Next::At(due) = tend(&mut one, &ground, now, at)
        && due < now + secs(60.0)
    {
        (at, frames) = (due, frames + 1);
    }
    assert!((140..=165).contains(&frames), "{frames}");
    // Where the snow falls the window is drawn ten times a second: they go up
    // and down with that, and ask for nothing but to be gone at their time.
    let mut present = several(&ground, now);
    let mut moved = 0;
    let mut was = heights(&present, &ground, now, now);
    for step in 0..100 {
        let at = now + ms(100 * step);
        present.snowed(Some(true));
        let next = tend(&mut present, &ground, now, at);
        assert_eq!(next, Next::At(now + STAYS - FADES));
        let is = heights(&present, &ground, now, at);
        moved += usize::from(is != was);
        was = is;
    }
    assert!(moved > 30, "{moved}");
    // Hidden, for nothing at all; and seen again, it goes on from where it
    // was, by a step at a time.
    let hidden = Some(Grounded::Unseen);
    let mut present = several(&ground, now);
    tend(&mut present, &ground, now, now);
    let was = heights(&present, &ground, now, now);
    for after in (1..9000).step_by(700) {
        let at = now + ms(after);
        let next = present.tend(at, clock(now, at), hidden, &ground, Some(PIXEL), 2.0);
        assert_eq!(next, Next::Nothing);
    }
    tend(&mut present, &ground, now, now + ms(9100));
    assert_eq!(heights(&present, &ground, now, now + ms(9100)), was);
}

#[test]
fn to_save_power_they_hang_still_and_ask_for_nothing_until_they_go() {
    let now = Instant::now();
    let ground = usual(VIEW);
    let mut present = several(&ground, now);
    tend(&mut present, &ground, now, now + secs(3.0));
    let was = heights(&present, &ground, now, now + secs(3.0));
    present.hang(true);
    for step in 0..200 {
        let at = now + secs(3.0) + ms(400 * step);
        let next = tend(&mut present, &ground, now, at);
        assert_eq!(next, Next::At(now + STAYS - FADES));
        assert_eq!(heights(&present, &ground, now, at), was);
    }
    // And on from there.
    present.hang(false);
    let on = now + secs(90.0);
    let next = tend(&mut present, &ground, now, on);
    assert_eq!(heights(&present, &ground, now, on), was);
    assert!(matches!(next, Next::At(at) if at < on + secs(2.0)));
}

#[test]
fn it_holds_still_while_somebody_types_into_whichever_session_and_goes_on_after() {
    let now = Instant::now();
    let ground = usual(VIEW);
    let mut present = several(&ground, now);
    tend(&mut present, &ground, now, now);
    // Words for ten seconds, with pauses of up to a second and a little; a
    // frame every tenth of a second, as somebody typing has.
    let typing = secs(10.0);
    let key = |after: Duration| ms(after.as_millis() as u64 / 1200 * 1200);
    let mut was = heights(&present, &ground, now, now);
    let first = was.clone();
    let mut steps = 0;
    for step in 0..400u64 {
        let after = ms(50 * step);
        let last = key(after.min(typing));
        present.heard(Some(9), Some(now + last));
        tend(&mut present, &ground, now, now + after);
        let is = heights(&present, &ground, now, now + after);
        if after < last + wiggle::HUSH - EARLY {
            assert_eq!(is, first, "{after:?}");
        } else {
            // From there on it goes on, a step at a time: no jump.
            for (was, is) in was.iter().zip(&is) {
                assert!((was - is).abs() <= PIXEL as f32 / 2.0, "{after:?}");
            }
            steps += usize::from(was != is);
        }
        was = is;
    }
    assert!(steps > 20, "{steps}");
    // With no snow to draw frames it asks for one once it may move again,
    // and not before.
    let mut present = several(&ground, now);
    present.heard(None, Some(now));
    let Next::At(due) = tend(&mut present, &ground, now, now) else {
        panic!("it is woken");
    };
    let after = due - now;
    assert!((wiggle::HUSH..wiggle::HUSH + ms(600)).contains(&after));
}

#[test]
fn it_wiggles_as_the_others_do_and_not_while_somebody_types() {
    let now = Instant::now();
    let ground = usual(VIEW);
    let mut present = floating(&ground, now, (1500.0, 700.0), 0);
    let mut poses = std::collections::HashSet::new();
    let mut at = now;
    while at < now + secs(30.0) {
        let Next::At(due) = tend(&mut present, &ground, now, at) else {
            panic!("it lies there");
        };
        let look = looks(&present, &ground, now, at)[0];
        assert!(look.pose.floats);
        poses.insert(look.pose);
        at = due;
    }
    assert!(poses.len() > 20, "{}", poses.len());
    // It is over whichever session it is that is typed into.
    for session in [None, Some(1), Some(2)] {
        present.heard(session, Some(now));
        assert_eq!(present.typed(), [Some(now)]);
    }
}

#[test]
fn its_shadow_is_under_it_wider_when_it_is_lower_and_plain_on_dark_and_light() {
    // From the lowest to the highest it hovers.
    let home = (1500.0, 700.0);
    let under = |above: f32| Shadow::under(home, above, 0, PIXEL).unwrap();
    let (low, high) = (under(0.0), under(8.0));
    assert!(low.wide > under(4.0).wide && under(4.0).wide > high.wide);
    assert!(low.opacity > high.opacity && high.opacity > 0.8);
    // It stays where it is while the present goes up and down over it: under
    // its foot, clear of it, and in the room the present keeps.
    assert_eq!((low.at, high.at), (low.at, low.at));
    let size = Shadow::size(PIXEL);
    assert_eq!(low.at.0, home.0);
    assert!(low.at.1 > home.1 && low.at.1 + size.1 <= home.1 + BELOW * PIXEL as f32);
    // None far up, on its way down.
    assert_eq!(Shadow::under(home, 100.0, 0, PIXEL), None);
    for design in 0..DESIGNS {
        // No wider than the present, and its light within its picture.
        let wide = Shadow::under(home, 0.0, design, PIXEL).unwrap().wide;
        assert!(wide as f32 * PIXEL as f32 <= 2.0 * Size::of(design, PIXEL).half);
        let rgba = Shadow::picture(design, wide);
        assert_eq!(rgba.len(), SHADOW.0 * SHADOW.1 * 4);
        let at = |x: usize, y: usize| &rgba[(y * SHADOW.0 + x) * 4..][..4];
        let on = |px: &[u8], ground: f32| -> f32 {
            let left = 1.0 - f32::from(px[3]) / 255.0;
            let sum: f32 = px[..3]
                .iter()
                .map(|part| f32::from(*part) + ground * left)
                .sum();
            sum / 3.0
        };
        let lit = |px: &[u8]| px[..3].iter().max().copied().unwrap_or(0);
        let (middle, edge) = ((SHADOW.0 / 2, SHADOW.1 / 2), (SHADOW.0 - wide) / 2 - 1);
        // On a light ground it is far darker than that; on the terminals' it
        // is darker; and on the darkest there is, the light about it shows.
        assert!(on(at(middle.0, middle.1), 250.0) < 150.0, "{design}");
        assert!(on(at(middle.0, middle.1), 45.0) < 35.0, "{design}");
        assert!(lit(at(edge, middle.1)) > 24, "{design}");
        // It is soft: nothing of it at its picture's edge.
        for x in 0..SHADOW.0 {
            assert!(at(x, 0)[3] < 40 && at(x, SHADOW.1 - 1)[3] < 40);
        }
        assert_eq!((at(0, 3)[3], at(SHADOW.0 - 1, 3)[3]), (0, 0));
    }
}

#[test]
fn the_glow_of_one_that_floats_goes_all_round_it() {
    for design in 0..DESIGNS {
        let still = Pose {
            floats: true,
            ..Pose::STILL
        };
        let floats = super::super::posed(design, still);
        let lies = super::super::posed(design, Pose::STILL);
        assert_eq!(lies.len(), WIDTH * HEIGHT * 4);
        assert_eq!(floats.len(), WIDTH * (HEIGHT + wiggle::GLOWS_UNDER) * 4);
        // The same but for what is under its foot, where the glow goes on and
        // fades out.
        let near = |a: &[u8], b: &[u8]| a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 24);
        assert!(near(&floats[..lies.len()], &lies), "{design}");
        let row = |nth: usize| &floats[(HEIGHT + nth) * WIDTH * 4..][..WIDTH * 4];
        let light = |nth: usize| row(nth).iter().map(|part| u32::from(*part)).sum::<u32>();
        assert!(light(0) > light(2) && light(2) > light(4), "{design}");
        assert!(light(0) > 500, "{design}");
    }
}

#[test]
fn it_says_where_it_floats() {
    let now = Instant::now();
    let ground = usual(VIEW);
    let mut present = floating(&ground, now, (1500.0, 700.0), 0);
    present.calm();
    let line = present.describe(
        super::super::Kind::Present,
        (now, WALL),
        None,
        &ground,
        Some(PIXEL),
        2.0,
    );
    // (The first of all is five ticks on in its round: as high as it goes, two
    // of its pixels up.)
    assert_eq!(
        line,
        "present: floating design=1 on=the air (0.58,0.41) at=728,306 size=44x40 middle=750,326 goes in 1920s"
    );
    let mut present = Present::default();
    let leaving = floats(0, (1500.0, 500.0), now);
    assert!(present.let_go(leaving, WALL, &ground, PIXEL, None));
    let line = present.describe(
        super::super::Kind::Present,
        (now + secs(0.5), WALL),
        None,
        &ground,
        Some(PIXEL),
        2.0,
    );
    assert!(line.starts_with("present: drifting design=1 on=the air ("));
}
