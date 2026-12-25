//! Presents and cookies in one window: there are no more of the two together than
//! `MOST`; a present comes to rest where it would without any cookie, and a cookie
//! does what a present does, and gives way.

use std::time::Instant;

use super::air::tests::{
    Dice, PIXEL, SLEIGH, VIEW, WALL, all_well, clock, full, looks, meet, secs, tend, usual,
};
use super::*;
use crate::santa::{CROSSING, SEED, Santa, Way as Flown, same::span_of};

fn leaving(design: usize, from: (f32, f32), aim: Aim, at: Instant) -> Leaving {
    Leaving {
        design,
        from,
        sleigh: SLEIGH,
        at,
        sure: false,
        aim,
        baked: None,
    }
}

/// A place it is let go at and an aim, by chance.
fn thrown(dice: &mut Dice, design: usize, view: (f32, f32), at: Instant) -> Leaving {
    let from = (
        dice.between(0.15, 0.8) * view.0,
        dice.between(0.25, 0.8) * view.1,
    );
    let aim = Aim {
        floats: dice.roll() < 0.67,
        on: dice.roll(),
        down: dice.roll(),
    };
    leaving(design, from, aim, at)
}

fn only(looks: Vec<Look>, kind: Kind) -> Vec<Look> {
    looks
        .into_iter()
        .filter(|look| look.kind() == kind)
        .collect()
}

/// A window of one size or another, by which round it is.
fn some_window(round: usize) -> Ground {
    let view = [VIEW, (1800.0, 1100.0), (3200.0, 1900.0), (1400.0, 840.0)][round % 4];
    if round.is_multiple_of(3) {
        full(view)
    } else {
        usual(view)
    }
}

#[test]
fn every_present_is_where_and_as_it_would_be_if_there_were_no_cookies() {
    let now = Instant::now();
    let mut dice = Dice(20_251_224);
    let (mut moved, mut taken) = (0, 0);
    for round in 0..60 {
        let ground = some_window(round);
        let (mut with, mut without) = (Present::default(), Present::default());
        let mut at = now;
        for nth in 0..10 {
            // (Two cookies and a present, and all of them gone before the next:
            // as many as there may be.)
            for more in 0..2 {
                let cookie = thrown(&mut dice, of_cookie(round + nth + more), ground.view, at);
                let cookie_there = with.count(Kind::Cookie);
                let came = with.let_go(cookie, clock(now, at), &ground, PIXEL, None);
                assert_eq!(with.count(Kind::Cookie), cookie_there + usize::from(came));
            }
            tend(&mut with, &ground, now, at + secs(1.2));
            tend(&mut without, &ground, now, at + secs(1.2));
            let present = thrown(&mut dice, nth % DESIGNS, ground.view, at + secs(1.2));
            // (On some days one is sure to come, and is let go elsewhere for
            // that.)
            let present = Leaving {
                sure: round % 2 == 0,
                ..present
            };
            let wall = clock(now, at + secs(1.2));
            let before = only(looks(&with, &ground, now, at + secs(1.2)), Kind::Cookie);
            let comes = with.let_go(present, wall, &ground, PIXEL, None);
            assert_eq!(comes, without.let_go(present, wall, &ground, PIXEL, None));
            taken += usize::from(comes);
            let after = only(looks(&with, &ground, now, at + secs(1.2)), Kind::Cookie);
            // A cookie that makes way starts from where it was.
            assert_eq!(before.len(), after.len());
            for (a, b) in before.iter().zip(&after) {
                assert!(
                    (a.x - b.x).abs() <= 2.0 && (a.y - b.y).abs() <= 2.0,
                    "{a:?} {b:?}"
                );
            }
            for after in [1.5, 2.6, 4.0, 9.0, 60.0] {
                tend(&mut with, &ground, now, at + secs(after));
                tend(&mut without, &ground, now, at + secs(after));
                let own = only(looks(&with, &ground, now, at + secs(after)), Kind::Present);
                assert_eq!(own, looks(&without, &ground, now, at + secs(after)));
                all_well(&with, &ground, after > 4.0);
            }
            moved += with
                .gifts
                .iter()
                .filter(|gift| gift.aside.is_some())
                .count();
            at += STAYS + secs(20.0);
            tend(&mut with, &ground, now, at);
            tend(&mut without, &ground, now, at);
        }
    }
    // (It did come to that: some cookies had to move over.)
    assert!(taken > 250 && moved > 20, "{taken} {moved}");
}

#[test]
fn a_cookie_that_moves_over_goes_a_little_way_smoothly_and_stays_there() {
    let now = Instant::now();
    let mut dice = Dice(77);
    let mut slid = 0;
    for round in 0..120 {
        let ground = usual(VIEW);
        let mut present = Present::default();
        let cookie = thrown(&mut dice, of_cookie(round), VIEW, now);
        // The present comes while the cookie is in the air still, or lies.
        let later = [1.2, 2.0, 30.0][round % 3];
        if !present.let_go(cookie, WALL, &ground, PIXEL, None) {
            continue;
        }
        tend(&mut present, &ground, now, now + secs(later));
        let (home, share) = present.gifts[0].rests(&ground);
        let place = ground.place(home, share, of_cookie(round), PIXEL).unwrap();
        // It is let go just where the cookie will be, or is.
        let foot = stands_at(place, PIXEL);
        let aim = Aim {
            floats: matches!(home, Home::Air(..)),
            on: 0.0,
            down: 0.0,
        };
        let from = (foot.0 - 20.0 * SLEIGH as f32, foot.1 + 0.06 * VIEW.1);
        let gift = leaving(round % DESIGNS, from, aim, now + secs(later));
        assert!(present.let_go(gift, clock(now, gift.at), &ground, PIXEL, None));
        let cookies = |present: &Present, at: Instant| {
            only(looks(present, &ground, now, at), Kind::Cookie)[0]
        };
        let mut last = cookies(&present, gift.at);
        let moves = present.gifts[1].aside.is_some();
        slid += usize::from(moves);
        for step in 1..=70 {
            let at = gift.at + secs(f64::from(step) * 0.016);
            let next = tend(&mut present, &ground, now, at);
            assert!(!moves || step > 42 || next == Next::Flying);
            let look = cookies(&present, at);
            let far = (look.x - last.x).hypot(look.y - last.y);
            assert!(far < 60.0, "{round} {step}: {last:?} {look:?}");
            last = look;
        }
        tend(&mut present, &ground, now, gift.at + secs(20.0));
        all_well(&present, &ground, true);
        // Not across the window, where there is room by it; and there it is
        // still when the present has gone.
        let look = cookies(&present, gift.at + secs(20.0));
        let off = (look.x - place.0).hypot(look.y - place.1);
        assert!(off < 60.0 * 4.0 * 1.5, "{round}: {off}");
        present.gifts.remove(0);
        tend(&mut present, &ground, now, gift.at + secs(21.0));
        let still = cookies(&present, gift.at + secs(21.0));
        assert_eq!(still.x, look.x, "{round}");
        // In a window of another size it goes by its own place again, and is
        // back in the old one.
        let larger = usual((3000.0, 1800.0));
        tend(&mut present, &larger, now, gift.at + secs(22.0));
        let (own, _) = present.gifts[0].rests(&larger);
        assert_eq!(own, present.gifts[0].home);
        tend(&mut present, &ground, now, gift.at + secs(23.0));
        assert_eq!(cookies(&present, gift.at + secs(23.0)).x, look.x);
    }
    assert!(slid > 40, "{slid}");
}

#[test]
fn three_may_be_about_at_once_presents_and_cookies_together() {
    let now = Instant::now();
    let ground = usual(VIEW);
    assert_eq!(MOST, 3);
    // Whichever comes first, and however many of each.
    for cookies in 0..=MOST {
        for cookies_first in [false, true] {
            let mut present = Present::default();
            let mut dice = Dice(5 + cookies as u64);
            let mut at = now;
            for nth in 0..MOST + 3 {
                let baked = match cookies_first {
                    true => nth < cookies,
                    false => nth >= MOST - cookies,
                };
                let design = if baked { of_cookie(nth) } else { nth % DESIGNS };
                // (Until one finds a place: it is not sure to.)
                let came = (0..30).any(|_| {
                    let one = thrown(&mut dice, design, VIEW, at);
                    present.let_go(one, clock(now, at), &ground, PIXEL, None)
                });
                assert_eq!(came, nth < MOST, "{cookies} {nth}");
                assert_eq!(present.each().count(), MOST.min(nth + 1));
                at += secs(10.0);
                tend(&mut present, &ground, now, at);
            }
            assert_eq!(present.count(Kind::Cookie), cookies);
            assert_eq!(present.count(Kind::Present), MOST - cookies);
            assert_eq!(looks(&present, &ground, now, at).len(), MOST);
            all_well(&present, &ground, true);
            // One of them opened and gone, the next comes, of either kind.
            let first = looks(&present, &ground, now, at)[0];
            assert!(present.open(at, &first, None));
            at += secs(10.0);
            tend(&mut present, &ground, now, at);
            assert_eq!(present.each().count(), MOST - 1);
            let design = if cookies_first { 1 } else { of_cookie(7) };
            assert!((0..30).any(|_| {
                let one = thrown(&mut dice, design, VIEW, at);
                present.let_go(one, clock(now, at), &ground, PIXEL, None)
            }));
        }
    }
    // Each is told of with its own kind, and taking the one away leaves the other.
    let mut present = Present::default();
    present.rest(now, WALL, 0, Home::Floor, 0.2);
    present.rest(now, WALL, of_cookie(0), Home::Floor, 0.6);
    let line = |kind: Kind| present.describe(kind, (now, WALL), None, &ground, Some(PIXEL), 2.0);
    assert!(line(Kind::Present).starts_with("present: "));
    assert!(line(Kind::Cookie).contains("gingerbread-man on="));
    present.clear(Kind::Cookie);
    let counts = (present.count(Kind::Cookie), present.count(Kind::Present));
    assert_eq!(counts, (0, 1));
}

/// One out of sight, on the window of a session that is not up, does not keep the
/// next from coming; it goes only when there would be more than there may be.
#[test]
fn what_is_out_of_sight_gives_way_to_what_comes_of_either_kind() {
    let now = Instant::now();
    let ground = usual(VIEW);
    let mut present = Present::default();
    present.rest(now, WALL, 1, Home::Window(99), 0.5);
    let mut hidden = ground.clone();
    hidden.sessions.push(99);
    let mut dice = Dice(9);
    let mut at = now;
    for (nth, design) in [of_cookie(1), 2, of_cookie(3)].into_iter().enumerate() {
        assert!((0..30).any(|_| {
            let one = thrown(&mut dice, design, VIEW, at);
            present.let_go(one, clock(now, at), &hidden, PIXEL, None)
        }));
        at += secs(10.0);
        tend(&mut present, &hidden, now, at);
        // The third has its place.
        let there = present
            .gifts
            .iter()
            .any(|gift| gift.home == Home::Window(99));
        assert_eq!(there, nth < MOST - 1, "{nth}");
        assert_eq!(present.each().count(), MOST.min(nth + 2));
    }
    assert_eq!(looks(&present, &hidden, now, at).len(), MOST);
    // Of two out of sight the one that has lain there longer goes, though it is a
    // cookie and the other a present.
    let mut present = Present::default();
    let later = now + secs(1800.0);
    present.rest(now, WALL, of_cookie(4), Home::Window(99), 0.2);
    present.rest(later, clock(now, later), 1, Home::Window(99), 0.7);
    let mut at = later + secs(30.0);
    for design in [2, of_cookie(6)] {
        assert!((0..30).any(|_| {
            let one = thrown(&mut dice, design, VIEW, at);
            present.let_go(one, clock(now, at), &hidden, PIXEL, None)
        }));
        at += secs(10.0);
        tend(&mut present, &hidden, now, at);
    }
    let left: Vec<usize> = present.gifts.iter().map(|gift| gift.design).collect();
    assert_eq!(left, [1, 2, of_cookie(6)]);
}

#[test]
fn a_cookie_lies_thirty_two_minutes_and_asks_for_no_more_frames_than_a_present() {
    let ground = usual(VIEW);
    let mut wakes = Vec::new();
    for design in [0, of_cookie(3)] {
        for floats in [false, true] {
            let now = Instant::now();
            let mut woken = 0;
            for nth in 0..6 {
                let mut present = Present {
                    given: nth,
                    baked: nth,
                    ..Present::default()
                };
                let home = if floats {
                    ground.air((1200.0, 900.0), design, PIXEL).unwrap()
                } else {
                    Home::Floor
                };
                present.rest(now, WALL, design, home, 0.6);
                let mut at = now;
                while at < now + secs(300.0) {
                    woken += 1;
                    at = match tend(&mut present, &ground, now, at) {
                        Next::At(next) => next.max(at + secs(0.001)),
                        next => panic!("{next:?}"),
                    };
                }
                // Gone after its thirty-two minutes, by the last of which it fades.
                let gone = |present: &mut Present, after: f64| {
                    tend(present, &ground, now, now + secs(after));
                    looks(present, &ground, now, now + secs(after)).is_empty()
                };
                assert!(!gone(&mut present, 1919.0));
                assert!(gone(&mut present, 1920.5));
                assert!(!present.lies());
            }
            wakes.push(f64::from(woken) / 1800.0);
        }
    }
    // (Of a present, so many a second on an edge and in the air.)
    assert!((wakes[2] / wakes[0] - 1.0).abs() < 0.08, "{wakes:?}");
    assert!((wakes[3] / wakes[1] - 1.0).abs() < 0.08, "{wakes:?}");
}

#[test]
fn a_cookie_goes_with_the_season_and_with_the_window_it_was_on() {
    let now = Instant::now();
    let mut ground = usual(VIEW);
    let lies = |home: Home| {
        let mut present = Present::default();
        present.rest(now, WALL, of_cookie(1), home, 0.5);
        present
    };
    for why in [Grounded::Season, Grounded::Off] {
        let mut present = lies(Home::Floor);
        let next = present.tend(now, WALL, Some(why), &ground, Some(PIXEL), 2.0);
        assert_eq!(next, Next::Nothing);
        assert!(!present.lies());
    }
    let mut present = lies(Home::Window(1));
    present.follow(1, 2);
    ground.sessions = vec![2];
    tend(&mut present, &ground, now, now);
    assert!(present.lies());
    ground.sessions = Vec::new();
    tend(&mut present, &ground, now, now);
    assert!(!present.lies());
}

/// The whole of Christmas Eve and Christmas Day of three years, each flight as
/// the clock has it, in a window with a good deal in it and in one written full,
/// with some of what comes left for its thirty-two minutes and some opened.
#[test]
fn through_the_eve_and_the_day_each_flight_brings_one_thing_and_nothing_is_on_anything() {
    let now = Instant::now();
    let mut dice = Dice(24_12);
    let mut santa = Santa::new(SEED, true);
    let (mut presents, mut cookies, mut kept, mut lost) = (0, 0, 0, 0);
    let mut most = 0;
    // (Midnight at the start of the Eve of 2026, 2027 and 2028.)
    for (year, eve) in [1_798_070_400i64, 1_829_606_400, 1_861_228_800]
        .into_iter()
        .enumerate()
    {
        let ground = [usual(VIEW), full(VIEW), usual((2000.0, 1200.0))][year].clone();
        let size = (ground.view.0 as u32, ground.view.1 as u32);
        let sleighs = crate::santa::pixel(size, 2.0).unwrap();
        let mut present = Present::default();
        for hour in (0..48).map(|hour| eve + hour * 3600) {
            let span = span_of(hour).unwrap();
            assert!(span.best());
            santa.set_span(Some(span));
            for (which, at) in santa.flights(hour) {
                let set_out = (hour - eve) as f64 + at;
                let key = santa.flight_of(hour, which);
                let way = Flown::of(SEED, key.0, key.1);
                // Every flight has one thing to let go, and lets it go.
                let load = santa.load_of(hour, which).unwrap();
                let at = now + secs(set_out + f64::from(CROSSING.as_secs_f32() * load.along()));
                tend(&mut present, &ground, now, at);
                let sleigh = way.place(load.along(), size, sleighs);
                let leaving = Leaving {
                    sure: true,
                    ..load.leaving(sleigh, sleighs, at)
                };
                let before = present.each().count();
                let came = present.let_go(leaving, clock(now, at), &ground, PIXEL, None);
                assert_eq!(present.each().count(), before + usize::from(came));
                // (It keeps the next while three are there.)
                assert!(!came || before < MOST, "{hour} {which}: {before}");
                match (came, Kind::of(leaving.design)) {
                    (true, Kind::Cookie) => cookies += 1,
                    (true, _) => presents += 1,
                    (false, _) if before == MOST => kept += 1,
                    (false, _) => lost += 1,
                }
                all_well(&present, &ground, false);
                // Landed, or stopped: all in their places, over nothing they
                // should not be.
                let at = now + secs(set_out + 20.0);
                tend(&mut present, &ground, now, at);
                all_well(&present, &ground, true);
                let seen = looks(&present, &ground, now, at);
                for (index, look) in seen.iter().enumerate() {
                    assert!(!look.over);
                    let own = look.bounds();
                    assert!(
                        seen[..index]
                            .iter()
                            .all(|other| !meet(&own, &other.bounds()))
                    );
                }
                assert_eq!(seen.len(), present.gifts.len());
                most = most.max(present.gifts.len());
                // One or another is opened before the next flight.
                if dice.roll() < 0.5 {
                    let which = seen[(dice.roll() * seen.len() as f32) as usize];
                    assert!(present.open(at, &which, None));
                    tend(&mut present, &ground, now, at + secs(1.0));
                    assert!(present.each().any(|one| one == which.of));
                    tend(&mut present, &ground, now, at + secs(6.0));
                    assert!(present.each().all(|one| one != which.of));
                }
            }
        }
    }
    assert_eq!(presents + cookies + kept + lost, 3 * 2 * 288);
    // Hardly ever is there no place for one, with fewer than three there.
    assert!(
        lost * 100 < presents + cookies,
        "{lost} of {presents} and {cookies}"
    );
    let share = f64::from(cookies) / f64::from(presents + cookies);
    assert!((0.31..=0.41).contains(&share), "{cookies} {presents}");
    assert_eq!(most, MOST);
}
