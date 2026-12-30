use super::*;
use crate::turns::{self, Facts, Turns};
use std::collections::HashSet;

/// A window of 1300 by 800 points at two pixels to a point: the band
/// under its sessions' windows (seventy-two pixels high) and the tag
/// under its focused window.
const BAND: Band = Band {
    viewport: (2600, 1600),
    room: 72.0,
    scale: 2.0,
    tag: Some((434.0, 616.0)),
    snowman: None,
    button: None,
    presents: [None; PRESENTS],
    snow: Some(SNOWFALL),
};
/// Snow as it lies after it has snowed a while: enough for a snowball.
const SNOWFALL: Snowfall = Snowfall {
    seed: 1,
    fallen: 2000.0,
    lies: true,
    bare: [None; BARE],
};
/// An hour of the clock, some time in 2027.
const HOUR: i64 = 1_800_000_000;

fn wall(hour: i64, into: f64) -> Option<Wall> {
    Some(Wall { hour, into })
}

fn secs(secs: f32) -> Duration {
    Duration::from_secs_f32(secs)
}

/// The window as a test has it: a band (or none), and the dog awake.
fn stage(band: Option<Band>) -> Stage {
    Stage {
        band,
        dog_free: true,
        christmas: true,
    }
}

#[test]
fn once_christmas_is_over_neither_a_chase_nor_carol_singers_come() {
    let start = Instant::now();
    for kind in [Kind::Chase, Kind::Carols, Kind::Penguins, Kind::Reindeer] {
        let (hour, at) = an_hour_with(kind);
        for christmas in [true, false] {
            let mut runners = Runners::new(SEED, true);
            let mut turns = Turns::default();
            let stage = Stage {
                christmas,
                ..stage(Some(BAND))
            };
            runners.tend_in_turn(start, wall(hour, at), None, &stage, &mut turns);
            let comes = christmas || !Act::of(kind).of_christmas();
            assert_eq!(runners.under_way(), comes.then_some(kind), "{kind:?}");
            assert!(!turns.waits(Act::of(kind)));
        }
    }
    // One that has fallen due before, and waits for its turn as it ends, does not
    // set out after.
    let (hour, at) = an_hour_with(Kind::Carols);
    let after = |secs: f64| start + Duration::from_secs_f64(secs);
    let mut runners = Runners::new(SEED, true);
    let mut turns = Turns::default();
    let mut plow = crate::turns::Facts::default();
    plow.on[Act::Plow.index()] = true;
    turns.tend(start, &plow);
    runners.tend_in_turn(start, wall(hour, at), None, &stage(Some(BAND)), &mut turns);
    assert!(turns.waits(Act::Carols));
    let over = Stage {
        christmas: false,
        ..stage(Some(BAND))
    };
    for secs in 1..200 {
        turns.tend(after(f64::from(secs)), &crate::turns::Facts::default());
        let now = wall(hour, at + f64::from(secs));
        runners.tend_in_turn(after(f64::from(secs)), now, None, &over, &mut turns);
        assert_ne!(runners.under_way(), Some(Kind::Carols));
    }
}

#[test]
fn a_reindeer_has_no_red_about_it_once_christmas_is_over() {
    let red = |rgba: &[u8]| {
        let pixels = rgba.chunks(4);
        let red = |p: &&[u8]| p[0] > 0x80 && p[0].saturating_sub(p[1]) > 0x70 && p[2] < 0x58;
        let gold = |p: &&[u8]| p[..3] == [0xff, 0xc8, 0x3a];
        pixels.filter(|p| red(p) || gold(p)).count()
    };
    for frame in 0..Shape::Reindeer.art().frames.len() {
        for mirrored in [false, true] {
            let dressed = picture(Shape::Reindeer, frame, mirrored);
            let plain = unharnessed(Shape::Reindeer, frame, mirrored);
            assert!(red(&dressed) > 3 && red(&plain) == 0, "{frame}");
            // It is the same animal: no pixel more or less.
            let shape = |rgba: &[u8]| rgba.chunks(4).map(|p| p[3]).collect::<Vec<_>>();
            assert_eq!(shape(&dressed), shape(&plain));
            // And nobody else is any different.
            let dog = |f: fn(Shape, usize, bool) -> Vec<u8>| f(Shape::Fox, frame % 4, mirrored);
            assert_eq!(dog(picture), dog(unharnessed));
        }
    }
}

fn visits(hour: i64) -> Vec<(f64, Kind)> {
    moments(SEED, hour)
}

/// The first hour from `HOUR` on with a visit of a kind, and its moment.
fn an_hour_with(kind: Kind) -> (i64, f64) {
    (0..)
        .map(|hours| HOUR + hours * 3600)
        .find_map(|hour| {
            let moments = visits(hour);
            let found = moments.iter().find(|(_, which)| *which == kind);
            found.map(|(at, _)| (hour, *at))
        })
        .unwrap()
}

/// Whether the window is asked for a frame about now: something moves.
fn moving(next: Next, now: Instant) -> bool {
    matches!(next, Next::At(at) if at <= now + secs(0.05))
}

/// Every figure of a plan, every hundredth of a second from when it sets
/// out until it is over.
fn crossing(plan: &Plan) -> impl Iterator<Item = (f32, Vec<Figure>)> + '_ {
    let steps = (plan.lasts() * 100.0) as usize;
    (0..=steps).map(move |step| {
        let since = step as f32 / 100.0;
        (since, plan.figures(since))
    })
}

/// Every visit that falls due over so many hours from `HOUR` on, in
/// seconds since 1970, in order, each hour asked for once; and checks on
/// the way that each is in its hour, and a chase within its hour's
/// `EDGE`s.
fn season(hours: i64) -> Vec<(f64, Kind)> {
    let mut all: Vec<(f64, Kind)> = Vec::new();
    for count in 0..hours {
        let hour = HOUR + count * 3600;
        let these = visits(hour);
        assert!(these.windows(2).all(|pair| pair[0].0 <= pair[1].0));
        for (at, kind) in &these {
            assert!((0.0..3600.0).contains(at), "{at}");
            if *kind == Kind::Chase {
                assert!((EDGE..=3600.0 - EDGE).contains(at), "{at}");
            }
            all.push((hour as f64 + at, *kind));
        }
    }
    all
}

/// How many of each kind come an hour, on the whole, of `all` over so
/// many hours.
fn rates(all: &[(f64, Kind)], hours: i64) -> [f64; 6] {
    Kind::ALL.map(|kind| {
        let count = all.iter().filter(|(_, k)| *k == kind).count();
        count as f64 / hours as f64
    })
}

/// The times between one visit of a kind and the next, in seconds.
fn gaps(all: &[(f64, Kind)], kind: Kind) -> Vec<f64> {
    let times: Vec<f64> = all
        .iter()
        .filter(|(_, k)| *k == kind)
        .map(|(at, _)| *at)
        .collect();
    times.windows(2).map(|pair| pair[1] - pair[0]).collect()
}

/// The least, the most and the mean of some times, and how many of them
/// are within a chain's `every`, as a share.
fn spread(gaps: &[f64], every: (f64, f64)) -> (f64, f64, f64, f64) {
    let least = gaps.iter().copied().fold(f64::MAX, f64::min);
    let most = gaps.iter().copied().fold(f64::MIN, f64::max);
    let mean = gaps.iter().sum::<f64>() / gaps.len() as f64;
    let inside = gaps
        .iter()
        .filter(|gap| (every.0 - 1e-6..=every.1 + 1e-6).contains(*gap))
        .count();
    (least, most, mean, inside as f64 / gaps.len() as f64)
}

const SEASON: i64 = 90 * 24;

/// What the visits tell the queue: which kind is under way.
fn facts(runners: &Runners) -> Facts {
    let mut facts = Facts::default();
    if let Some(kind) = runners.under_way() {
        facts.on[Act::of(kind).index()] = true;
    }
    facts
}

#[test]
fn a_chase_comes_one_hour_in_two_and_the_same_hours_whenever_asked() {
    // Ten years of hours: the share is the seed's.
    let chases = (0..87_600)
        .filter(|count| chance(SEED, HOUR + count * 3600, 1) < CHASES)
        .count() as f64
        / 87_600.0;
    assert!((0.49..=0.51).contains(&chases), "{chases}");
    // And as they fall due, over a few years: an hour with one has one,
    // some minutes from either end of it, so never two close together.
    let all = season(20_000);
    let [_, _, chases, ..] = rates(&all, 20_000);
    assert!((0.47..=0.53).contains(&chases), "{chases}");
    let (least, ..) = spread(&gaps(&all, Kind::Chase), (0.0, 0.0));
    assert!(least >= 2.0 * EDGE - 1e-6, "{least}");
    // The hours that had one in three before are among those that have
    // one now (the chance is the hour's, as it was).
    for count in 0..2000 {
        let hour = HOUR + count * 3600;
        if chance(SEED, hour, 1) < 1.0 / 3.0 {
            assert!(visits(hour).iter().any(|(_, k)| *k == Kind::Chase));
        }
    }
}

#[test]
fn the_reindeer_come_every_30_to_50_minutes_the_penguins_every_45_to_60_and_the_carol_singers_every_30_to_90_each_by_a_chain_of_their_own()
 {
    let [reindeer, penguins, carols] = CHAINS;
    assert_eq!(
        (carols.kind, carols.every),
        (Kind::Carols, (1800.0, 5400.0))
    );
    assert_eq!(
        (reindeer.kind, reindeer.every),
        (Kind::Reindeer, (1800.0, 3000.0))
    );
    assert_eq!(
        (penguins.kind, penguins.every),
        (Kind::Penguins, (2700.0, 3600.0))
    );
    // As chance has them: always within the chain's times, any time in
    // them as likely as another, and their middle on the whole (forty
    // minutes, fifty-two and a half, sixty), run after run and across the
    // runs. (Counted by the minute, or for the singers, whose times are
    // spread over an hour, by every three.)
    let span = (HOUR as f64, HOUR as f64 + 2000.0 * 24.0 * 3600.0);
    for chain in CHAINS {
        let moments = chain_moments(SEED, chain, span.0, span.1);
        let gaps: Vec<f64> = moments.windows(2).map(|pair| pair[1] - pair[0]).collect();
        let (least, most, mean, inside) = spread(&gaps, chain.every);
        assert_eq!(inside, 1.0, "{least} {most}");
        let middle = (chain.every.0 + chain.every.1) / 2.0;
        assert!((mean - middle).abs() < 2.0, "{mean}");
        let bins = (((chain.every.1 - chain.every.0) / 60.0) as usize).min(20);
        let wide = (chain.every.1 - chain.every.0) / bins as f64;
        let mut minutes = vec![0usize; bins];
        for gap in &gaps {
            minutes[(((gap - chain.every.0) / wide) as usize).min(bins - 1)] += 1;
        }
        let each = gaps.len() as f64 / bins as f64;
        for count in &minutes {
            assert!((*count as f64 / each - 1.0).abs() < 0.08, "{minutes:?}");
        }
    }
    // And as they fall due, hour by hour over a season: the chains'
    // moments and no others, nothing moved, so every time from one to the
    // next is the chain's.
    let all = season(SEASON);
    let [reindeer, penguins, chases, carols, foxes, snowballs] = rates(&all, SEASON);
    assert!((reindeer - 60.0 / 40.0).abs() < 0.015, "{reindeer}");
    assert!((penguins - 60.0 / 52.5).abs() < 0.01, "{penguins}");
    assert!((carols - 1.0).abs() < 0.015, "{carols}");
    // (The fox and the snowball come by the weather, not by the clock:
    // see `deep`.)
    assert_eq!((foxes, snowballs), (0.0, 0.0));
    assert!((0.45..=0.55).contains(&chases), "{chases}");
    let to = (HOUR + SEASON * 3600) as f64;
    for chain in CHAINS {
        let kind = chain.kind;
        let due: Vec<f64> = all
            .iter()
            .filter(|(_, k)| *k == kind)
            .map(|(at, _)| *at)
            .collect();
        let chained: Vec<f64> = chain_moments(SEED, chain, HOUR as f64, to)
            .into_iter()
            .filter(|at| *at < to)
            .collect();
        assert_eq!(due.len(), chained.len(), "{kind:?}");
        for (due, chained) in due.iter().zip(&chained) {
            assert!((due - chained).abs() < 1e-3, "{kind:?}: {due} {chained}");
        }
        let (least, most, mean, inside) = spread(&gaps(&all, kind), chain.every);
        assert_eq!(inside, 1.0, "{kind:?}: {least} {most}");
        // (Over a season a chain is as far from where its runs' lengths
        // alone would have it as it has wandered: the singers', whose
        // times are spread the widest, the furthest.)
        let middle = (chain.every.0 + chain.every.1) / 2.0;
        let near = if kind == Kind::Carols { 30.0 } else { 10.0 };
        assert!((mean - middle).abs() < near, "{kind:?}: {mean}");
    }
    // None keeps to the clock: they come at every minute of the hour,
    // and in each five minutes of it about as often as in another.
    for kind in [Kind::Reindeer, Kind::Penguins, Kind::Carols] {
        let (mut minutes, mut fives) = ([0usize; 60], [0usize; 12]);
        for (at, _) in all.iter().filter(|(_, k)| *k == kind) {
            let minute = (at.rem_euclid(3600.0) / 60.0) as usize;
            minutes[minute] += 1;
            fives[minute / 5] += 1;
        }
        assert!(
            minutes.iter().all(|count| *count > 0),
            "{kind:?} {minutes:?}"
        );
        let each = all.iter().filter(|(_, k)| *k == kind).count() as f64 / 12.0;
        for count in fives {
            assert!(
                (count as f64 / each - 1.0).abs() < 0.25,
                "{kind:?} {fives:?}"
            );
        }
    }
    // Nor to each other: how long after a reindeer the next penguins are
    // due is anything from no time to the most, over a season and over a
    // year of them, and no length of it stands out. (Nothing keeps the
    // two apart: where they fall due together, they take turns.)
    let after = |reindeer: &[f64], penguins: &[f64]| {
        let mut after = [0usize; 60];
        for at in reindeer {
            let next = penguins
                .iter()
                .find(|then| *then > at)
                .map(|then| then - at);
            if let Some(next) = next {
                after[((next / 60.0) as usize).min(59)] += 1;
            }
        }
        after
    };
    let [reindeer, penguins, ..] = CHAINS.map(|chain| chain_moments(SEED, chain, HOUR as f64, to));
    let year = (HOUR + 365 * 24 * 3600) as f64;
    let [all_reindeer, all_penguins, ..] =
        CHAINS.map(|chain| chain_moments(SEED, chain, HOUR as f64, year));
    for after in [
        after(&reindeer, &penguins),
        after(&all_reindeer, &all_penguins),
    ] {
        let used = after.iter().filter(|count| **count > 0).count();
        let most = *after.iter().max().unwrap() as f64 / after.iter().sum::<usize>() as f64;
        assert!(used >= 55 && most < 0.04, "{after:?}");
    }
    // Another seed has other chains.
    assert_ne!(visits(HOUR), moments(SEED + 1, HOUR));
}

#[test]
fn the_visits_about_a_moment_are_the_same_whatever_was_asked_before() {
    // Asked hour by hour from the start, from the end, and in no order at
    // all, by the same window and by new ones: the same.
    let hours: Vec<i64> = (0..300).map(|count| HOUR + count * 3600).collect();
    let first: Vec<_> = hours.iter().map(|hour| visits(*hour)).collect();
    let backwards: Vec<_> = hours.iter().rev().map(|hour| visits(*hour)).collect();
    assert!(first.iter().eq(backwards.iter().rev()));
    let runners = Runners::new(SEED, true);
    for step in [7, 1, 13, 1] {
        for index in (0..hours.len()).step_by(step) {
            let index = (index * 37) % hours.len();
            assert_eq!(&runners.hour(hours[index])[..], &first[index][..]);
        }
    }
    // Across the start of a run of each chain, which is where the visits
    // of one run end and those of the next begin: its first visit is
    // there, at its moment, and none twice.
    for chain in CHAINS {
        let kind = chain.kind;
        for run in 0..40 {
            let begins = run_begins(SEED, chain, run_of(SEED, chain, HOUR as f64) + run);
            let hour = HOUR + ((begins - HOUR as f64) / 3600.0).floor() as i64 * 3600;
            let around: Vec<f64> = [hour - 3600, hour, hour + 3600]
                .iter()
                .flat_map(|hour| {
                    let start = *hour as f64;
                    visits(*hour)
                        .into_iter()
                        .filter(|(_, k)| *k == kind)
                        .map(move |(at, _)| start + at)
                })
                .collect();
            assert!(
                around.iter().any(|at| (at - begins).abs() < 1e-3),
                "{kind:?} {run}"
            );
            assert!(
                around
                    .windows(2)
                    .all(|pair| pair[1] - pair[0] >= chain.every.0 - 1e-3),
                "{around:?}"
            );
        }
    }
}

#[test]
fn an_hours_visits_are_looked_up_before_anything_is_worked_out() {
    // The window asks about the hour it is in on every frame while a
    // visit is due: what was worked out once is kept, and found again
    // without anything being worked out (it is the very same list).
    let runners = Runners::new(SEED, true);
    let first = runners.hour(HOUR);
    for _ in 0..1000 {
        assert!(Rc::ptr_eq(&first, &runners.hour(HOUR)));
    }
    // A few hours are kept at a time: enough for the hour, and the one
    // looked ahead to.
    let next = runners.hour(HOUR + 3600);
    assert!(Rc::ptr_eq(&first, &runners.hour(HOUR)));
    assert!(Rc::ptr_eq(&next, &runners.hour(HOUR + 3600)));
    assert!(runners.known.borrow().len() <= 4);
    // And an hour costs little to work out anew: a year of them, each
    // asked of a window that has kept none.
    let began = Instant::now();
    for count in 0..8760 {
        Runners::new(SEED, true).hour(HOUR + count * 3600);
    }
    assert!(began.elapsed() < Duration::from_secs(20));
}

#[test]
fn a_visit_sets_out_at_its_moment_once_and_at_once_if_nothing_else_is_on() {
    let start = Instant::now();
    let (hour, at) = an_hour_with(Kind::Reindeer);
    let mut runners = Runners::new(SEED, true);
    let mut turns = Turns::default();
    // Before it, a wake-up at its moment and nothing else.
    let (next, cues) = runners.tend_in_turn(
        start,
        wall(hour, at - 100.0),
        None,
        &stage(Some(BAND)),
        &mut turns,
    );
    assert_eq!(next, Next::At(start + Duration::from_secs(100)));
    assert!(cues.is_empty() && !runners.busy());
    // At it, the reindeer sets out, and is drawn as it moves.
    let began = start + Duration::from_secs(100);
    let (next, _) =
        runners.tend_in_turn(began, wall(hour, at), None, &stage(Some(BAND)), &mut turns);
    assert!(moving(next, began), "{next:?}");
    let look = runners.look(began).unwrap();
    assert_eq!(look.kind, Kind::Reindeer);
    assert!(runners.busy());
    assert_eq!(runners.under_way(), Some(Kind::Reindeer));
    // Put back to its moment after, it does not come again.
    runners.off(began);
    let (next, _) = runners.tend(began, wall(hour, at + 0.5), None, &stage(Some(BAND)));
    assert!(matches!(next, Next::At(_)), "{next:?}");
    assert!(!runners.busy());
}

#[test]
fn a_visit_due_while_something_else_is_on_waits_its_turn_and_comes_after_the_pause() {
    let start = Instant::now();
    let (hour, at) = an_hour_with(Kind::Penguins);
    let after = |secs: f64| start + Duration::from_secs_f64(secs);
    let mut runners = Runners::new(SEED, true);
    let mut turns = Turns::default();
    // The sleigh is in the air at its moment.
    let mut sleigh = Facts::default();
    sleigh.on[Act::Sleigh.index()] = true;
    turns.tend(start, &sleigh);
    let tend = |runners: &mut Runners, turns: &mut Turns, secs: f64| {
        let wall = wall(hour, at + secs);
        runners.tend_in_turn(after(secs), wall, None, &stage(Some(BAND)), turns)
    };
    tend(&mut runners, &mut turns, 0.0);
    assert!(!runners.busy() && turns.waits(Act::Penguins));
    let line = runners.describe(start, wall(hour, at + 1.0), None, 2.0, None);
    assert!(line.contains("waiting for a turn: penguins"), "{line}");
    // (The window is looked over for it while it waits: it may be let go
    // at any frame.)
    assert!(runners.wanted(None, None));
    // Its moment long gone, it waits still: it is not missed.
    for secs in [1.0, 2.5, 5.0] {
        turns.tend(after(secs), &sleigh);
        tend(&mut runners, &mut turns, secs);
        assert!(!runners.busy() && turns.waits(Act::Penguins), "{secs}");
        assert_eq!(turns.settle(after(secs), &sleigh), {
            let longest = Duration::from_secs_f64(Act::Sleigh.longest());
            Next::At(start + longest)
        });
    }
    // The sleigh is gone: the pause, and then the penguins, in the frame
    // the queue asked for.
    let wake = match turns.settle(after(8.0), &Facts::default()) {
        Next::At(wake) => wake,
        next => panic!("{next:?}"),
    };
    let pause = wake.duration_since(after(8.0)).as_secs_f64();
    assert!(
        (turns::PAUSE.0..=turns::PAUSE.1).contains(&pause),
        "{pause}"
    );
    turns.tend(after(8.0 + pause - 0.1), &Facts::default());
    tend(&mut runners, &mut turns, 8.0 + pause - 0.1);
    assert!(!runners.busy());
    turns.tend(wake, &Facts::default());
    let (next, _) = tend(&mut runners, &mut turns, 8.0 + pause);
    assert!(moving(next, wake), "{next:?}");
    assert_eq!(runners.under_way(), Some(Kind::Penguins));
    assert!(!turns.waits(Act::Penguins));
    assert_eq!(turns.settle(wake, &facts(&runners)), Next::Nothing);
}

#[test]
fn of_two_visits_due_together_one_comes_first_and_never_two_of_a_kind_wait() {
    let start = Instant::now();
    let after = |secs: f64| start + Duration::from_secs_f64(secs);
    let mut runners = Runners::new(SEED, false);
    let mut turns = Turns::default();
    // A reindeer falls due, and a chase and penguins in the same moment,
    // as it sets out.
    assert!(runners.book(start, Kind::Reindeer, 1, &BAND, &mut turns));
    assert_eq!(runners.under_way(), Some(Kind::Reindeer));
    turns.settle(start, &facts(&runners));
    assert!(runners.book(start, Kind::Chase, 1, &BAND, &mut turns));
    assert!(runners.book(start, Kind::Penguins, 1, &BAND, &mut turns));
    assert_eq!(runners.under_way(), Some(Kind::Reindeer));
    assert!(turns.waits(Act::Penguins) && turns.waits(Act::Chase));
    // More penguins while those wait: dropped, the first wait as they did.
    assert!(runners.book(start, Kind::Penguins, 7, &BAND, &mut turns));
    assert_eq!(runners.booked.len(), 2);
    assert_eq!(
        runners.booked[1],
        Booked {
            kind: Kind::Penguins,
            seed: 1
        }
    );
    // A quarter of a second at a time: one at a time, the penguins before
    // the chase (of two that fell due together, the first in the queue's
    // order of kinds), and each half a minute to a minute after the one
    // before has gone.
    let mut came = vec![(Kind::Reindeer, 0.0)];
    let mut ended = None;
    let mut tick = 0.0;
    while tick < 200.0 {
        tick += 0.25;
        let now = after(tick);
        let was = runners.under_way();
        turns.tend(now, &facts(&runners));
        runners.tend_in_turn(now, None, None, &stage(Some(BAND)), &mut turns);
        turns.settle(now, &facts(&runners));
        match (was, runners.under_way()) {
            (Some(_), None) => ended = Some(tick),
            (None, Some(kind)) => {
                let pause = tick - ended.unwrap();
                assert!((29.5..=60.5).contains(&pause), "{kind:?}: {pause}");
                came.push((kind, tick));
            }
            (before, after) => assert_eq!(before, after),
        }
    }
    let kinds: Vec<Kind> = came.iter().map(|(kind, _)| *kind).collect();
    assert_eq!(kinds, [Kind::Reindeer, Kind::Penguins, Kind::Chase]);
    assert!(runners.booked.is_empty() && !runners.busy());
}

#[test]
fn a_visit_that_waited_ten_minutes_is_dropped_and_one_with_no_room_holds_nothing_up() {
    let start = Instant::now();
    let after = |secs: f64| start + Duration::from_secs_f64(secs);
    let mut runners = Runners::new(SEED, false);
    let mut turns = Turns::default();
    // Something is on, minute after minute: a test's steps set out a bird
    // and the elf by turns, each as the other ends.
    let on = |act: Act| {
        let mut facts = Facts::default();
        facts.on[act.index()] = true;
        facts
    };
    let busy = on(Act::Elf);
    turns.tend(start, &on(Act::Bird));
    assert!(runners.book(start, Kind::Reindeer, 1, &BAND, &mut turns));
    let mut tick = 0.0;
    while tick < turns::WAITS + 5.0 {
        tick += 1.0;
        let on = if (tick / 5.0) as i64 % 2 == 0 {
            on(Act::Bird)
        } else {
            on(Act::Elf)
        };
        if tick < turns::WAITS {
            assert!(turns.waits(Act::Reindeer), "{tick}");
        }
        turns.tend(after(tick), &on);
        runners.tend_in_turn(after(tick), None, None, &stage(Some(BAND)), &mut turns);
        turns.settle(after(tick), &on);
        assert!(!runners.busy(), "{tick}");
    }
    assert!(runners.booked.is_empty() && !turns.waits(Act::Reindeer));
    // One let go into a window with no room under its sessions' windows
    // does not come, and the queue is free again at once: no pause for
    // what never set out.
    let mut turns = Turns::default();
    turns.tend(start, &busy);
    assert!(runners.book(start, Kind::Penguins, 1, &BAND, &mut turns));
    let low = Band { room: 0.0, ..BAND };
    let free = after(100.0);
    turns.tend(free, &Facts::default());
    let rested = match turns.settle(free, &Facts::default()) {
        Next::At(rested) => rested,
        next => panic!("{next:?}"),
    };
    turns.tend(rested, &Facts::default());
    runners.tend_in_turn(rested, None, None, &stage(Some(low)), &mut turns);
    assert!(!runners.busy() && runners.booked.is_empty());
    assert_eq!(turns.settle(rested, &facts(&runners)), Next::Nothing);
    assert!(runners.book(rested, Kind::Reindeer, 1, &BAND, &mut turns));
    assert_eq!(runners.under_way(), Some(Kind::Reindeer));
}

#[test]
fn a_moment_that_was_missed_is_not_made_up_and_the_next_is_not_missed_for_it() {
    let now = Instant::now();
    let (hour, at) = an_hour_with(Kind::Penguins);
    let after = visits(hour)
        .into_iter()
        .map(|(at, _)| at)
        .find(|moment| *moment > at)
        .unwrap_or_else(|| visits(hour + 3600)[0].0 + 3600.0);
    // The window was not seen at its moment: nothing asked for then, and
    // seen again later, the next.
    let mut runners = Runners::new(SEED, true);
    let unseen = Some(Grounded::Unseen);
    let (next, _) = runners.tend(now, wall(hour, at), unseen, &stage(None));
    assert_eq!(next, Next::Nothing);
    let (next, _) = runners.tend(now, wall(hour, at + 5.0), None, &stage(Some(BAND)));
    assert_eq!(
        next,
        Next::At(now + Duration::from_secs_f64(after - at - 5.0))
    );
    // One that waited for its turn when the window was covered is missed
    // too: seen again, nothing waits.
    let mut runners = Runners::new(SEED, true);
    let mut turns = Turns::default();
    let mut busy = Facts::default();
    busy.on[Act::Plow.index()] = true;
    turns.tend(now, &busy);
    runners.tend_in_turn(now, wall(hour, at), None, &stage(Some(BAND)), &mut turns);
    assert!(turns.waits(Act::Penguins) && runners.booked.len() == 1);
    runners.tend_in_turn(now, wall(hour, at + 1.0), unseen, &stage(None), &mut turns);
    assert!(!turns.waits(Act::Penguins) && runners.booked.is_empty());
    // No room for them at their moment: missed too.
    let mut runners = Runners::new(SEED, true);
    let low = Band { room: 0.0, ..BAND };
    runners.tend(now, wall(hour, at), None, &stage(Some(low)));
    assert!(!runners.busy());
    runners.tend(now, wall(hour, at + 1.0), None, &stage(Some(BAND)));
    assert!(!runners.busy());
    // A little late (the app was busy), it still sets out.
    let mut runners = Runners::new(SEED, true);
    let (next, _) = runners.tend(now, wall(hour, at + 1.5), None, &stage(Some(BAND)));
    assert!(moving(next, now), "{next:?}");
    // Later than that, it is missed.
    let mut runners = Runners::new(SEED, true);
    runners.tend(now, wall(hour, at + 2.5), None, &stage(Some(BAND)));
    assert!(!runners.busy());
}

#[test]
fn a_chase_due_while_the_dog_sleeps_is_missed_and_not_made_up() {
    let now = Instant::now();
    let (hour, at) = an_hour_with(Kind::Chase);
    let mut runners = Runners::new(SEED, true);
    let asleep = Stage {
        dog_free: false,
        ..stage(Some(BAND))
    };
    let mut turns = Turns::default();
    for tenth in 0..20 {
        let into = at + f64::from(tenth) / 10.0;
        let (_, cues) = runners.tend_in_turn(now, wall(hour, into), None, &asleep, &mut turns);
        assert!(cues.is_empty() && !runners.busy() && !runners.dog_out());
        assert!(!turns.waits(Act::Chase));
    }
    // Awake a moment later: too late.
    runners.tend(now, wall(hour, at + 2.5), None, &stage(Some(BAND)));
    assert!(!runners.busy() && !runners.dog_out());
    // One that waited for its turn while he was awake, and is let go when
    // he has fallen asleep, does not come either.
    let mut runners = Runners::new(SEED, false);
    let mut turns = Turns::default();
    let mut busy = Facts::default();
    busy.on[Act::Bird.index()] = true;
    turns.tend(now, &busy);
    assert!(runners.book(now, Kind::Chase, 1, &BAND, &mut turns));
    let later = now + Duration::from_secs(120);
    turns.tend(later, &Facts::default());
    turns.settle(later, &Facts::default());
    let later = later + Duration::from_secs(61);
    turns.tend(later, &Facts::default());
    let (_, cues) = runners.tend_in_turn(later, None, None, &asleep, &mut turns);
    assert!(cues.is_empty() && !runners.busy() && !runners.dog_out());
    assert_eq!(turns.settle(later, &facts(&runners)), Next::Nothing);
    // The others come whether he sleeps or not.
    let (hour, at) = an_hour_with(Kind::Reindeer);
    let mut runners = Runners::new(SEED, true);
    runners.tend(now, wall(hour, at), None, &asleep);
    assert!(runners.busy());
}

#[test]
fn a_long_stretch_of_the_clock_has_every_visit_of_its_schedule_and_no_other() {
    // Three days of the clock, looked at every half second as a window
    // does that is drawn now and then; each visit gone through to its
    // end, and the queue told of it as the window tells it.
    let start = Instant::now();
    let mut runners = Runners::new(SEED, true);
    let mut turns = Turns::default();
    let mut seen = [0usize; 6];
    let hours = 72;
    let mut tick = 0.0;
    let mut ended = None;
    let mut waited = 0;
    while tick < f64::from(hours) * 3600.0 {
        let (hour, into) = (HOUR + (tick / 3600.0).floor() as i64 * 3600, tick % 3600.0);
        let now = start + Duration::from_secs_f64(tick);
        let was = runners.busy();
        turns.tend(now, &facts(&runners));
        runners.tend_in_turn(now, wall(hour, into), None, &stage(Some(BAND)), &mut turns);
        turns.settle(now, &facts(&runners));
        waited += usize::from(!runners.booked.is_empty());
        if runners.busy() && !was {
            let kind = runners.look(now).unwrap().kind;
            seen[Kind::ALL.iter().position(|k| *k == kind).unwrap()] += 1;
            // Never two together, and never one hard on another: half a
            // minute at the least since the last was gone.
            if let Some(ended) = ended {
                assert!(tick - ended >= turns::PAUSE.0 - 0.5, "{ended} {tick}");
            }
        }
        if was && !runners.busy() {
            ended = Some(tick);
        }
        tick += 0.5;
    }
    // Every one the schedule has, and so about a reindeer every forty
    // minutes (a hundred and eight in three days), penguins every
    // fifty-two and a half (eighty-two), and a chase every other hour:
    // those that fell due while another crossed came after it.
    let scheduled = season(i64::from(hours));
    let of = |kind: Kind| scheduled.iter().filter(|(_, k)| *k == kind).count();
    assert_eq!(seen, Kind::ALL.map(of), "{seen:?}");
    assert!(
        (104..=112).contains(&seen[0]) && (80..=85).contains(&seen[1]),
        "{seen:?}"
    );
    assert!((25..=47).contains(&seen[2]), "{seen:?}");
    assert!(waited > 0, "none ever had to wait");
}

#[test]
fn nothing_comes_out_of_season_or_with_the_snow_off_or_in_a_window_not_seen() {
    let now = Instant::now();
    for grounded in [Grounded::Season, Grounded::Off, Grounded::Unseen] {
        let mut runners = Runners::new(SEED, true);
        for sec in 0..24 * 3600 {
            let wall = wall(HOUR + sec / 3600 * 3600, (sec % 3600) as f64);
            let (next, cues) = runners.tend(now, wall, Some(grounded), &stage(None));
            assert_eq!(next, Next::Nothing);
            assert!(cues.is_empty() && !runners.busy());
        }
        // One under way is over at once (and the dog back at once too).
        runners.start(now, Kind::Chase, 1, &BAND, None);
        let (next, cues) = runners.tend(now, wall(HOUR, 10.0), Some(grounded), &stage(None));
        assert_eq!(next, Next::Nothing);
        assert_eq!(cues, [Cue::Home]);
        assert!(!runners.busy() && runners.look(now).is_none() && !runners.dog_out());
        assert_eq!(
            runners.describe(now, wall(HOUR, 10.0), Some(grounded), 2.0, None),
            format!("runner: none: {}", grounded.why())
        );
    }
    // Offscreen none come by the clock, only those asked for.
    let mut runners = Runners::new(SEED, false);
    for hours in 0..48 {
        let hour = HOUR + hours * 3600;
        for (at, _) in visits(hour) {
            let (next, _) = runners.tend(now, wall(hour, at), None, &stage(Some(BAND)));
            assert_eq!(next, Next::Nothing);
            assert!(!runners.busy());
        }
    }
}

#[test]
fn a_visit_is_over_once_the_window_is_not_seen_and_never_carries_on_from_half_way() {
    let start = Instant::now();
    let (hour, at) = an_hour_with(Kind::Reindeer);
    let band = stage(Some(BAND));
    let going = |runners: &mut Runners| {
        let (next, _) = runners.tend(start, wall(hour, at), None, &band);
        assert!(moving(next, start));
        let half = start + secs(0.5);
        let (next, _) = runners.tend(half, wall(hour, at + 0.5), None, &band);
        assert!(moving(next, half));
    };
    // Covered a second in: over, and not there when it is uncovered.
    let mut runners = Runners::new(SEED, true);
    going(&mut runners);
    let then = start + secs(1.0);
    let unseen = Some(Grounded::Unseen);
    runners.tend(then, wall(hour, at + 1.0), unseen, &stage(None));
    assert!(!runners.busy());
    runners.tend(then, wall(hour, at + 1.2), None, &band);
    assert!(!runners.busy());
    // The Mac sleeps in the middle of it: three hours later, gone.
    let mut runners = Runners::new(SEED, true);
    going(&mut runners);
    let woken = start + secs(0.6);
    runners.tend(woken, wall(hour + 3 * 3600, at + 0.6), None, &band);
    assert!(!runners.busy());
    // The app stands still for more than a second: over as well.
    let mut runners = Runners::new(SEED, true);
    going(&mut runners);
    runners.tend(start + secs(2.0), wall(hour, at + 2.0), None, &band);
    assert!(!runners.busy());
    // The window is made another size: over.
    let mut runners = Runners::new(SEED, true);
    going(&mut runners);
    let other = Band {
        viewport: (2000, 1600),
        ..BAND
    };
    let other = stage(Some(other));
    runners.tend(start + secs(0.9), wall(hour, at + 0.9), None, &other);
    assert!(!runners.busy());
    // Whatever else is on meanwhile (they take turns, so only a test's
    // step brings that about), it carries on.
    let mut runners = Runners::new(SEED, true);
    going(&mut runners);
    let mut turns = Turns::default();
    let mut sleigh = Facts::default();
    sleigh.on[Act::Sleigh.index()] = true;
    turns.tend(start, &sleigh);
    let later = start + secs(0.9);
    runners.tend_in_turn(later, wall(hour, at + 0.9), None, &band, &mut turns);
    assert!(runners.busy());
    // One kept for a picture stays, but not in a window that cannot show
    // it.
    let mut runners = Runners::new(SEED, false);
    assert!(runners.start(start, Kind::Penguins, 4, &BAND, Some(0.4)));
    let (next, _) = runners.tend(start + secs(60.0), None, None, &band);
    assert_eq!(next, Next::Nothing);
    assert!(runners.look(start + secs(60.0)).is_some());
    runners.tend(start + secs(61.0), None, unseen, &stage(None));
    assert!(runners.look(start + secs(61.0)).is_none());
}

#[test]
fn a_standing_figure_is_not_thought_to_have_stalled_when_its_wake_up_comes_late() {
    // Woken up to half a second later than it asked (the app was busy)
    // all through, every visit is seen through to its end.
    for kind in Kind::ALL {
        for late in [0.0, 0.3, 0.6, 0.9] {
            let start = Instant::now();
            let mut runners = Runners::new(SEED, false);
            assert!(runners.start(start, kind, 1, &BAND, None));
            let lasts = runners.visit.as_ref().unwrap().plan.lasts();
            let mut now = start;
            while runners.busy() {
                let (next, _) = runners.tend(now, None, None, &stage(Some(BAND)));
                let Next::At(at) = next else {
                    break;
                };
                now = at + secs(late);
            }
            let since = (now - start).as_secs_f32();
            assert!(
                since >= lasts,
                "{kind:?} {late}: over at {since} of {lasts}"
            );
        }
    }
    // Later than that, it is over.
    let start = Instant::now();
    let mut runners = Runners::new(SEED, false);
    runners.start(start, Kind::Reindeer, 1, &BAND, None);
    let (Next::At(at), _) = runners.tend(start, None, None, &stage(Some(BAND))) else {
        panic!()
    };
    runners.tend(at + secs(1.1), None, None, &stage(Some(BAND)));
    assert!(!runners.busy());
}

#[test]
fn a_visit_asks_for_a_frame_only_when_something_in_it_looks_different() {
    for kind in Kind::ALL {
        let start = Instant::now();
        let mut runners = Runners::new(SEED, false);
        assert!(runners.start(start, kind, 1, &BAND, None));
        let lasts = runners.visit.as_ref().unwrap().plan.lasts();
        let mut now = start;
        let mut frames = 0;
        loop {
            let (next, _) = runners.tend(now, None, None, &stage(Some(BAND)));
            let Next::At(at) = next else {
                break;
            };
            assert!(at > now && at <= now + secs(STILL + 0.01), "{now:?} {at:?}");
            // Nothing changes before it.
            let before = at - Duration::from_millis(1);
            if before > now + secs(FRAME) && runners.look(before).is_some() {
                assert_eq!(runners.look(before), runners.look(now));
            }
            frames += 1;
            now = at;
        }
        assert!((now - start).as_secs_f32() >= lasts);
        // Never more than sixty frames a second, and fewer while it stands.
        let rate = frames as f32 / lasts;
        assert!(rate <= 61.0, "{kind:?}: {rate}");
        assert!(!runners.busy());
        let (next, _) = runners.tend(now, None, None, &stage(Some(BAND)));
        assert_eq!(next, Next::Nothing);
    }
}

#[test]
fn every_figure_comes_in_out_of_sight_and_goes_out_out_of_sight() {
    for band in [
        BAND,
        Band {
            viewport: (1300, 800),
            room: 36.0,
            scale: 1.0,
            tag: Some((217.0, 308.0)),
            snowman: None,
            button: None,
            presents: [None; PRESENTS],
            snow: BAND.snow,
        },
        Band {
            viewport: (1600, 1000),
            room: 80.0,
            scale: 2.0,
            tag: None,
            snowman: None,
            button: None,
            presents: [None; PRESENTS],
            snow: BAND.snow,
        },
    ] {
        for kind in Kind::ALL {
            for seed in 0..40 {
                let plan = Plan::new(kind, seed, &band).unwrap();
                let p = plan.pixel as f32;
                let width = band.viewport.0 as f32;
                let mut seen = Vec::new();
                for (since, figures) in crossing(&plan) {
                    for figure in figures {
                        let wide = figure.shape.size().0 as f32 * p;
                        // Never wholly out of sight while it is shown.
                        assert!(
                            figure.x + wide >= 0.0 && figure.x <= width,
                            "{kind:?} {since}"
                        );
                        if figure.shape.afoot() {
                            seen.push((since, figure.x));
                        }
                    }
                }
                // It came in at one edge and went out at the other.
                let (first, last) = (seen.first().unwrap().1, seen.last().unwrap().1);
                if plan.rightward {
                    assert!(
                        first < 0.0 && last + 10.0 * p > width,
                        "{kind:?} {first} {last}"
                    );
                } else {
                    assert!(
                        first > width - 10.0 * p && last < 0.0,
                        "{kind:?} {first} {last}"
                    );
                }
                // Nothing at the very start but what is coming in, and
                // nothing at the end.
                assert!(plan.figures(plan.lasts() + 0.001).is_empty(), "{kind:?}");
            }
        }
    }
    // Which way they go is the seed's: both ways, about as often.
    let rightward = (0..200)
        .filter(|seed| Plan::new(Kind::Penguins, *seed, &BAND).unwrap().rightward)
        .count();
    assert!((70..=130).contains(&rightward), "{rightward}");
}

#[test]
fn however_wide_the_window_no_visit_is_longer_than_its_kind_allows() {
    for points in (200..=3000).step_by(50) {
        for scale in [1.0, 2.0] {
            let band = Band {
                viewport: ((points as f32 * scale) as u32, (600.0 * scale) as u32),
                room: 40.0 * scale,
                scale,
                tag: Some((0.3 * points as f32 * scale, 0.45 * points as f32 * scale)),
                snowman: None,
                button: None,
                presents: [None; PRESENTS],
                snow: BAND.snow,
            };
            for seed in 0..30 {
                for (kind, most) in [
                    (Kind::Reindeer, REINDEER_FOR),
                    (Kind::Penguins, PENGUINS_FOR),
                    (Kind::Chase, CHASE_FOR),
                    (Kind::Carols, CAROLS_FOR),
                ] {
                    let lasts = Plan::new(kind, seed, &band).unwrap().lasts();
                    assert!(lasts <= most + 0.001, "{kind:?} {points} {lasts}");
                    assert!(f64::from(lasts) <= kind.longest() + 0.001);
                }
            }
        }
    }
    // In an ordinary window they go no faster than they ever did.
    let plan = Plan::new(Kind::Reindeer, 1, &BAND).unwrap();
    assert_eq!(plan.speed, TROT * 2.0);
    let wide = Band {
        viewport: (6000, 1600),
        ..BAND
    };
    let plan = Plan::new(Kind::Reindeer, 1, &wide).unwrap();
    assert!(plan.speed > TROT * 2.0);
    assert!(
        (plan.lasts() - REINDEER_FOR).abs() < 0.01,
        "{}",
        plan.lasts()
    );
}

#[test]
fn the_reindeer_stops_in_the_first_half_clear_of_the_tag_and_looks_up_at_the_pet() {
    for seed in 0..300 {
        let plan = Plan::new(Kind::Reindeer, seed, &BAND).unwrap();
        let p = plan.pixel as f32;
        let wide = art::REINDEER.width as f32 * p;
        let (from, to) = BAND.tag.unwrap();
        let mut still = Vec::new();
        let mut looked = false;
        let mut gone = [false; STAND];
        let mut breaths = 0;
        let mut breathed = false;
        for (_, figures) in crossing(&plan) {
            let Some(figure) = figures.first() else {
                continue;
            };
            // It breathes out twice, while it looks up, and its breath is
            // clear of the tag too.
            let breath = figures.iter().find(|f| f.shape == Shape::Breath);
            breaths += usize::from(breath.is_some() && !breathed);
            breathed = breath.is_some();
            if let Some(breath) = breath {
                let reach = art::BREATH.width as f32 * p;
                assert!([LOOK, FLICK, BLINK].contains(&figure.frame));
                assert!(breath.x + reach <= from || breath.x >= to, "{breath:?}");
            }
            if figure.moving {
                gone[figure.frame] = true;
                continue;
            }
            still.push(figure.x);
            // Stopped: wholly in the window, clear of the tag, and in the
            // first half of its way (from the side it came in at).
            assert!(figure.x >= 0.0 && figure.x + wide <= 2600.0);
            assert!(
                figure.x + wide <= from || figure.x >= to,
                "{seed}: {figure:?}"
            );
            let middle = figure.x + wide / 2.0;
            let share = if plan.rightward {
                middle / 2600.0
            } else {
                1.0 - middle / 2600.0
            };
            assert!(share > 0.05 && share < 0.55, "{seed}: {share}");
            // While it looks up, it faces the pet, on the left.
            if [LOOK, FLICK, BLINK].contains(&figure.frame) {
                assert!(figure.mirrored);
                looked = true;
            }
        }
        assert!(looked, "{seed}");
        assert_eq!(breaths, 2, "{seed}");
        // It goes through all the frames of its trot and of its gallop.
        assert_eq!(gone, [true; STAND], "{seed}");
        // It stands in one place all the while it is stopped: about three
        // seconds.
        assert!(still.windows(2).all(|pair| pair[0] == pair[1]));
        assert!((330..=345).contains(&still.len()), "{}", still.len());
        // And the pet is cued when it starts to look.
        let cues = plan.cues();
        assert_eq!(cues.len(), 1);
        assert_eq!(plan.figures(cues[0].0 + 0.01)[0].frame, LOOK);
    }
    // In a window with no room anywhere clear of the tag, it trots
    // through without stopping.
    let narrow = Band {
        viewport: (300, 800),
        room: 72.0,
        scale: 2.0,
        tag: Some((40.0, 260.0)),
        snowman: None,
        button: None,
        presents: [None; PRESENTS],
        snow: BAND.snow,
    };
    let plan = Plan::new(Kind::Reindeer, 1, &narrow).unwrap();
    assert!(crossing(&plan).all(|(_, figures)| figures.iter().all(|f| f.moving)));
    assert!(plan.cues().is_empty());
}

#[test]
fn a_figure_stopped_where_the_tag_moves_to_goes_on_at_once() {
    let start = Instant::now();
    for kind in [Kind::Reindeer, Kind::Penguins, Kind::Carols, Kind::Fox] {
        // A seed with a stop.
        let (seed, plan) = (0..)
            .map(|seed| (seed, Plan::new(kind, seed, &BAND).unwrap()))
            .find(|(_, plan)| {
                crossing(plan).any(|(_, figures)| figures.iter().any(Figure::stopped))
            })
            .unwrap();
        let (since, stopped) = crossing(&plan)
            .find_map(|(since, figures)| Some((since, *figures.iter().find(|f| f.stopped())?)))
            .unwrap();
        let mut runners = Runners::new(SEED, false);
        runners.start(start, kind, seed, &BAND, None);
        let mut now = start;
        while now < start + secs(since + 0.2) {
            let (Next::At(at), _) = runners.tend(now, None, None, &stage(Some(BAND))) else {
                panic!()
            };
            now = at;
        }
        assert!(
            runners
                .look(now)
                .unwrap()
                .figures
                .iter()
                .any(Figure::stopped)
        );
        // The tag is now where it stands.
        let p = plan.pixel as f32;
        let moved = Band {
            tag: Some((stopped.x + 2.0 * p, stopped.x + 20.0 * p)),
            snowman: None,
            button: None,
            ..BAND
        };
        let (next, _) = runners.tend(now, None, None, &stage(Some(moved)));
        assert!(moving(next, now), "{kind:?} {next:?}");
        let later = now + secs(0.3);
        let look = runners.look(later).unwrap();
        assert!(look.figures.iter().all(|f| !f.stopped()), "{kind:?}");
        // It is over sooner than it would have been, and never stops again.
        let plan = &runners.visit.as_ref().unwrap().plan;
        assert!(plan.lasts() < Plan::new(kind, seed, &BAND).unwrap().lasts());
        let gone = (now - start).as_secs_f32();
        assert!(
            crossing(plan)
                .all(|(at, figures)| at <= gone + 0.01 || figures.iter().all(|f| !f.stopped()))
        );
    }
}

#[test]
fn the_reindeer_goes_on_at_once_if_the_tag_moves_under_its_breath() {
    let start = Instant::now();
    let plan = Plan::new(Kind::Reindeer, 1, &BAND).unwrap();
    let (since, breath) = crossing(&plan)
        .find_map(|(since, figures)| {
            let breath = figures.iter().find(|f| f.shape == Shape::Breath)?;
            Some((since, *breath))
        })
        .unwrap();
    let mut runners = Runners::new(SEED, false);
    runners.start(start, Kind::Reindeer, 1, &BAND, None);
    let mut now = start;
    while now < start + secs(since + 0.2) {
        let (Next::At(at), _) = runners.tend(now, None, None, &stage(Some(BAND))) else {
            panic!()
        };
        now = at;
    }
    let figures = runners.look(now).unwrap().figures;
    assert_eq!(figures.len(), 2);
    // The tag is now under its breath, and clear of the reindeer itself.
    let p = plan.pixel as f32;
    let tag = Some((breath.x - 40.0 * p, breath.x + 2.0 * p));
    assert!(clear_of_tag(
        figures[0].x,
        art::REINDEER.width as f32 * p,
        p,
        tag
    ));
    runners.tend(now, None, None, &stage(Some(Band { tag, ..BAND })));
    let figures = runners.look(now + secs(0.05)).unwrap().figures;
    assert!(figures.iter().all(|f| !f.stopped()));
    assert_eq!(figures[0].frame, GALLOPS.first);
}

#[test]
fn the_penguins_never_overlap_and_are_gone_in_a_few_seconds_and_one_may_stand_up() {
    let mut stood = 0;
    let mut counts = [0; 4];
    for seed in 0..300 {
        let plan = Plan::new(Kind::Penguins, seed, &BAND).unwrap();
        counts[plan.sliders.len()] += 1;
        assert!(plan.lasts() < 9.5, "{seed}: {}", plan.lasts());
        // Slightly different speeds, the later never the faster.
        let speeds: Vec<f32> = plan.sliders.iter().map(|s| s.speed).collect();
        assert!(
            speeds.windows(2).all(|pair| pair[1] < pair[0]),
            "{speeds:?}"
        );
        // The first slides at 270 to 342 points a second (a tenth slower
        // than the 300 to 380 it once did), and in a window this wide no
        // faster for its width.
        let first = speeds[0] / BAND.scale;
        assert!((270.0..=342.0).contains(&first), "{first}");
        let p = plan.pixel as f32;
        let wide = art::PENGUIN.width as f32 * p;
        let mut standing = false;
        for (since, figures) in crossing(&plan) {
            let penguins: Vec<f32> = figures
                .iter()
                .filter(|figure| figure.shape == Shape::Penguin)
                .map(|figure| figure.x)
                .collect();
            for (index, a) in penguins.iter().enumerate() {
                for b in &penguins[index + 1..] {
                    assert!((a - b).abs() >= wide + p, "{seed} at {since}: {penguins:?}");
                }
            }
            let up = figures.iter().find(|figure| !figure.moving);
            if let Some(up) = up {
                standing = true;
                let (from, to) = BAND.tag.unwrap();
                assert!(up.x + wide <= from || up.x >= to, "{seed}: {up:?}");
            }
        }
        stood += usize::from(standing);
    }
    assert_eq!(counts[0] + counts[1], 0);
    assert!(counts[2] > 100 && counts[3] > 100, "{counts:?}");
    assert!((140..=220).contains(&stood), "{stood}");
    // The snow a penguin throws up stays until it has itself gone out of
    // sight, after the penguins.
    for seed in 0..40 {
        let plan = Plan::new(Kind::Penguins, seed, &BAND).unwrap();
        let last = crossing(&plan)
            .map(|(_, figures)| figures)
            .filter(|figures| !figures.is_empty())
            .last()
            .unwrap();
        assert!(last.iter().all(|f| f.shape == Shape::Spray), "{seed}");
        let p = plan.pixel as f32;
        for (since, figures) in crossing(&plan) {
            for figure in figures.iter().filter(|f| f.shape == Shape::Spray) {
                let wide = art::SPRAY.width as f32 * p;
                assert!(
                    figure.x + wide >= 0.0 && figure.x <= 2600.0,
                    "{seed} {since}"
                );
            }
        }
    }
}

#[test]
fn no_two_figures_of_a_frame_are_told_apart_by_less_than_their_number() {
    // A picture's tile is drawn in one place a frame, and the window keeps
    // one for each shape, number, pose and facing: two figures alike in
    // all four would be one picture, and only one of them seen (two
    // penguins in the same pose were, when the number was left out).
    let mut alike = 0;
    for kind in Kind::ALL {
        for seed in 0..100 {
            let plan = Plan::new(kind, seed, &BAND).unwrap();
            for (since, figures) in crossing(&plan) {
                for (index, a) in figures.iter().enumerate() {
                    for b in &figures[index + 1..] {
                        let pose = |f: &Figure| (f.shape, f.frame, f.mirrored);
                        assert!(
                            (pose(a), a.id) != (pose(b), b.id),
                            "{kind:?} {seed} at {since}: {a:?} {b:?}"
                        );
                        alike += usize::from(pose(a) == pose(b));
                    }
                }
            }
        }
    }
    // (And it does happen that two are in the same pose.)
    assert!(alike > 1000, "{alike}");
}

#[test]
fn the_dog_never_catches_the_gingerbread_man_and_is_out_until_both_are_gone() {
    for seed in 0..100 {
        let plan = Plan::new(Kind::Chase, seed, &BAND).unwrap();
        let p = plan.pixel as f32;
        for (since, figures) in crossing(&plan) {
            let dog = figures.iter().find(|f| f.shape == Shape::Dog);
            let man = figures.iter().find(|f| f.shape == Shape::Gingerbread);
            if let Some((dog, man)) = dog.zip(man) {
                // The dog's nose is always behind the man's back.
                let gap = if plan.rightward {
                    man.x - (dog.x + art::DOG.width as f32 * p)
                } else {
                    dog.x - (man.x + art::GINGERBREAD.width as f32 * p)
                };
                assert!(gap >= 5.0 * p, "{seed} at {since}: {gap}");
                assert_eq!(dog.mirrored, man.mirrored);
            }
            // Before they come in and after they have gone, nothing.
            if since < AWAY || since > plan.lasts() - BACK {
                assert!(figures.is_empty(), "{since}");
            }
        }
        let cues = plan.cues();
        assert_eq!(cues[0], (0.0, Cue::Off));
        assert_eq!(cues[1].1, Cue::Chase);
    }
    // The dog is out from the start of the visit to its end, and back
    // when it is over.
    let start = Instant::now();
    let mut runners = Runners::new(SEED, false);
    runners.start(start, Kind::Chase, 3, &BAND, None);
    let lasts = runners.visit.as_ref().unwrap().plan.lasts();
    let (_, cues) = runners.tend(start, None, None, &stage(Some(BAND)));
    assert_eq!(cues, [Cue::Off]);
    assert!(runners.dog_out());
    let mut now = start;
    let mut all = Vec::new();
    while runners.busy() {
        now += Duration::from_millis(16);
        let (_, cues) = runners.tend(now, None, None, &stage(Some(BAND)));
        all.extend(cues);
    }
    assert_eq!(all, [Cue::Chase, Cue::Back]);
    assert!(!runners.dog_out());
    assert!((now - start).as_secs_f32() >= lasts);
}

#[test]
fn a_chase_cut_short_has_the_dog_back_a_moment_later_and_never_at_once() {
    for cut in ["off", "resize", "stall"] {
        let start = Instant::now();
        let mut runners = Runners::new(SEED, false);
        runners.start(start, Kind::Chase, 3, &BAND, None);
        runners.tend(start, None, None, &stage(Some(BAND)));
        let now = start + secs(2.0);
        runners.tend(start + secs(1.5), None, None, &stage(Some(BAND)));
        let (next, cues) = match cut {
            "off" => {
                runners.off(now);
                runners.tend(now, None, None, &stage(Some(BAND)))
            }
            "resize" => {
                let other = Band {
                    viewport: (2000, 1600),
                    ..BAND
                };
                runners.tend(now, None, None, &stage(Some(other)))
            }
            _ => runners.tend(now + secs(3.0), None, None, &stage(Some(BAND))),
        };
        let now = if cut == "stall" { now + secs(3.0) } else { now };
        // Nothing crosses any more, but his place is still empty.
        assert!(!runners.busy() && runners.look(now).is_none(), "{cut}");
        assert!(runners.dog_out(), "{cut}");
        assert!(cues.is_empty(), "{cut}: {cues:?}");
        let back = now + secs(RETURN);
        assert_eq!(next, Next::At(back), "{cut}");
        assert!(runners.wanted(None, None));
        // Then he is back, once.
        let (next, cues) = runners.tend(back, None, None, &stage(Some(BAND)));
        assert_eq!(cues, [Cue::Home], "{cut}");
        assert_eq!(next, Next::Nothing);
        assert!(!runners.dog_out());
        let (_, cues) = runners.tend(back + secs(1.0), None, None, &stage(Some(BAND)));
        assert!(cues.is_empty());
    }
}

/// Common windows, at one and two pixels to a point, and how high the
/// strip under the sessions' windows is in each, in points (as the app
/// lays them out: the `runner:` line of a dump says).
const WINDOWS: [((u32, u32), f32, f32); 14] = [
    ((1300, 800), 1.0, 37.0),
    ((1440, 900), 1.0, 34.0),
    ((1600, 1000), 1.0, 32.0),
    ((1728, 1000), 1.0, 32.0),
    ((1920, 1080), 1.0, 34.0),
    ((2560, 1440), 1.0, 34.0),
    ((800, 500), 1.0, 37.0),
    ((1300, 800), 2.0, 36.5),
    ((1440, 900), 2.0, 34.0),
    ((1600, 1000), 2.0, 31.5),
    ((1728, 1000), 2.0, 31.5),
    ((1920, 1080), 2.0, 34.0),
    ((2560, 1440), 2.0, 34.0),
    ((800, 500), 2.0, 36.5),
];

#[test]
fn every_kind_comes_to_every_window_at_the_pets_size_however_deep_the_snow() {
    for ((width, height), scale, strip) in WINDOWS {
        let band = Band {
            viewport: (
                (width as f32 * scale) as u32,
                (height as f32 * scale) as u32,
            ),
            room: strip * scale,
            scale,
            tag: Some((0.25 * width as f32 * scale, 0.32 * width as f32 * scale)),
            snowman: None,
            button: None,
            presents: [None; PRESENTS],
            snow: BAND.snow,
        };
        // Two points to each of their pixels, as the pet's, and never
        // anything smaller.
        let pixel = (2.0 * scale) as u32;
        assert_eq!(band.pixel(), Some(pixel));
        for kind in Kind::ALL {
            for seed in 0..10 {
                let plan = Plan::new(kind, seed, &band).unwrap();
                assert_eq!(plan.pixel, pixel, "{width}x{height}@{scale} {kind:?}");
            }
            // Standing on the bottom edge, it reaches up over the windows
            // by so much: two and a half points at the most, in these; the
            // reindeer, with its antlers, by its height (44 points) less
            // the strip, twelve and a half at the most, and the carol
            // singers' lantern, which is as high, by as much.
            let high = kind.tallest();
            let tall = [Kind::Reindeer, Kind::Carols, Kind::Snowball].contains(&kind);
            let over = (high as f32 * pixel as f32 - band.room).max(0.0) / scale;
            let most_over = if tall { 12.5 } else { 2.5 };
            assert!(
                over <= most_over,
                "{width}x{height}@{scale} {kind:?}: {over}"
            );
            // On snow of any depth: on it, but over the windows by no more
            // than a third of its height (of the dog's, for the taller
            // reindeer), or what it reaches on the edge.
            let most = highest(band.room, high, pixel);
            let reaches = REACH * (high as f32).min(REACH_UP_TO);
            for bank in 0..40 {
                let lift = Glide::new(bank as f32, most, 0.0).lift;
                assert!(lift <= bank as f32);
                let reach = (lift + high as f32) * pixel as f32 - band.room;
                let allowed = (reaches * pixel as f32).max(over * scale);
                assert!(reach <= allowed + 0.01, "{width}x{height}@{scale} {bank}");
            }
            // In a shallow bank, on top of it; the reindeer only as high
            // as that lets it, and otherwise in the snow, on the bottom
            // edge (and the singers, all three, as the one with the
            // lantern).
            if kind == Kind::Snowball {
                // (It rolls on the bottom edge whatever lies.)
            } else if tall {
                assert!(most <= 2.0, "{width}x{height}@{scale}: {most}");
            } else {
                assert!(most >= 3.0, "{width}x{height}@{scale} {kind:?}: {most}");
            }
        }
    }
    // The others are no taller than the height up to which a taller
    // figure reaches further: for them the rule is a third of their
    // height, as it was.
    for shape in [Shape::Penguin, Shape::Gingerbread, Shape::Dog] {
        assert!(shape.size().1 as f32 <= REACH_UP_TO, "{shape:?}");
    }
    assert!(art::REINDEER.height as f32 > REACH_UP_TO);
    // The three singers stand as high as one another: each is taken to
    // be as tall as the one with the lantern, who is as tall as the
    // reindeer.
    for shape in [Shape::Bearer, Shape::Singer, Shape::Child] {
        assert_eq!(shape.stands_as(), art::REINDEER.height, "{shape:?}");
        assert!(shape.size().1 <= shape.stands_as());
    }
    for shape in Shape::ALL {
        let singer = [Shape::Bearer, Shape::Singer, Shape::Child].contains(&shape);
        assert!(singer || shape.stands_as() == shape.size().1, "{shape:?}");
    }
    // The reindeer stands at most a pixel above the bottom edge of a
    // window of 1300 by 800 at two pixels to a point, two at one, and on
    // the edge of one of 1728 by 1000. (By a third of its own height it
    // would stand two higher, and reach into the last row of text.)
    for (room, pixel, most) in [
        (73.0, 4, 1.0),
        (37.0, 2, 2.0),
        (63.0, 4, 0.0),
        (32.0, 2, 0.0),
    ] {
        assert_eq!(highest(room, art::REINDEER.height, pixel), most, "{room}");
    }
    // Only where there is no strip at all, or no window, none comes.
    assert_eq!(Band { room: 0.0, ..BAND }.pixel(), None);
    assert_eq!(
        Band {
            viewport: (0, 0),
            ..BAND
        }
        .pixel(),
        None
    );
    assert_eq!(Band { room: 1.0, ..BAND }.pixel(), Some(4));
    // As high as a figure may stand: a third of it over the band, in its
    // pixels.
    assert_eq!(highest(72.0, 17, 4), 6.0);
    assert_eq!(highest(10.0, 17, 4), 0.0);
    assert_eq!(highest(63.0, 17, 4), 4.0);
}

#[test]
fn a_figure_follows_the_snow_a_pixel_at_a_time_and_not_on_every_lump() {
    // Snow lying in lumps: each column up to two higher or lower than the
    // next, and the whole up and down by four every 250 columns or
    // so; averaged under a figure twenty-five columns wide, as the window
    // has it.
    let column = |x: i64| {
        let wave = 2.0 * (x as f64 / 40.0).sin();
        (3.0 + wave + 4.0 * chance(3, x, 0) - 2.0).round().max(0.0)
    };
    let snow = |x: f32| {
        let from = x.floor() as i64;
        (from..from + 25).map(column).sum::<f64>() as f32 / 25.0
    };
    for most in [2.0, 7.0, 100.0] {
        let mut glide = Glide::new(snow(0.0), most, 0.0);
        let mut changes = 0;
        let mut last = glide.lift;
        let mut since = 0.0;
        for step in 0..=6500 {
            let x = step as f32 / 10.0;
            glide = glide.on(snow(x), most, x, Shape::Reindeer);
            assert!(glide.lift >= 0.0 && glide.lift <= most);
            assert_eq!(glide.lift.fract(), 0.0);
            if glide.lift != last {
                // A pixel at a time, and not again for a while.
                assert_eq!((glide.lift - last).abs(), 1.0, "{x}");
                assert!(x - since >= GLIDES, "{x} {since}");
                changes += 1;
                since = x;
                last = glide.lift;
            }
            // Never far from the snow under it (where it may stand on it).
            if snow(x) <= most {
                assert!(
                    (glide.lift - snow(x)).abs() <= 1.5,
                    "{x}: {} {}",
                    glide.lift,
                    snow(x)
                );
            }
        }
        // Across 650 of its pixels with the snow up and down by four
        // about two and a half times, a few dozen at the most.
        assert!(changes <= 40, "{most}: {changes}");
        if most >= 7.0 {
            assert!(changes >= 8, "{most}: {changes}");
        }
    }
    // A penguin on a lumpy bank after a storm (about five high, a pixel
    // or two up or down from column to column, averaged under it) keeps
    // its height all the way across, or nearly.
    let bank = |x: f32| {
        let from = x.floor() as i64;
        let column = |x: i64| (5.0 + 3.0 * chance(5, x, 0) - 1.5).round();
        (from..from + 17).map(column).sum::<f64>() as f32 / 17.0
    };
    for seed in 0..20 {
        let shift = seed as f32 * 97.0;
        let mut glide = Glide::new(bank(shift), 100.0, 0.0);
        let mut changes = 0;
        for step in 0..=9000 {
            let x = step as f32 / 10.0;
            let next = glide.on(bank(x + shift), 100.0, x, Shape::Penguin);
            changes += usize::from(next.lift != glide.lift);
            glide = next;
        }
        assert!(changes <= 3, "{seed}: {changes}");
    }
    // Where the strip grows lower than it stands (the windows were laid
    // out again), it goes down a pixel at a time, as it is placed.
    let glide = Glide::new(5.0, 10.0, 0.0).on(5.0, 2.0, 0.5, Shape::Reindeer);
    assert_eq!(glide.lift, 4.0);
    let glide = glide.on(5.0, 2.0, 0.5, Shape::Reindeer);
    assert_eq!(glide.lift, 3.0);
    let glide = glide.on(5.0, 2.0, 0.5, Shape::Reindeer);
    assert_eq!(glide.on(5.0, 2.0, 0.5, Shape::Reindeer).lift, 2.0);
}

#[test]
fn mirrored_art_is_the_mirror_of_the_art() {
    for shape in Shape::ALL {
        let (wide, high) = shape.size();
        for frame in 0..shape.art().frames.len() {
            let (right, left) = (picture(shape, frame, false), picture(shape, frame, true));
            assert_eq!(right.len(), wide * high * 4);
            for y in 0..high {
                for x in 0..wide {
                    let at = |rgba: &[u8], x: usize| rgba[(y * wide + x) * 4..][..4].to_vec();
                    assert_eq!(at(&right, x), at(&left, wide - 1 - x));
                }
            }
        }
    }
}

#[test]
fn every_frame_of_every_figure_is_the_same_size_and_outlined_and_stands_on_its_last_row() {
    let outline = 'k';
    for shape in Shape::ALL {
        let art = shape.art();
        assert!(!art.frames.is_empty());
        for (index, frame) in art.frames.iter().enumerate() {
            assert_eq!(frame.len(), art.height, "{shape:?} {index}");
            for row in *frame {
                assert_eq!(row.len(), art.width, "{shape:?} {index}: {row}");
                // (The lantern's light is all of its own letters, and
                // nothing else has any of them.)
                let light = |c: char| art::LIGHT.iter().any(|(key, _)| *key == c);
                let colour = |c: char| art::PALETTE.iter().any(|(key, _)| *key == c);
                assert!(
                    row.chars().all(|c| c == '.'
                        || if shape == Shape::Glow {
                            light(c)
                        } else {
                            colour(c)
                        }),
                    "{shape:?} {index}: {row}"
                );
            }
            if !shape.afoot() {
                continue;
            }
            // Every pixel of it next to the see-through around it is the
            // outline, so it shows on the dark window and on the snow.
            let at = |x: i32, y: i32| {
                let row = frame.get(y as usize).filter(|_| y >= 0)?;
                row.as_bytes().get(x as usize).filter(|_| x >= 0).copied()
            };
            for y in 0..art.height as i32 {
                for x in 0..art.width as i32 {
                    let c = at(x, y).unwrap();
                    if c == b'.' || c == outline as u8 {
                        continue;
                    }
                    for (dx, dy) in [(0, 1), (1, 0), (0, -1), (-1, 0)] {
                        let beside = at(x + dx, y + dy).unwrap_or(b'.');
                        assert_ne!(beside, b'.', "{shape:?} {index} at {x},{y}");
                    }
                }
            }
            // It stands on its last row, but in the middle of a stride the
            // reindeer may be off the ground: then nothing of it is there.
            let last = frame[art.height - 1];
            let strides = shape == Shape::Reindeer && index < STAND;
            let flies = strides && last.chars().all(|c| c == '.');
            assert!(flies || last.contains(outline), "{shape:?} {index}");
        }
        // No picture of one is there twice: a frame that looks like another
        // is that one shown again. (But for the snowball's, worked out: the
        // smallest has nothing on it that turns.)
        if !shape.rolls() {
            for (index, frame) in art.frames.iter().enumerate() {
                assert!(!art.frames[..index].contains(frame), "{shape:?} {index}");
            }
        }
        // Some frame reaches every edge: no row or column of nothing.
        // (Not the snow laid over the fox, which is as large as the fox
        // and placed as it is.)
        if matches!(shape, Shape::Plunge | Shape::Puff) {
            assert_eq!(shape.size(), Shape::Fox.size());
            continue;
        }
        let edge = |pick: &dyn Fn(&str) -> char| {
            art.frames
                .iter()
                .any(|frame| frame.iter().any(|row| pick(row) != '.'))
        };
        assert!(edge(&|row: &str| row.chars().next().unwrap()), "{shape:?}");
        assert!(edge(&|row: &str| row.chars().last().unwrap()), "{shape:?}");
        assert!(
            art.frames
                .iter()
                .any(|frame| frame[0].contains(|c| c != '.'))
        );
    }
    // No colour key twice, and none that nothing uses.
    for (index, (key, _)) in art::PALETTE.iter().enumerate() {
        assert!(art::PALETTE[..index].iter().all(|(other, _)| other != key));
        let used = Shape::ALL.iter().any(|shape| {
            shape
                .art()
                .frames
                .iter()
                .any(|frame| frame.iter().any(|row| row.contains(*key)))
        });
        assert!(used, "{key}");
    }
}

#[test]
fn the_reindeers_nose_is_red_its_legs_show_in_deep_snow_and_no_foot_of_it_slides() {
    let (wide, high) = Shape::Reindeer.size();
    for (index, frame) in art::REINDEER.frames.iter().enumerate() {
        // Its nose is red in every frame, and where it stands, at the tip
        // of its muzzle: nothing of its head is further forward.
        let red = |row: &&str| row.rfind('N');
        assert!(frame.iter().filter_map(red).count() >= 2, "{index}");
        if index < STAND {
            continue;
        }
        let nose = frame.iter().filter_map(red).max().unwrap();
        let front = frame[7..]
            .iter()
            .map(|row| row.trim_end_matches('.').len())
            .max();
        assert!(nose + 2 >= front.unwrap(), "{index}");
        // Its feet may stand in deep snow, up to four of its rows (and the
        // outline under them) hidden: its hooves are all in those rows, and
        // above them its legs still show, the hind ones and the fore ones.
        for (y, row) in frame.iter().enumerate() {
            assert!(!row.contains('g') || y + 5 >= high, "{index} {y}");
        }
        let shown = frame[high - 6];
        let leg = |c: char| c == 'D' || c == 'F';
        assert!(shown[..wide / 2].contains(leg), "{index}: {shown}");
        assert!(shown[wide / 2..].contains(leg), "{index}: {shown}");
    }
    // After the frames of its two gaits, those where it stands.
    assert_eq!(TROTS.first, 0);
    assert_eq!(TROTS.first + TROTS.frames, GALLOPS.first);
    assert_eq!(GALLOPS.first + GALLOPS.frames, STAND);
    assert_eq!(art::REINDEER.frames.len(), GATHER + 1);
    assert_eq!(art::KICK.frames.len(), GALLOPS.frames);
    assert_eq!(art::BREATH.frames.len(), THINS.len());
    // The feet that are down in a frame: where each hoof on the ground
    // begins.
    let down = |frame: usize| -> Vec<f32> {
        let row = art::REINDEER.frames[frame][high - 2];
        let hoof = |x: usize| row[x..].starts_with('g');
        (0..wide)
            .filter(|x| hoof(*x) && (*x == 0 || !hoof(x - 1)))
            .map(|x| x as f32)
            .collect()
    };
    for gait in [TROTS, GALLOPS] {
        let frames = gait.first..gait.first + gait.frames;
        // All its feet are off the ground somewhere in a stride.
        assert!(frames.clone().any(|frame| down(frame).is_empty()));
        // One that is down in a frame and still in the next is as much
        // further back there as it has gone on: to the pixel.
        for frame in frames.clone() {
            let next = if frame + 1 == frames.end {
                frames.start
            } else {
                frame + 1
            };
            let (now, then) = (down(frame), down(next));
            let stays = now
                .iter()
                .any(|x| then.iter().any(|to| (x - gait.step - to).abs() <= 1.0));
            assert!(
                now.is_empty() || then.is_empty() || stays,
                "{frame}: {now:?} {then:?}"
            );
        }
        // The first of a stride as it sets out, the last as it stops.
        assert_eq!(gait.after(0.0), gait.first);
        assert_eq!(gait.before(0.0), gait.first + gait.frames - 1);
        assert_eq!(gait.after(gait.step * gait.frames as f32), gait.first);
    }
    // It trots in and is off at a gallop, faster: in the same time it goes
    // as much further as that is faster, whatever the window.
    for viewport in [(2600, 1600), (6000, 1600)] {
        let band = Band { viewport, ..BAND };
        let plan = Plan::new(Kind::Reindeer, 1, &band).unwrap();
        let x = |since: f32| plan.figures(since)[0].x;
        let off = plan.stop.unwrap() / plan.speed + plan.stopped_for();
        let trots = (x(1.0) - x(0.5)).abs();
        let gallops = (x(off + 0.6) - x(off + 0.1)).abs();
        assert!((gallops / trots - GALLOP / TROT).abs() < 0.1);
    }
}

#[test]
fn no_foot_of_the_fox_slides_as_it_trots() {
    let (wide, high) = Shape::Fox.size();
    // After the frames of its trot, those where it stops.
    assert_eq!(FOX_TROTS.first + FOX_TROTS.frames, FOX_STAND);
    assert_eq!(art::FOX.frames.len(), FOX_SHAKE + 2);
    // The feet that are down in a frame: where each begins.
    let down = |frame: usize| -> Vec<f32> {
        let row = art::FOX.frames[frame % FOX_TROTS.frames][high - 2].as_bytes();
        let foot = |x: usize| !matches!(row[x], b'.' | b'k');
        (1..wide)
            .filter(|x| foot(*x) && !foot(x - 1))
            .map(|x| x as f32)
            .collect()
    };
    for frame in 0..FOX_TROTS.frames {
        let (now, then) = (down(frame), down(frame + 1));
        assert!(!now.is_empty(), "{frame}");
        // (After half a stride the pair that was down pushes off, and
        // the other comes down where neither was.)
        if (frame + 1) % (FOX_TROTS.frames / 2) == 0 {
            continue;
        }
        // Those that are down and stay down are each as much further
        // back in the next frame as the fox has gone on.
        let stays = now
            .iter()
            .filter(|x| {
                then.iter()
                    .any(|to| (**x - FOX_TROTS.step - to).abs() <= 1.0)
            })
            .count();
        assert_eq!(stays, 2, "{frame}: {now:?} {then:?}");
    }
    // Each time it has gone on as far as that, and not before, it shows the
    // next frame: on its way in, and on its way out, whatever the window.
    // (Give or take a pixel: it is looked at a hundred times a second.)
    for viewport in [(2600, 1600), (6000, 1600)] {
        for seed in 0..10 {
            let band = Band { viewport, ..BAND };
            let plan = Plan::new(Kind::Fox, seed, &band).unwrap();
            let p = plan.pixel as f32;
            let halt = plan.stop.unwrap() / plan.speed;
            for way_in in [true, false] {
                // Where it was when it last showed another frame, once it
                // has, and how often it did.
                let mut last: Option<Figure> = None;
                let mut turned: Option<f32> = None;
                let mut turns = 0;
                for (since, figures) in crossing(&plan) {
                    let trots = figures.iter().find(|f| f.pose == "trotting");
                    let Some(fox) = trots.filter(|_| (since < halt) == way_in) else {
                        continue;
                    };
                    if let Some(last) = last.filter(|last| last.frame != fox.frame) {
                        assert_eq!(fox.frame, (last.frame + 1) % FOX_TROTS.frames);
                        if let Some(from) = turned {
                            let gone = (fox.x - from).abs() / p;
                            let off = (gone - FOX_TROTS.step).abs();
                            assert!(off <= 1.0, "{seed} {since}: {gone}");
                        }
                        turned = Some(fox.x);
                        turns += 1;
                    }
                    last = Some(*fox);
                }
                assert!(turns > 20, "{seed} {way_in}: {turns}");
            }
        }
    }
}

#[test]
fn the_penguin_rocks_as_it_slides_and_waddles_where_it_stands() {
    // Every frame of it is shown: those of its slide, and in its turn the
    // others, one foot down and then the other while it looks out.
    let mut shown: Vec<usize> = SLIDES
        .into_iter()
        .chain(UP.map(|(_, frame, ..)| frame))
        .collect();
    shown.sort_unstable();
    shown.dedup();
    assert_eq!(shown, (0..art::PENGUIN.frames.len()).collect::<Vec<_>>());
    let out: Vec<usize> = UP
        .iter()
        .filter(|(.., pose)| *pose == "looking out")
        .map(|(_, frame, ..)| *frame)
        .collect();
    assert_eq!(out, [OUT, OUT + 1]);
    // It is a quarter of a second on each foot, and everything else it does
    // lasts that long too, but for getting up and flopping down.
    let ends = UP.iter().skip(1).map(|(at, ..)| *at).chain([UP_FOR]);
    for ((from, frame, ..), to) in UP.iter().zip(ends) {
        let least = if *frame == RISE { 0.149 } else { 0.249 };
        assert!(to - from > least, "{from}");
    }
}

#[test]
fn the_reindeer_throws_up_snow_behind_it_only_once_it_gallops() {
    for seed in 0..20 {
        let plan = Plan::new(Kind::Reindeer, seed, &BAND).unwrap();
        let p = plan.pixel as f32;
        let (wide, _) = Shape::Reindeer.size();
        let (thrown, _) = Shape::Kick.size();
        let off = plan.stop.unwrap() / plan.speed + plan.stopped_for();
        let mut threw = false;
        for (since, figures) in crossing(&plan) {
            let Some(snow) = figures.iter().find(|f| f.shape == Shape::Kick) else {
                continue;
            };
            threw = true;
            let reindeer = figures[0];
            assert!(since > off && GALLOPS.first + snow.frame == reindeer.frame);
            assert_eq!(snow.mirrored, reindeer.mirrored);
            assert_eq!(snow.stands_with(), (Shape::Reindeer, reindeer.id));
            // It reaches out behind the reindeer by as much as it is drawn
            // to, whichever way it goes, and not in front of it.
            let (behind, ahead) = if plan.rightward {
                let ends = snow.x + thrown as f32 * p;
                (reindeer.x - snow.x, reindeer.x + wide as f32 * p - ends)
            } else {
                let tail = reindeer.x + wide as f32 * p;
                (snow.x + thrown as f32 * p - tail, snow.x - reindeer.x)
            };
            assert_eq!(behind, art::KICK_BEHIND as f32 * p);
            assert!(ahead >= 0.0);
        }
        assert!(threw, "{seed}");
    }
}

#[test]
fn a_visit_asked_for_so_many_seconds_from_now_is_the_next_and_comes_then() {
    let now = Instant::now();
    for hour in [HOUR, HOUR + 7 * 3600, HOUR + 30 * 3600] {
        for secs in [0.0, 1.0, 30.0, 200.0, 600.0] {
            let mut runners = Runners::new(SEED, false);
            let wall = Wall { hour, into: 1234.5 };
            runners.due_in(wall, secs);
            let (wait, kind) = runners.next(Some(wall)).unwrap();
            assert!((wait - secs).abs() < 1e-6, "{hour} {secs}: {wait}");
            // Nothing comes before it.
            let mut runners2 = Runners::new(SEED, false);
            runners2.due_in(wall, secs);
            let at = |into: f64| {
                let into = wall.into + into;
                Some(Wall {
                    hour: wall.hour + (into / 3600.0).floor() as i64 * 3600,
                    into: into.rem_euclid(3600.0),
                })
            };
            for tenth in 0..(secs * 10.0) as i64 {
                runners2.tend(now, at(tenth as f64 / 10.0), None, &stage(Some(BAND)));
                assert!(!runners2.busy(), "{hour} {secs} {tenth}");
            }
            runners2.tend(now, at(secs), None, &stage(Some(BAND)));
            assert_eq!(runners2.look(now).map(|look| look.kind), Some(kind));
        }
    }
}

#[test]
fn it_says_what_is_crossing_or_when_the_next_is_due() {
    let now = Instant::now();
    let (hour, at) = an_hour_with(Kind::Reindeer);
    let mut runners = Runners::new(SEED, true);
    let says =
        |runners: &Runners, into: f64| runners.describe(now, wall(hour, into), None, 2.0, None);
    assert_eq!(
        says(&runners, at - 90.0),
        "runner: none, next reindeer in 90s"
    );
    assert_eq!(says(&runners, at + 0.5), "runner: none, next reindeer now");
    runners.start(now, Kind::Reindeer, 1, &BAND, Some(0.2));
    let line = says(&runners, at - 90.0);
    assert!(
        line.starts_with("runner: reindeer along=0.20 (held) at="),
        "{line}"
    );
    assert!(line.contains("reindeer looking up"), "{line}");
    assert!(line.ends_with(", next reindeer in 90s"), "{line}");
    let offscreen = Runners::new(SEED, false);
    assert_eq!(says(&offscreen, at), "runner: none, none by the clock");
    // Due so many seconds from now, it is.
    let mut runners = Runners::new(SEED, false);
    runners.due_in(Wall { hour, into: 100.0 }, 30.0);
    let (wait, _) = runners.next(wall(hour, 100.0)).unwrap();
    assert!((wait - 30.0).abs() < 1e-6, "{wait}");
    let (next, _) = runners.tend(now, wall(hour, 130.0), None, &stage(Some(BAND)));
    assert!(moving(next, now), "{next:?}");
}

#[test]
fn the_window_is_looked_over_for_them_only_while_one_is_under_way_or_due() {
    let now = Instant::now();
    let (hour, at) = an_hour_with(Kind::Chase);
    let mut runners = Runners::new(SEED, true);
    assert!(!runners.wanted(wall(hour, at - 10.0), None));
    assert!(runners.wanted(wall(hour, at), None));
    assert!(runners.wanted(wall(hour, at + 1.9), None));
    assert!(!runners.wanted(wall(hour, at + 2.0), None));
    assert!(!runners.wanted(None, None));
    // Offscreen, none by the clock: only one under way.
    let mut offscreen = Runners::new(SEED, false);
    assert!(!offscreen.wanted(wall(hour, at), None));
    offscreen.start(now, Kind::Penguins, 1, &BAND, None);
    assert!(offscreen.wanted(None, None));
    runners.tend(now, wall(hour, at), None, &stage(Some(BAND)));
    assert!(runners.wanted(None, None) && runners.dog_out());
}

#[test]
fn the_carol_singers_come_every_30_to_90_minutes_and_the_same_whenever_asked() {
    let chain = CHAINS[2];
    assert_eq!(chain.kind, Kind::Carols);
    // Ten years of them: never sooner than half an hour after the last,
    // never later than an hour and a half, and once an hour on the whole.
    let years = 10.0 * 365.0 * 24.0 * 3600.0;
    let (from, to) = (HOUR as f64, HOUR as f64 + years);
    let all = chain_moments(SEED, chain, from, to);
    let gaps: Vec<f64> = all.windows(2).map(|pair| pair[1] - pair[0]).collect();
    assert!(gaps.len() > 87_000, "{}", gaps.len());
    assert!(
        gaps.iter()
            .all(|gap| (1800.0 - 1e-6..=5400.0 + 1e-6).contains(gap))
    );
    let mean = gaps.iter().sum::<f64>() / gaps.len() as f64;
    assert!((mean - 3600.0).abs() < 2.0, "{mean}");
    // The short ones and the long ones both come: a tenth of them in the
    // first six minutes of the hour they may take, a tenth in the last.
    let share = |from: f64, to: f64| {
        gaps.iter().filter(|gap| (from..to).contains(*gap)).count() as f64 / gaps.len() as f64
    };
    assert!((share(1800.0, 2160.0) - 0.1).abs() < 0.01);
    assert!((share(5040.0, 5401.0) - 0.1).abs() < 0.01);
    // The same timetable whenever it is asked for: a month of it at a
    // time, the months in another order, and hour by hour as the window
    // asks.
    let month = 30.0 * 24.0 * 3600.0;
    let mut pieces: Vec<f64> = (0..12)
        .map(|index| (index * 7) % 12)
        .flat_map(|index| {
            let start = from + f64::from(index) * month;
            chain_moments(SEED, chain, start, start + month)
        })
        .collect();
    pieces.sort_by(f64::total_cmp);
    pieces.dedup();
    let year: Vec<f64> = chain_moments(SEED, chain, from, from + 12.0 * month);
    assert_eq!(pieces, year);
    let by_hour: Vec<f64> = (0..720)
        .rev()
        .flat_map(|count| {
            let hour = HOUR + count * 3600;
            let carols = |(at, kind): (f64, Kind)| (kind == Kind::Carols).then_some(at);
            let mut these: Vec<f64> = visits(hour)
                .into_iter()
                .filter_map(carols)
                .map(|at| hour as f64 + at)
                .collect();
            these.reverse();
            these
        })
        .collect();
    let first: Vec<f64> = year
        .iter()
        .copied()
        .filter(|at| *at < from + month)
        .collect();
    assert_eq!(by_hour.len(), first.len());
    for (hourly, chained) in by_hour.iter().rev().zip(&first) {
        assert!((hourly - chained).abs() < 1e-3, "{hourly} {chained}");
    }
    // Christmas Eve is a day like any other to them, and the longest they
    // are on is their kind's: twenty seconds, as the reindeer.
    assert_eq!(Kind::Carols.longest(), 20.0);
    assert_eq!(Act::of(Kind::Carols), Act::Carols);
    assert!(Act::Carols.longest() <= turns::LONGEST);
}

#[test]
fn the_carol_singers_walk_in_stop_about_the_middle_clear_of_the_tag_sing_and_walk_on() {
    let bodies = [Shape::Bearer, Shape::Singer, Shape::Child];
    let width = BAND.viewport.0 as f32;
    for seed in 0..200 {
        let plan = Plan::new(Kind::Carols, seed, &BAND).unwrap();
        let p = plan.pixel as f32;
        // They walk, and no faster than the reindeer trots.
        assert_eq!(plan.speed, WALK * 2.0);
        const { assert!(WALK <= TROT) };
        let (from, to) = BAND.tag.unwrap();
        let mut stood = 0;
        let mut sang = 0;
        let mut place = None;
        // Which of its frames each has shown, walking and standing; when
        // its mouth was open; and the notes there have been.
        let mut shown: [HashSet<usize>; 3] = Default::default();
        let mut apart = 0;
        let mut notes: Vec<(usize, f32, f32, f32)> = Vec::new();
        let mut most_notes = 0;
        let mut highest_note = 0.0f32;
        // How often the picture changed while they stood.
        let mut last: Option<Vec<Figure>> = None;
        let mut changed = 0;
        for (since, figures) in crossing(&plan) {
            let singers: Vec<&Figure> = figures.iter().filter(|f| f.shape.afoot()).collect();
            // The three and no others, the one with the lantern in front,
            // each `APART` from the next, none on another.
            for pair in singers.windows(2) {
                let (ahead, behind) = (pair[0], pair[1]);
                let wide = |f: &Figure| f.shape.size().0 as f32 * p;
                let gap = if plan.rightward {
                    ahead.x - (behind.x + wide(behind))
                } else {
                    behind.x - (ahead.x + wide(ahead))
                };
                assert_eq!(gap, APART as f32 * p, "{seed} {since}");
            }
            assert!(
                singers
                    .iter()
                    .map(|f| f.shape)
                    .eq(bodies[..singers.len()].iter().copied())
                    || singers
                        .iter()
                        .map(|f| f.shape)
                        .eq(bodies[3 - singers.len()..].iter().copied()),
                "{seed} {since}: {singers:?}"
            );
            // The light is about the lantern, whenever he is there.
            if let Some(bearer) = singers.iter().find(|f| f.shape == Shape::Bearer) {
                let column = if plan.rightward {
                    art::LANTERN.0
                } else {
                    art::BEARER.width - 1 - art::LANTERN.0
                };
                let lantern = bearer.x + (column as f32 + 0.5) * p;
                if let Some(light) = figures.iter().find(|f| f.shape == Shape::Glow) {
                    let middle = light.x + art::GLOW.width as f32 * p / 2.0;
                    assert_eq!(middle, lantern, "{seed} {since}");
                    let foot = (art::BEARER.height - 1 - art::LANTERN.1) as f32;
                    assert_eq!(light.rise + (art::GLOW.height / 2) as f32, foot);
                    // And behind him: drawn first.
                    assert_eq!(figures[0].shape, Shape::Glow);
                } else {
                    assert!(lantern < 0.0 - 6.0 * p || lantern > width + 6.0 * p);
                }
            }
            let standing = singers.iter().any(|f| f.stopped());
            if !standing {
                // In step: a stride together, and a foot swung together.
                for (index, shape) in bodies.iter().enumerate() {
                    if let Some(figure) = singers.iter().find(|f| f.shape == *shape) {
                        assert!(figure.frame < CHOIR[index].steps);
                        assert_eq!(figure.pose, "walking");
                        assert_eq!(figure.frame % 2, singers[0].frame % 2);
                        shown[index].insert(figure.frame);
                    }
                }
            } else {
                // All three stand, where they stopped, wholly in the
                // window, clear of the tag, about the middle.
                stood += 1;
                assert_eq!(singers.len(), 3);
                assert!(singers.iter().all(|f| f.stopped()));
                let left = singers.iter().map(|f| f.x).fold(f32::MAX, f32::min);
                let right = left + CHOIR_WIDE as f32 * p;
                assert!(left >= 0.0 && right <= width);
                assert!(right <= from || left >= to, "{seed}");
                // (And the light of the lantern with them.)
                let light = figures.iter().find(|f| f.shape == Shape::Glow).unwrap();
                let lit = art::GLOW.width as f32 * p;
                assert!(light.x >= 0.0 && light.x + lit <= width);
                assert!(light.x + lit <= from || light.x >= to, "{seed}");
                assert_eq!(*place.get_or_insert(left), left);
                let share = (left + right) / 2.0 / width;
                assert!((0.4..=0.6).contains(&share), "{seed}: {share}");
                for (index, figure) in singers.iter().enumerate() {
                    assert!(figure.shape == bodies[index]);
                    assert!(figure.frame >= CHOIR[index].steps);
                    shown[index].insert(figure.frame);
                }
                // (Each has an even number of frames of its walk.)
                let open = |f: &&&Figure| f.frame % 2 == 1;
                if singers.iter().all(|f| f.pose == "singing") {
                    sang += 1;
                    let mouths = singers.iter().filter(open).count();
                    apart += usize::from(mouths == 1 || mouths == 2);
                } else {
                    // Before the song and after it: mouths shut, heads up.
                    for (figure, voice) in singers.iter().zip(&CHOIR) {
                        assert_eq!(figure.frame, voice.steps);
                    }
                }
            }
            // The notes: over a singer's head, never where one was.
            let these: Vec<&Figure> = figures.iter().filter(|f| f.shape == Shape::Note).collect();
            most_notes = most_notes.max(these.len());
            for note in these {
                let (shape, voice) = note.stands_with();
                assert_eq!(shape, bodies[voice]);
                // From its singer's hat up, and its top never higher
                // than a note goes.
                assert!(note.rise >= CHOIR[voice].hat as f32, "{note:?}");
                let top = note.rise + art::NOTE.height as f32;
                assert!(top <= NOTE_TOP as f32, "{note:?}");
                highest_note = highest_note.max(top);
                notes.push((note.id, since, note.rise, note.shows));
            }
            changed += usize::from(last.as_ref().is_some_and(|last| *last != figures));
            last = standing.then_some(figures);
        }
        // While they stand, mouths, heads, notes and the light all go by
        // one clock: the picture changes twelve times a second at the
        // most, and most of those times it does.
        assert!((40..=5 * 12 + 1).contains(&changed), "{seed}: {changed}");
        // They stand five seconds, and sing for most of it.
        assert!((495..=505).contains(&stood), "{seed}: {stood}");
        assert!((435..=445).contains(&sang), "{seed}: {sang}");
        // Each walks through every frame of its walk, opens and shuts
        // its mouth, and sways its head to both sides; and they do not
        // open their mouths together: for more than a third of the song
        // one or two are open and the rest shut.
        for (voice, shown) in CHOIR.iter().zip(&shown) {
            let all = voice.shape.art().frames.len();
            assert_eq!((voice.steps % 2, all), (0, voice.steps + 6));
            assert_eq!(shown.len(), all, "{seed} {:?}", voice.shape);
        }
        assert!(apart * 3 > sang, "{seed}: {apart} of {sang}");
        // A dozen notes or so, a few in the air at a time; each goes up
        // and never down, and fades and never comes back; and the last
        // is gone before the singers are.
        let mut born = 0;
        for id in 3..3 + 3 * NOTES {
            let of: Vec<_> = notes.iter().filter(|note| note.0 == id).collect();
            for pair in of.windows(2) {
                let (before, after) = (pair[0], pair[1]);
                if after.1 - before.1 > 0.02 {
                    // (Another note of the same number, later.)
                    born += 1;
                    assert!(before.3 <= 0.25 && after.3 == 1.0);
                    continue;
                }
                assert!(after.2 >= before.2 && after.3 <= before.3, "{seed} {id}");
            }
            born += usize::from(!of.is_empty());
        }
        assert!((9..=12).contains(&born), "{seed}: {born}");
        assert!((2..=6).contains(&most_notes), "{seed}: {most_notes}");
        let last = notes.iter().map(|note| note.1).fold(0.0, f32::max);
        assert!(last < plan.lasts() - 1.0, "{seed}");
        assert!(notes.iter().any(|note| note.3 < 1.0));
        assert_eq!(highest_note, NOTE_TOP as f32);
        // The pet is told when they begin to sing, once.
        let cues = plan.cues();
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].1, Cue::Carols);
        let then = plan.figures(cues[0].0 + 0.01);
        assert!(then.iter().any(|f| f.pose == "singing"));
        assert!(
            plan.figures(cues[0].0 - 0.01)
                .iter()
                .all(|f| f.pose != "singing")
        );
        // All of it in about seventeen seconds, in this window.
        assert!((16.5..=17.5).contains(&plan.lasts()), "{}", plan.lasts());
    }
    // Both ways, about as often.
    let rightward = (0..200)
        .filter(|seed| Plan::new(Kind::Carols, *seed, &BAND).unwrap().rightward)
        .count();
    assert!((70..=130).contains(&rightward), "{rightward}");
    // Where the tag is in the middle (the focused window is the right one
    // of two), they stop beside it, as near the middle as they can.
    let tagged = Band {
        tag: Some((1250.0, 1432.0)),
        snowman: None,
        button: None,
        ..BAND
    };
    for seed in 0..50 {
        let plan = Plan::new(Kind::Carols, seed, &tagged).unwrap();
        let p = plan.pixel as f32;
        let stop = plan.stop.unwrap();
        let left = plan
            .place(stop, Shape::Bearer)
            .min(plan.place(stop - CHOIR[2].behind as f32 * p, Shape::Child));
        let right = left + CHOIR_WIDE as f32 * p;
        assert!(right + CLEAR * p <= 1250.0 || left >= 1432.0 + CLEAR * p);
        assert!(left > 800.0 && right < 1800.0, "{seed}: {left}");
        // The light too: it reaches `LIT` before the one in front, and
        // is as clear of the tag as they are.
        let (left, right) = if plan.rightward {
            (left, right + LIT as f32 * p)
        } else {
            (left - LIT as f32 * p, right)
        };
        assert!(right + CLEAR * p <= 1250.0 || left >= 1432.0 + CLEAR * p);
        let standing = plan.figures(stop / plan.speed + 1.0);
        let light = standing.iter().find(|f| f.shape == Shape::Glow).unwrap();
        assert_eq!(
            (light.x, light.x + art::GLOW.width as f32 * p),
            if plan.rightward {
                (right - art::GLOW.width as f32 * p, right)
            } else {
                (left, left + art::GLOW.width as f32 * p)
            }
        );
    }
    assert_eq!(LIT, 4);
    // However high the strip under the windows, and on snow of any depth,
    // the top of a note is within twenty-five points of the bottom edge
    // of the windows: the room under a window's last row of text (eight
    // points) and that row (fifteen, at the usual size of letters), and
    // not the row above. And every note has some way to rise.
    for ((width, height), scale, strip) in WINDOWS {
        let pixel = (2.0 * scale) as u32;
        let room = strip * scale;
        let stands = highest(room, Shape::Bearer.stands_as(), pixel);
        let over = ((stands + NOTE_TOP as f32) * pixel as f32 - room) / scale;
        assert!(over <= 25.0, "{width}x{height}@{scale}: {over}");
    }
    for voice in &CHOIR {
        let (_, high) = voice.shape.size();
        assert!(voice.hat <= high && voice.hat + art::NOTE.height + 4 <= NOTE_TOP);
    }
    // In a window with no room anywhere clear of the tag they walk
    // through without stopping, and sing nothing.
    let narrow = Band {
        viewport: (300, 800),
        room: 72.0,
        scale: 2.0,
        tag: Some((40.0, 260.0)),
        snowman: None,
        button: None,
        presents: [None; PRESENTS],
        snow: BAND.snow,
    };
    let plan = Plan::new(Kind::Carols, 1, &narrow).unwrap();
    assert!(
        crossing(&plan)
            .all(|(_, figures)| { figures.iter().all(|f| f.moving && f.shape != Shape::Note) })
    );
    assert!(plan.cues().is_empty());
    // And in a wide one they step out, to be gone in twenty seconds.
    let wide = Band {
        viewport: (6000, 1600),
        ..BAND
    };
    let plan = Plan::new(Kind::Carols, 1, &wide).unwrap();
    assert!(plan.speed > WALK * 2.0);
    assert!((plan.lasts() - CAROLS_FOR).abs() < 0.01, "{}", plan.lasts());
}

#[test]
fn the_carol_singers_wait_their_turn_as_the_others_do_and_cut_short_are_gone() {
    let start = Instant::now();
    let after = |secs: f64| start + Duration::from_secs_f64(secs);
    let band = stage(Some(BAND));
    let mut runners = Runners::new(SEED, false);
    let mut turns = Turns::default();
    // A reindeer is crossing when the singers fall due: they wait.
    assert!(runners.book(start, Kind::Reindeer, 1, &BAND, &mut turns));
    assert_eq!(runners.under_way(), Some(Kind::Reindeer));
    turns.tend(after(1.0), &facts(&runners));
    assert!(runners.book(after(1.0), Kind::Carols, 3, &BAND, &mut turns));
    assert_eq!(runners.under_way(), Some(Kind::Reindeer));
    assert!(turns.waits(Act::Carols));
    // (Asked for again, nothing more waits.)
    assert!(runners.book(after(1.5), Kind::Carols, 4, &BAND, &mut turns));
    assert_eq!(runners.booked.len(), 1);
    // The reindeer is put away: the pause, and then the singers, in the
    // frame the queue asked for.
    runners.off(after(2.0));
    turns.tend(after(2.0), &facts(&runners));
    runners.tend_in_turn(after(2.0), None, None, &band, &mut turns);
    let wake = match turns.settle(after(2.0), &facts(&runners)) {
        Next::At(wake) => wake,
        next => panic!("{next:?}"),
    };
    let pause = wake.duration_since(after(2.0)).as_secs_f64();
    assert!(
        (turns::PAUSE.0..=turns::PAUSE.1).contains(&pause),
        "{pause}"
    );
    assert!(!runners.busy());
    turns.tend(wake, &facts(&runners));
    let (next, _) = runners.tend_in_turn(wake, None, None, &band, &mut turns);
    assert!(moving(next, wake), "{next:?}");
    assert_eq!(runners.under_way(), Some(Kind::Carols));
    assert!(!turns.waits(Act::Carols));
    turns.settle(wake, &facts(&runners));
    // While they are on nothing else is let go: penguins wait.
    assert!(runners.book(wake + secs(1.0), Kind::Penguins, 1, &BAND, &mut turns));
    assert_eq!(runners.under_way(), Some(Kind::Carols));
    assert!(turns.waits(Act::Penguins));
    // Gone through to the end, they sing on the way (the pet is told
    // once), ask for a frame only when something of theirs changes, and
    // are over in their time: then the pause, and the penguins.
    let lasts = runners.visit.as_ref().unwrap().plan.lasts();
    let mut now = wake;
    let mut told = 0;
    let mut frames = 0;
    while runners.under_way() == Some(Kind::Carols) {
        turns.tend(now, &facts(&runners));
        let (next, cues) = runners.tend_in_turn(now, None, None, &band, &mut turns);
        told += cues.iter().filter(|cue| **cue == Cue::Carols).count();
        turns.settle(now, &facts(&runners));
        let Next::At(at) = next else {
            break;
        };
        frames += 1;
        now = at;
    }
    assert_eq!(told, 1);
    let took = (now - wake).as_secs_f32();
    assert!((took - lasts).abs() < 0.1 && took <= CAROLS_FOR, "{took}");
    assert!(frames as f32 / took <= 61.0);
    assert!(!runners.busy() && runners.look(now).is_none());
    assert!(turns.waits(Act::Penguins));
    // Cut short while they sing (the window is covered): nothing of them
    // is left, nothing waits, and the queue is free again after a pause.
    let mut runners = Runners::new(SEED, false);
    let mut turns = Turns::default();
    assert!(runners.book(start, Kind::Carols, 3, &BAND, &mut turns));
    let plan = runners.visit.as_ref().unwrap().plan.clone();
    let singing = plan.cues()[0].0 + 1.0;
    let mut now = start;
    while now < start + secs(singing) {
        turns.tend(now, &facts(&runners));
        let (Next::At(at), _) = runners.tend_in_turn(now, None, None, &band, &mut turns) else {
            panic!()
        };
        turns.settle(now, &facts(&runners));
        now = at;
    }
    let look = runners.look(now).unwrap();
    assert!(look.figures.iter().any(|f| f.pose == "singing"));
    assert!(look.figures.iter().any(|f| f.shape == Shape::Note));
    let unseen = Facts {
        grounded: true,
        ..Facts::default()
    };
    turns.tend(now, &unseen);
    let (next, cues) =
        runners.tend_in_turn(now, None, Some(Grounded::Unseen), &stage(None), &mut turns);
    assert_eq!((next, cues), (Next::Nothing, Vec::new()));
    assert!(!runners.busy() && runners.look(now).is_none());
    assert_eq!(turns.settle(now, &unseen), Next::Nothing);
    // Seen again: they are not there, and do not come back.
    let later = now + secs(0.5);
    turns.tend(later, &Facts::default());
    let (next, _) = runners.tend_in_turn(later, None, None, &band, &mut turns);
    assert_eq!(next, Next::Nothing);
    assert!(!runners.busy());
    // The window made another size while they walk: over as well.
    let mut runners = Runners::new(SEED, false);
    assert!(runners.start(start, Kind::Carols, 3, &BAND, None));
    runners.tend(start, None, None, &band);
    let other = stage(Some(Band {
        viewport: (800, 600),
        ..BAND
    }));
    runners.tend(start + secs(0.5), None, None, &other);
    assert!(!runners.busy());
}

#[test]
fn those_that_stop_keep_clear_of_the_snowman_as_of_the_tag() {
    // Where the reindeer and the carol singers would like to stop, about
    // the middle and in the first half of the window, a snowman stands.
    let width = BAND.viewport.0 as f32;
    for snowman in [
        (0.47 * width, 0.47 * width + 68.0),
        (0.30 * width, 0.30 * width + 68.0),
    ] {
        let band = Band {
            snowman: Some(snowman),
            ..BAND
        };
        for kind in [Kind::Reindeer, Kind::Carols, Kind::Fox] {
            let mut stopped = 0;
            for seed in 0..200 {
                let Some(plan) = Plan::new(kind, seed, &band) else {
                    continue;
                };
                let p = plan.pixel as f32;
                for (since, figures) in crossing(&plan) {
                    if !figures.iter().any(|f| f.stopped()) {
                        continue;
                    }
                    stopped += 1;
                    for figure in &figures {
                        let wide = figure.shape.size().0 as f32 * p;
                        let (from, to) = snowman;
                        assert!(
                            figure.x + wide <= from || figure.x >= to,
                            "{kind:?} {seed} {since}: {figure:?} over {snowman:?}"
                        );
                    }
                }
            }
            assert!(stopped > 0, "{kind:?} never stopped");
        }
    }
}

#[test]
fn whoever_stops_does_not_stop_behind_a_present_and_goes_on_if_one_comes_down_there() {
    let width = BAND.viewport.0 as f32;
    let p = BAND.pixel().unwrap() as f32;
    // Presents at the bottom, one or as many as there may be, where those
    // that stop would like to: about the middle and in the first half.
    let wide = 88.0;
    let at = |shares: &[f32]| {
        let mut presents = [None; PRESENTS];
        for (place, share) in presents.iter_mut().zip(shares) {
            *place = Some((share * width, share * width + wide));
        }
        presents
    };
    let kinds = [Kind::Reindeer, Kind::Carols, Kind::Fox, Kind::Penguins];
    for presents in [at(&[0.48]), at(&[0.3, 0.36, 0.42, 0.5, 0.64])] {
        let band = Band { presents, ..BAND };
        for kind in kinds {
            let mut stopped = 0;
            for seed in 0..200 {
                let Some(plan) = Plan::new(kind, seed, &band) else {
                    continue;
                };
                for (since, figures) in crossing(&plan) {
                    for figure in figures.iter().filter(|figure| figure.stopped()) {
                        stopped += 1;
                        let across = figure.shape.size().0 as f32 * p;
                        for (from, to) in presents.into_iter().flatten() {
                            assert!(
                                figure.x + across <= from || figure.x >= to,
                                "{kind:?} {seed} {since}: {figure:?} behind {from}"
                            );
                        }
                    }
                }
            }
            assert!(stopped > 0, "{kind:?} never stopped");
        }
    }
    // A window so narrow that there is no clear place left between them:
    // they come, and pass through without stopping. (The fox, which comes
    // only to dive, does not come.)
    let narrow = Band {
        viewport: (1056, 900),
        tag: None,
        presents: {
            let mut presents = [None; PRESENTS];
            for (nth, place) in presents.iter_mut().enumerate() {
                let from = 60.0 + 200.0 * nth as f32;
                *place = Some((from, from + wide));
            }
            presents
        },
        ..BAND
    };
    for seed in 0..60 {
        for kind in [Kind::Reindeer, Kind::Carols] {
            let plan = Plan::new(kind, seed, &narrow).unwrap();
            let mut seen = 0;
            for (_, figures) in crossing(&plan) {
                seen += figures.len();
                assert!(!figures.iter().any(Figure::stopped), "{kind:?} {seed}");
            }
            assert!(seen > 0);
        }
        assert!(Plan::new(Kind::Fox, seed, &narrow).is_none());
    }
    // One that has stopped where a present then comes down goes on at once;
    // where one comes down elsewhere it stays.
    for (hit, kind) in [
        (true, Kind::Reindeer),
        (false, Kind::Reindeer),
        (true, Kind::Carols),
    ] {
        let start = Instant::now();
        let mut runners = Runners::new(SEED, false);
        assert!(runners.start(start, kind, 3, &BAND, None));
        let mut now = start;
        let figures = loop {
            now += Duration::from_millis(50);
            runners.tend(now, None, None, &stage(Some(BAND)));
            let look = runners.look(now).expect("it is under way");
            if look.figures.iter().any(Figure::stopped) {
                break look.figures;
            }
        };
        let stood = figures.iter().find(|figure| figure.stopped()).unwrap();
        let x = if hit { stood.x + 8.0 } else { 20.0 };
        let mut presents = [None; PRESENTS];
        presents[1] = Some((x, x + wide));
        let band = Band { presents, ..BAND };
        now += Duration::from_millis(50);
        runners.tend(now, None, None, &stage(Some(band)));
        let cut = runners
            .visit
            .as_ref()
            .is_some_and(|visit| visit.plan.cut.is_some());
        assert_eq!(cut, hit, "{kind:?}");
    }
}

/// The window with the snow along the bottom as thin as it ever is: too
/// little for a snowball, nothing for the fox to dive into.
fn bare() -> Band {
    let mut bare = [None; BARE];
    bare[0] = Some((0.0, BAND.viewport.0 as f32));
    Band {
        snow: Some(Snowfall {
            lies: false,
            bare,
            ..SNOWFALL
        }),
        ..BAND
    }
}

#[test]
fn neither_the_fox_nor_the_snowball_comes_by_the_clock_and_an_hour_is_the_same_whenever_asked() {
    // Whenever an hour is asked about, and whatever was asked before, the
    // same; and a new window has them where the old one did.
    let hours: Vec<i64> = (0..200).map(|count| HOUR + count * 3600).collect();
    let first: Vec<Vec<(f64, Kind)>> = hours.iter().map(|hour| visits(*hour)).collect();
    let runners = Runners::new(SEED, true);
    for (index, hour) in hours.iter().enumerate().rev() {
        assert_eq!(&runners.hour(*hour)[..], &first[index][..]);
    }
    // And no fox or snowball comes by the clock, ever: they go by the
    // storms.
    let all = season(24 * 30);
    let stormy = [Kind::Fox, Kind::Snowball];
    assert!(all.iter().all(|(_, kind)| !stormy.contains(kind)));
    assert!(CHAINS.iter().all(|chain| !stormy.contains(&chain.kind)));
}

#[test]
fn the_fox_stops_clear_and_dives_only_where_the_bank_is_deep_and_comes_nowhere_else() {
    let tagged = |band: Band| Band {
        snowman: Some((2200.0, 2300.0)),
        ..band
    };
    for seed in 0..60 {
        let plan = Plan::new(Kind::Fox, seed, &tagged(BAND)).unwrap();
        assert!(plan.lasts() <= FOX_FOR + 0.01, "{seed}: {}", plan.lasts());
        let stop = plan.stop.unwrap();
        let p = plan.pixel as f32;
        let width = plan.width();
        let mut poses: Vec<&str> = Vec::new();
        let mut rose = 0.0f32;
        for (since, figures) in crossing(&plan) {
            let fox = figures.iter().find(|f| f.shape == Shape::Fox);
            // The snow it threw up is there only while it is in the bank,
            // and goes by the bank with it.
            let plunge = figures.iter().any(|f| f.shape == Shape::Plunge);
            let down = fox.is_some_and(|f| f.pose.starts_with("in the snow"));
            assert_eq!(plunge, down, "{seed} {since}");
            assert_eq!(fox.is_some_and(Figure::in_the_snow), down, "{seed} {since}");
            let Some(fox) = fox else { continue };
            if poses.last() != Some(&fox.pose) {
                poses.push(fox.pose);
            }
            rose = rose.max(fox.rise);
            if !fox.stopped() {
                continue;
            }
            // Where it stands, leaps and lands: in the window, and clear
            // of the tag and the snowman.
            for figure in &figures {
                let wide = figure.shape.size().0 as f32 * p;
                assert!(
                    figure.x >= 0.0 && figure.x + wide <= width,
                    "{seed} {since}"
                );
                for keep in tagged(BAND).keep() {
                    assert!(
                        clear_of_tag(figure.x, wide, p, Some(keep)),
                        "{seed} {since}"
                    );
                }
            }
        }
        let hunting = [
            "trotting",
            "standing",
            "listening, its head cocked",
            "listening, its head cocked the other way",
            "listening, its head cocked",
            "crouching",
            "leaping",
            "pouncing, nose down",
            "in the snow, hind legs kicking",
            "shaking off the snow",
            "standing",
            "trotting",
        ];
        assert_eq!(poses, hunting, "{seed}");
        assert_eq!(rose, LEAP_RISE, "{seed}");
        // It stops as long as its hunt takes, and the pet hears of it
        // once, when it is in the snow.
        assert_eq!(plan.stopped_for(), HUNT_FOR);
        let cues = plan.cues();
        assert_eq!(cues.len(), 1);
        assert!((cues[0].0 - (stop / plan.speed + 3.5)).abs() < 1e-3);
        assert_eq!(cues[0].1, Cue::Fox);
    }
    // Where no storm's bank lies, or no snow falls, it does not come.
    assert!(Plan::new(Kind::Fox, 1, &bare()).is_none());
    assert!(Plan::new(Kind::Fox, 1, &Band { snow: None, ..BAND }).is_none());
    assert!(!stage(Some(bare())).free_for(Kind::Fox));
    assert!(stage(Some(BAND)).free_for(Kind::Fox));
    // Where part of the bottom is shallow (a snowball's track, or behind
    // the plow), it stops and dives where it is not, however little lies
    // on the whole (a track over half the width leaves too little for a
    // snowball, and the fox dives in the other half all the same).
    let width = BAND.viewport.0 as f32;
    let half = (0.0, 0.47 * width);
    for (shallow, lies) in [(half, false), (half, true), ((0.6 * width, width), false)] {
        let mut spans = [None; BARE];
        spans[0] = Some(shallow);
        let band = Band {
            snow: Some(Snowfall {
                lies,
                bare: spans,
                ..SNOWFALL
            }),
            ..BAND
        };
        for seed in 0..60 {
            let plan = Plan::new(Kind::Fox, seed, &band).unwrap();
            assert!(plan.lasts() <= FOX_FOR + 0.01);
            for (_, figures) in crossing(&plan) {
                for figure in figures.iter().filter(|f| !f.moving) {
                    let wide = figure.shape.size().0 as f32 * plan.pixel as f32;
                    assert!(
                        figure.x >= shallow.1 || figure.x + wide <= shallow.0,
                        "{seed}"
                    );
                }
            }
        }
    }
    // Two shallow stretches with the bank between them: it dives between
    // them, never in them. And where the deep stretch is too narrow for
    // it and its leap, it does not come.
    let mut spans = [None; BARE];
    spans[0] = Some((0.0, 0.3 * width));
    spans[1] = Some((0.7 * width, width));
    let band = |spans| Band {
        snow: Some(Snowfall {
            lies: false,
            bare: spans,
            ..SNOWFALL
        }),
        ..BAND
    };
    for seed in 0..60 {
        let plan = Plan::new(Kind::Fox, seed, &band(spans)).unwrap();
        for (_, figures) in crossing(&plan) {
            for figure in figures.iter().filter(|f| !f.moving) {
                let wide = figure.shape.size().0 as f32 * plan.pixel as f32;
                assert!(figure.x >= 0.3 * width && figure.x + wide <= 0.7 * width);
            }
        }
    }
    spans[0] = Some((0.0, 0.5 * width));
    spans[1] = Some((0.5 * width + 100.0, width));
    for seed in 0..20 {
        assert!(Plan::new(Kind::Fox, seed, &band(spans)).is_none());
    }
    // Which way it goes is the seed's: both ways, about as often.
    let rightward = (0..200)
        .filter(|seed| Plan::new(Kind::Fox, *seed, &BAND).unwrap().rightward)
        .count();
    assert!((70..=130).contains(&rightward), "{rightward}");
}

#[test]
fn the_fox_goes_into_the_bank_as_deep_as_it_is_and_throws_up_as_much_as_is_left_to_cover() {
    // In a bank as deep as it goes in, or deeper: all of that in the bank,
    // standing as high as the rest of the bank is, and only a rim of snow
    // over it.
    for depth in [7.0, 9.0, 12.4, 18.0] {
        let dive = dive(depth);
        assert_eq!(dive.into, SINKS, "{depth}");
        assert_eq!(dive.lift, depth.round() as usize - SINKS, "{depth}");
        assert_eq!(dive.heap, 1, "{depth}");
    }
    // Shallower, on the bottom edge, in the bank as far as it is deep,
    // and a heap over the rest: low for a row or two, up to its middle
    // for more. The heap reaches as far up the fox as the bank and it
    // together cover, whatever the depth.
    let at = |into, heap| Dive {
        into,
        lift: 0,
        heap,
    };
    assert_eq!(dive(6.0), at(6, 2));
    assert_eq!(dive(5.4), at(5, 2));
    assert_eq!(dive(4.0), at(4, 0));
    assert_eq!(dive(0.3), at(0, 0));
    let covers = |heap: usize| {
        let rows = art::PLUNGE.frames[heap];
        let top = rows.iter().position(|row| row.contains('w')).unwrap();
        art::PLUNGE.height - top
    };
    for tenth in 0..=200 {
        let dive = dive(tenth as f32 / 10.0);
        let short = SINKS - dive.into;
        assert!(covers(dive.heap) >= short, "{tenth}: {dive:?}");
        let deep = (tenth as f32 / 10.0).round() as usize;
        assert_eq!(dive.lift + dive.into, deep);
    }
    // Those rows of the fox that go into the bank are snow within their
    // outline: where a hollow of the bank leaves some of them bare, no red
    // shows under the heap. Over the bank its tail and its legs do.
    for frame in &art::FOX.frames[FOX_DIVE..FOX_SHAKE] {
        let (out, into) = frame.split_at(art::FOX.height - SINKS);
        let snow = |c: char| matches!(c, '.' | 'k' | 'w' | 'c');
        assert!(into.iter().all(|row| row.chars().all(snow)));
        for coat in ['R', 'g'] {
            assert!(out.iter().any(|row| row.contains(coat)));
        }
    }
    // Every heap is snow and nothing else, and none of them has a pixel
    // above the fox's middle.
    for frame in art::PLUNGE.frames {
        for (row, line) in frame.iter().enumerate() {
            assert!(line.chars().all(|c| matches!(c, '.' | 'w' | 'c')));
            assert!(row >= art::PLUNGE.height / 2 || !line.contains(['w', 'c']));
        }
    }
    // (Nothing that is not a number goes any way into anything.)
    assert_eq!(dive(f32::NAN), at(0, 0));
    assert_eq!(dive(f32::INFINITY), at(0, 0));
}

#[test]
fn the_snowball_rolls_across_without_stopping_growing_and_turning_as_it_goes() {
    for (viewport, room, scale) in [((2600, 1600), 72.0, 2.0), ((800, 600), 30.0, 1.0)] {
        let band = Band {
            viewport,
            room,
            scale,
            ..BAND
        };
        for seed in 0..20 {
            let plan = Plan::new(Kind::Snowball, seed, &band).unwrap();
            assert!(plan.lasts() <= SNOWBALL_FOR + 0.01);
            let (mut sizes, mut turns, mut frames) = (Vec::new(), 0, None);
            for (_, figures) in crossing(&plan) {
                let Some(ball) = figures.first() else {
                    continue;
                };
                assert_eq!(figures.len(), 1);
                assert!(!ball.stopped() && ball.shape == Shape::Snowball);
                let size = ball.frame / art::BALL_TURNS;
                if sizes.last() != Some(&size) {
                    sizes.push(size);
                }
                if frames.is_some_and(|frame| frame != ball.frame) {
                    turns += 1;
                }
                frames = Some(ball.frame);
            }
            // From its smallest to its largest, a size at a time, and
            // turning all the way.
            let all: Vec<usize> = (0..art::BALL_SIZES.len()).collect();
            assert_eq!(sizes, all, "{seed}");
            assert!(turns > 30, "{seed}: {turns}");
            // The pet hears of it half-way across.
            assert_eq!(plan.cues().len(), 1);
            assert_eq!(plan.cues()[0].1, Cue::Snowball);
        }
    }
    // Where too little snow lies, or none falls, there is none.
    assert!(Plan::new(Kind::Snowball, 1, &bare()).is_none());
    assert!(Plan::new(Kind::Snowball, 1, &Band { snow: None, ..BAND }).is_none());
}

#[test]
fn a_snowball_needs_a_proper_layer_which_no_ordinary_fall_leaves_and_a_storm_soon_does() {
    use crate::snow::drift::{self, Lie};
    // How deep the bank along the bottom is on the whole, as it is drawn,
    // when so much lies: in every window from the smallest band to the
    // largest.
    let mean = |lying: f64, room: usize| {
        let lie = Lie::along_the_bottom((2600, 1600), (4 * room + 1) as f32, 2.0).unwrap();
        let lump = drift::bank(lying, lie.deepest);
        let heights = lie.heights(|_| lump, &[]);
        heights.iter().map(|high| f32::from(*high)).sum::<f32>() / heights.len() as f32
    };
    for room in 15..=18 {
        // An ordinary fall, however heavy and however long: a line, under
        // the layer by far.
        for tenth in 0..=17 {
            let line = mean(f64::from(tenth) / 10.0, room);
            assert!(line < 0.6 * LAYER, "{room} {tenth}: {line}");
        }
        // The old bar, which a thin line was enough for.
        assert!(mean(0.3, room) >= 0.8);
        // A storm's snow, a minute or so in: the layer.
        assert!(mean(2.1, room) >= LAYER, "{room}");
        // And the fox's bank deeper than that again.
        assert!(mean(deep::DEEPLY, room) >= 2.0 * LAYER, "{room}");
    }
}

#[test]
fn a_snowball_due_where_too_little_snow_lies_does_not_come_and_is_not_queued() {
    let at = a_storm_with(&[Kind::Snowball]).ball.unwrap();
    let now = Instant::now();
    let mut turns = Turns::default();
    let mut runners = Runners::new(SEED, true);
    let band = snowing(at + 0.5, false);
    runners.tend_in_turn(now, None, None, &stage(Some(band)), &mut turns);
    assert!(!runners.busy());
    assert!(runners.booked.is_empty());
    assert!(!turns.waits(Act::Snowball));
    // Nor later, when snow lies: that moment is gone.
    let later = now + secs(1.0);
    let band = snowing(at + 1.5, true);
    runners.tend_in_turn(later, None, None, &stage(Some(band)), &mut turns);
    assert!(!runners.busy());
    // Where it lies, it comes.
    let mut runners = Runners::new(SEED, true);
    let mut turns = Turns::default();
    let band = snowing(at + 0.5, true);
    runners.tend_in_turn(now, None, None, &stage(Some(band)), &mut turns);
    assert_eq!(runners.under_way(), Some(Kind::Snowball));
    // One asked for by a step is not queued either.
    let mut runners = Runners::new(SEED, false);
    let mut turns = Turns::default();
    assert!(!runners.book(now, Kind::Snowball, 1, &bare(), &mut turns));
    assert!(!runners.busy() && runners.booked.is_empty() && !turns.waits(Act::Snowball));
    // And one that waited, if the snow has gone from under it by its
    // turn, does not set out: the queue sees it never did.
    let mut runners = Runners::new(SEED, false);
    let mut turns = Turns::default();
    turns.due(Act::Reindeer, now);
    assert!(runners.book(now, Kind::Snowball, 1, &BAND, &mut turns));
    assert!(turns.waits(Act::Snowball));
    turns.clear();
    turns.due(Act::Snowball, now);
    let then = now + secs(100.0);
    turns.tend(then, &facts(&runners));
    runners.tend_in_turn(then, None, None, &stage(Some(bare())), &mut turns);
    assert!(!runners.busy());
}

/// The first storm of weather 1 with a fox, or a snowball, or both (as
/// `kinds` says), as the visits of `SEED` have it.
fn a_storm_with(kinds: &[Kind]) -> deep::Storm {
    let mut fallen = 0.0;
    loop {
        let storm = deep::next(SEED, 1, fallen).unwrap();
        if kinds.iter().all(|kind| storm.of(*kind).is_some()) {
            return storm;
        }
        fallen = storm.plow + 1.0;
    }
}

/// The window while it snows so far in weather 1, a storm's bank deep all
/// along the bottom, or (`deep` false) no bank at all.
fn snowing(fallen: f64, deep: bool) -> Band {
    let band = if deep { BAND } else { bare() };
    let snow = band.snow.map(|snow| Snowfall { fallen, ..snow });
    Band { snow, ..band }
}

#[test]
fn the_fox_falls_due_by_the_snow_in_its_storms_deep_bank_once_and_never_by_the_clock() {
    let storm = a_storm_with(&[Kind::Fox]);
    let at = storm.fox.unwrap();
    let (from, to) = storm.deep.unwrap();
    assert!(from <= at && at < to && to <= storm.plow, "{storm:?}");
    let now = Instant::now();
    // Looked over for it only about its moment, and only where they come
    // by the clock and the snow.
    let runners = Runners::new(SEED, true);
    assert!(!runners.wanted(None, Some((1, at - 10.0))));
    assert!(runners.wanted(None, Some((1, at))));
    assert!(runners.wanted(None, Some((1, at + deep::LATE - 0.1))));
    assert!(!runners.wanted(None, Some((1, at + deep::LATE))));
    assert!(!runners.wanted(None, Some((2, at))) || deep::next(SEED, 2, at).unwrap().fox.is_some());
    assert!(!Runners::new(SEED, false).wanted(None, Some((1, at))));
    // At its moment it sets out at once, nothing else being on; and once.
    let mut runners = Runners::new(SEED, true);
    let mut turns = Turns::default();
    let tend = |runners: &mut Runners, turns: &mut Turns, since: f32, fallen: f64, deep: bool| {
        let then = now + secs(since);
        turns.tend(then, &facts(runners));
        runners.tend_in_turn(then, None, None, &stage(Some(snowing(fallen, deep))), turns);
        turns.settle(then, &facts(runners));
    };
    tend(&mut runners, &mut turns, 0.0, at - 1.0, true);
    assert!(!runners.busy());
    tend(&mut runners, &mut turns, 1.0, at + 0.2, true);
    assert_eq!(runners.under_way(), Some(Kind::Fox));
    runners.off(now + secs(1.5));
    tend(&mut runners, &mut turns, 1.6, at + 1.0, true);
    assert!(!runners.busy() && !turns.waits(Act::Fox));
    // A moment the snow was put past is missed, and not made up.
    let mut runners = Runners::new(SEED, true);
    let mut turns = Turns::default();
    tend(&mut runners, &mut turns, 0.0, at + deep::LATE + 1.0, true);
    assert!(!runners.busy() && !turns.waits(Act::Fox));
    // Where no storm's bank lies at its moment (a small window, the bank
    // cleared under it), it does not come and is not queued.
    let mut runners = Runners::new(SEED, true);
    let mut turns = Turns::default();
    tend(&mut runners, &mut turns, 0.0, at + 0.2, false);
    assert!(!runners.busy() && runners.booked.is_empty() && !turns.waits(Act::Fox));
    tend(&mut runners, &mut turns, 0.5, at + 1.0, true);
    assert!(!runners.busy());
    // One that waited its turn and finds the bank gone when it is let go
    // does not set out, and the queue goes on at once: no pause follows
    // what never came. One that finds it still deep comes.
    for deep in [false, true] {
        let mut runners = Runners::new(SEED, true);
        let mut turns = Turns::default();
        let mut on = Facts::default();
        on.on[Act::Reindeer.index()] = true;
        assert_eq!(turns.due(Act::Reindeer, now), Word::Go);
        turns.tend(now + secs(0.1), &on);
        let band = snowing(at + 0.2, true);
        runners.tend_in_turn(now + secs(0.1), None, None, &stage(Some(band)), &mut turns);
        assert!(!runners.busy() && turns.waits(Act::Fox));
        turns.tend(now + secs(15.0), &Facts::default());
        turns.rest(now + secs(15.0), 0.0);
        let then = now + secs(15.1);
        turns.tend(then, &Facts::default());
        let band = snowing(at + 30.0, deep);
        runners.tend_in_turn(then, None, None, &stage(Some(band)), &mut turns);
        turns.settle(then, &facts(&runners));
        assert!(!turns.waits(Act::Fox));
        if deep {
            assert_eq!(runners.under_way(), Some(Kind::Fox));
        } else {
            assert!(!runners.busy());
            assert_eq!(turns.due(Act::Elf, then + secs(0.1)), Word::Go);
        }
    }
    // A test's step finds the next fox and how far it is to have snowed.
    let mut runners = Runners::new(SEED, false);
    let fallen = runners.snow_due_in(Kind::Fox, (1, 0.0), 2.0).unwrap();
    assert_eq!(fallen, at - 2.0);
    assert!(runners.wanted(None, Some((1, at))));
}

#[test]
fn in_a_storm_with_both_the_fox_comes_first_and_the_snowball_after_it_each_once() {
    let storm = a_storm_with(&[Kind::Fox, Kind::Snowball]);
    let (fox, ball) = (storm.fox.unwrap(), storm.ball.unwrap());
    assert!(fox + deep::APART <= ball + 1e-9, "{storm:?}");
    let now = Instant::now();
    let tend = |runners: &mut Runners, turns: &mut Turns, since: f32, fallen: f64| {
        let then = now + secs(since);
        turns.tend(then, &facts(runners));
        runners.tend_in_turn(then, None, None, &stage(Some(snowing(fallen, true))), turns);
        turns.settle(then, &facts(runners));
    };
    // Nothing else on: the fox at its moment, the snowball at its own, and
    // each only once.
    let mut runners = Runners::new(SEED, true);
    let mut turns = Turns::default();
    tend(&mut runners, &mut turns, 0.0, fox + 0.2);
    assert_eq!(runners.under_way(), Some(Kind::Fox));
    // (Each put away, and the pause after it skipped.)
    runners.off(now + secs(1.0));
    tend(&mut runners, &mut turns, 2.0, fox + 5.0);
    assert!(!runners.busy());
    turns.clear();
    tend(&mut runners, &mut turns, 3.0, ball + 0.2);
    assert_eq!(runners.under_way(), Some(Kind::Snowball));
    runners.off(now + secs(4.0));
    tend(&mut runners, &mut turns, 5.0, ball + 5.0);
    turns.clear();
    tend(&mut runners, &mut turns, 6.0, ball + 8.0);
    assert!(!runners.busy() && runners.booked.is_empty());
    // Both waiting behind something else (the snow hurried on while the
    // reindeer was on): the fox is let go first, and the snowball after it.
    let mut runners = Runners::new(SEED, true);
    let mut turns = Turns::default();
    let mut on = Facts::default();
    on.on[Act::Reindeer.index()] = true;
    assert_eq!(turns.due(Act::Reindeer, now), Word::Go);
    for (since, fallen) in [(0.1, fox + 0.2), (0.2, ball + 0.2)] {
        let then = now + secs(since);
        turns.tend(then, &on);
        runners.tend_in_turn(
            then,
            None,
            None,
            &stage(Some(snowing(fallen, true))),
            &mut turns,
        );
    }
    assert!(turns.waits(Act::Fox) && turns.waits(Act::Snowball));
    turns.tend(now + secs(15.0), &Facts::default());
    turns.rest(now + secs(15.0), 0.0);
    tend(&mut runners, &mut turns, 15.1, ball + 10.0);
    assert_eq!(runners.under_way(), Some(Kind::Fox));
    assert!(turns.waits(Act::Snowball));
    // The diagnostics say which is next, and when.
    let runners = Runners::new(SEED, true);
    assert_eq!(runners.snow_in((1, fox - 3.0)), Some((3.0, Kind::Fox)));
    let next = runners.snow_in((1, fox + 1.0)).unwrap();
    assert_eq!(next.1, Kind::Snowball);
    assert!((next.0 - (ball - fox - 1.0)).abs() < 1e-6);
    let mut runners = Runners::new(SEED, false);
    let fallen = runners.snow_due_in(Kind::Snowball, (1, 0.0), 2.0).unwrap();
    assert!(fallen <= ball - 2.0);
}

#[test]
fn a_snowball_leaves_a_track_as_far_as_it_rolled_which_stays_and_fills() {
    let now = Instant::now();
    for seed in 0..8 {
        let mut runners = Runners::new(SEED, false);
        assert!(runners.start(now, Kind::Snowball, seed, &BAND, None));
        let rightward = runners.visit.as_ref().unwrap().plan.rightward;
        let plan = runners.visit.as_ref().unwrap().plan.clone();
        // As it rolls, the track reaches to where it touches the bottom,
        // from the side it came in at.
        let mut reached = 0.0;
        for step in 1..=10 {
            let since = step as f32 * 0.5;
            runners.tend(now + secs(since), None, None, &stage(Some(BAND)));
            let track = *runners.tracks().last().unwrap();
            assert_eq!((track.seed, track.moment), (SNOWFALL.seed, SNOWFALL.fallen));
            let contact = plan.contact(since).unwrap() / plan.width();
            let (edge, end) = if rightward {
                (track.from, track.to)
            } else {
                (1.0 - track.to, 1.0 - track.from)
            };
            assert_eq!(edge, 0.0, "{seed}");
            let rolled = if rightward { contact } else { 1.0 - contact };
            assert!(
                (end - rolled.clamp(0.0, 1.0)).abs() < 1e-4,
                "{seed} {since}"
            );
            assert!(end >= reached);
            reached = end;
        }
        assert!(reached > 0.2, "{seed}: {reached}");
        // Cut short (the window covered): the snowball is gone, nothing of
        // it is left to draw, and its track is as far as it got.
        runners.tend(now + secs(5.2), None, Some(Grounded::Unseen), &stage(None));
        assert!(!runners.busy() && runners.look(now + secs(5.2)).is_none());
        let track = *runners.tracks().last().unwrap();
        let end = if rightward {
            track.to
        } else {
            1.0 - track.from
        };
        assert_eq!(end, reached);
        // While it snows on, it stays; once what has fallen since is as
        // much as lies anywhere, it is forgotten; and so it is if the
        // weather is put back before it was made, or is another.
        let later = |fallen: f64, seed: u64| Band {
            snow: Some(Snowfall {
                seed,
                fallen,
                ..SNOWFALL
            }),
            ..BAND
        };
        let kept = |band: Band| {
            let mut runners = Runners::new(SEED, false);
            runners.tracks = vec![track];
            runners.tend(now, None, None, &stage(Some(band)));
            runners.tracks().len()
        };
        assert_eq!(kept(later(SNOWFALL.fallen + 600.0, 1)), 1);
        assert_eq!(kept(later(SNOWFALL.fallen + TRACK_KEPT - 1.0, 1)), 1);
        assert_eq!(kept(later(SNOWFALL.fallen + TRACK_KEPT + 1.0, 1)), 0);
        assert_eq!(kept(later(SNOWFALL.fallen - 10.0, 1)), 0);
        assert_eq!(kept(later(SNOWFALL.fallen + 10.0, 2)), 0);
    }
    // A whole crossing leaves a track all the way.
    let mut runners = Runners::new(SEED, false);
    assert!(runners.start(now, Kind::Snowball, 3, &BAND, None));
    let lasts = runners.visit.as_ref().unwrap().plan.lasts();
    let mut since = 0.0;
    while runners.busy() {
        since += 0.25;
        runners.tend(now + secs(since), None, None, &stage(Some(BAND)));
    }
    assert!(since <= lasts + 0.5);
    let track = runners.tracks()[0];
    assert_eq!((track.from, track.to), (0.0, 1.0));
    // In it lies what has fallen since, and no more: nothing at first,
    // more and more as it snows on (as where the plow has been), and in
    // the end as much as anywhere.
    let clock = |fallen: f64| crate::snow::Clock::at(1, fallen);
    let made = 2000.0;
    let track = |fallen: f64| crate::snow::drift::lying(&clock(fallen), made);
    let all = |fallen: f64| crate::snow::drift::lying(&clock(fallen), 0.0);
    assert_eq!(track(made), 0.0);
    assert!(track(made + 120.0) > 0.0);
    assert!(track(made + 600.0) > track(made + 120.0));
    let filled = made + TRACK_KEPT;
    assert!((track(filled) - all(filled)).abs() < 0.01 * all(filled));
}

#[test]
fn a_fox_cut_short_in_its_leap_goes_on_from_where_it_had_got_to() {
    // However far into its hunt it is when it must go on, it goes on from
    // where it was: never a jump forward of more than a step of its trot.
    let plan = (0..)
        .map(|seed| Plan::new(Kind::Fox, seed, &BAND).unwrap())
        .find(|plan| plan.stop.is_some())
        .unwrap();
    let (stop, p) = (plan.stop.unwrap(), plan.pixel as f32);
    let stops = stop / plan.speed;
    for tenth in 0..60 {
        let mut cut = plan.clone();
        cut.cut = Some(stops + tenth as f32 * 0.1);
        let mut was: Option<f32> = None;
        for (since, figures) in crossing(&cut) {
            let Some(fox) = figures.iter().find(|f| f.shape == Shape::Fox) else {
                was = None;
                continue;
            };
            if let Some(was) = was {
                let step = (fox.x - was).abs();
                assert!(step <= 3.0 * p, "{tenth} {since}: {was} to {}", fox.x);
            }
            was = Some(fox.x);
        }
        assert!(cut.lasts() <= plan.lasts() + 0.01);
    }
}
