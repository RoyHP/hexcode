use super::super::{Kind, LATE, Perching, SEED, frame_size as size_of, longest, moments};
use super::*;
use crate::santa::present::Ground;
use crate::turns::{Act as Turn, Facts, Turns};
use std::time::Duration;

/// A window of 1300 by 800 points at two pixels to a point, where its
/// pixels are four of the screen's.
const VIEW: (u32, u32) = (2600, 1600);
const PIXEL: u32 = 4;
/// An hour of the clock, some time in 2027.
const HOUR: i64 = 1_800_000_000;
/// The top edge of the session's window.
const EDGE: f32 = 118.0;

fn block(from: (f32, f32), to: (f32, f32)) -> Block {
    Block { from, to }
}

fn meet(a: &Block, b: &Block) -> bool {
    a.from.0 < b.to.0 && b.from.0 < a.to.0 && a.from.1 < b.to.1 && b.from.1 < a.to.1
}

fn secs(secs: f32) -> Duration {
    Duration::from_secs_f32(secs)
}

/// The window with one session up, as a frame finds it: the window's own
/// buttons, the session's window with its title at the left above it, its
/// tags at the right and its close button on its corner. (The labels are
/// the last three of what is taken.)
fn one_window() -> Around {
    Around {
        ground: Ground {
            ledges: vec![
                Ledge {
                    home: Home::Window(1),
                    y: EDGE,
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
                block((400.0, EDGE), (2560.0, 1536.0)),
                block((410.0, 74.0), (620.0, 104.0)),
                block((2538.0, 96.0), (2582.0, 140.0)),
                block((1900.0, 74.0), (2510.0, 104.0)),
            ],
            lain_on: vec![],
            sessions: vec![1],
            ..Default::default()
        },
        passing: vec![],
        covers: vec![],
        viewport: VIEW,
    }
}

/// Visits as they come with it always this hour of the day.
fn perching(hour_of_day: u32) -> Perching {
    let mut perching = Perching::new(SEED);
    perching.tell_hour(Some(hour_of_day));
    perching.saw(one_window(), PIXEL);
    perching
}

/// The owl sent now, as a seed has it.
fn sent(seed: u64) -> Perching {
    let mut perching = perching(22);
    perching
        .send(Instant::now(), Who::Owl, seed, PIXEL, (None, None))
        .unwrap();
    perching
}

fn owl(perching: &Perching) -> &Owl {
    perching.owl.as_ref().unwrap()
}

/// What it looks like so many seconds into its visit.
fn at(owl: &Owl, around: &Around, time: f32) -> Option<Look> {
    owl.look(owl.kept.began + secs(time), around, PIXEL)
}

// ---- when it comes ----

/// How far into its day, by a clock `ahead` seconds ahead of Greenwich, a
/// moment so far into an hour of the clock is, in seconds.
fn local(hour: i64, at: f64, ahead: i64) -> f64 {
    (hour as f64 + at + ahead as f64).rem_euclid(86_400.0)
}

/// Clocks a whole number of hours off Greenwich, and half an hour and
/// three quarters off: India, Nepal, Newfoundland.
const AHEAD: [i64; 6] = [0, 3600, -5 * 3600, 19_800, 20_700, -12_600];

#[test]
fn it_comes_only_after_dark_once_an_hour_and_always_at_the_same_moment() {
    for hour_of_day in 0..24 {
        let dark = !(DAWN..DUSK).contains(&hour_of_day);
        assert_eq!(super::dark(hour_of_day), dark, "{hour_of_day}");
        for count in 0..50 {
            let moment = owl_moment_told(SEED, HOUR + count * 3600, hour_of_day);
            assert_eq!(moment.is_some(), dark);
        }
    }
    for ahead in AHEAD {
        for count in 0..200 {
            let hour = HOUR + count * 3600;
            let moment = owl_moment(SEED, hour, ahead);
            assert_eq!(moment, owl_moment(SEED, hour, ahead));
            if let Some(moment) = moment {
                assert_eq!(moment.who, Who::Owl);
                assert!((0.0..3600.0).contains(&moment.at), "{moment:?}");
            }
        }
    }
    // Over many nights: once in nearly every hour of the night, at any
    // time of the hour, every quarter of it as likely as another; none by
    // day.
    let mut quarters = [0usize; 4];
    let (mut nights, mut days) = (0, 0);
    for count in 0..24_000 {
        match owl_moment(SEED, HOUR + count * 3600, 0) {
            Some(moment) => {
                nights += 1;
                quarters[(moment.at / 900.0) as usize] += 1;
            }
            None => days += 1,
        }
    }
    assert_eq!((nights, days), (14_000, 10_000));
    for count in quarters {
        assert!((3_300..=3_700).contains(&count), "{quarters:?}");
    }
    // (`HOUR` is eight in the morning at Greenwich: ten in the evening is
    // fourteen hours on.)
    let night = HOUR + 14 * 3600;
    assert!(owl_moment(SEED, night, 0).is_some());
    assert_ne!(owl_moment(SEED, night, 0), owl_moment(SEED + 1, night, 0));
}

#[test]
fn after_dark_is_from_five_to_seven_by_the_clock_at_its_own_moment_in_any_time_zone() {
    for ahead in AHEAD {
        // Hours of the clock as Greenwich has them, and as the clock
        // itself does (half past and a quarter to, in some places).
        for aligned in [0, ahead.rem_euclid(3600)] {
            let (mut evening, mut morning, mut night) = (0, 0, 0);
            for count in 0..20_000 {
                let hour = HOUR - HOUR.rem_euclid(3600) - aligned + count * 3600;
                let Some(moment) = owl_moment(SEED, hour, ahead) else {
                    // Not after dark: its moment, had it one, is by day.
                    let at = local(hour, owl_at(SEED, hour), ahead);
                    assert!((7.0 * 3600.0..17.0 * 3600.0).contains(&at), "{ahead}");
                    continue;
                };
                let at = local(hour, moment.at, ahead);
                // Never by day, to the second.
                assert!(
                    !(7.0 * 3600.0..17.0 * 3600.0).contains(&at),
                    "{ahead} {aligned}: {at}"
                );
                night += 1;
                // And right up to the edges: in the first half hour of the
                // night, and in its last.
                evening += usize::from((17.0 * 3600.0..17.5 * 3600.0).contains(&at));
                morning += usize::from((6.5 * 3600.0..7.0 * 3600.0).contains(&at));
            }
            assert!(evening > 0 && morning > 0, "{ahead} {aligned}");
            // About once an hour of the night: fourteen hours in the day.
            let share = night as f64 / 20_000.0;
            assert!((0.56..=0.61).contains(&share), "{ahead} {aligned}: {share}");
        }
    }
}

#[test]
fn its_moment_is_drawn_from_a_number_no_other_visitor_draws_for() {
    // What the bird's and the elf's moments are drawn from: how many come,
    // which stretch of the hour each has, when in it, and the seed of each.
    let mut taken: Vec<u64> = (1..=4).collect();
    taken.extend((0..SLOTS as u64).map(|index| 10 + index));
    taken.extend((0..SLOTS as u64).map(|slot| 30 + slot));
    taken.extend((0..=SLOTS as u64).map(|slot| 200 + slot));
    assert!(!taken.contains(&SALT), "{SALT}");
    // So its moment is never one of theirs, in any hour.
    for count in 0..5_000 {
        let hour = HOUR + count * 3600;
        let at = owl_at(SEED, hour);
        for slot in 0..SLOTS as u64 {
            let theirs = chance(SEED, hour, 30 + slot);
            assert_ne!(at / 3600.0, theirs, "{count} {slot}");
        }
    }
}

#[test]
fn by_the_clock_it_is_among_the_visits_of_an_hour_of_the_night_and_never_of_the_day() {
    for (hour_of_day, owls) in [(12, 0), (7, 0), (16, 0), (17, 1), (22, 1), (6, 1)] {
        let perching = perching(hour_of_day);
        for count in 0..100 {
            let hour = HOUR + count * 3600;
            let visits = perching.moments_in(hour);
            let owl = visits.iter().filter(|moment| moment.who == Who::Owl);
            assert_eq!(owl.count(), owls, "{hour_of_day}");
            // The bird's and the elf's are as they were, and all of them
            // in order, the earliest first.
            let others: Vec<Moment> = visits
                .iter()
                .filter(|moment| moment.who != Who::Owl)
                .copied()
                .collect();
            assert_eq!(others, moments(SEED, hour));
            assert!(visits.windows(2).all(|pair| pair[0].at <= pair[1].at));
        }
    }
    // Asked again, the same; and what it is worked out from is its own.
    let perching = perching(23);
    let seed = |perching: &Perching| {
        let visits = perching.moments_in(HOUR);
        let owl = visits.iter().find(|moment| moment.who == Who::Owl).unwrap();
        owl.seed(SEED, HOUR)
    };
    assert_eq!(seed(&perching), seed(&self::perching(23)));
    let others: Vec<u64> = moments(SEED, HOUR)
        .iter()
        .map(|moment| moment.seed(SEED, HOUR))
        .collect();
    assert!(!others.contains(&seed(&perching)));
}

// ---- the act ----

#[test]
fn it_glides_in_lands_on_its_edge_sits_and_glides_off_and_never_over_the_window() {
    let around = one_window();
    for seed in 0..40 {
        let perching = sent(seed);
        let owl = owl(&perching);
        assert!((STAYS.0..=STAYS.1).contains(&owl.stays));
        assert!((GLIDES.0..=GLIDES.1).contains(&owl.glides));
        let length = owl.length(&around, PIXEL);
        let mut poses = Vec::new();
        let mut time = 0.0;
        while time < length + 0.5 {
            let look = at(owl, &around, time);
            if let Some(look) = look {
                // It is never over the window it sits on: in the air it
                // keeps above the windows' tops, and sitting its feet are
                // on the edge.
                let bounds = look.bounds();
                assert!(bounds.to.1 <= EDGE + PIXEL as f32, "{seed} {time} {look:?}");
                if look.pose == "sitting" {
                    assert_eq!(bounds.to.1, EDGE, "{seed}");
                    assert_eq!(look.frame, art::SIT);
                }
                if poses.last() != Some(&look.pose) {
                    poses.push(look.pose);
                }
            }
            time += 1.0 / 30.0;
        }
        // In from out of sight, down, settled, sitting, and away out of
        // sight again.
        assert!(at(owl, &around, length + 0.1).is_none());
        let first = at(owl, &around, 0.0).unwrap();
        assert!(!in_view(&first, VIEW), "{seed}");
        assert_eq!(&poses[..3], ["gliding in", "landing", "settling"]);
        assert_eq!(poses[3], "sitting");
        assert!(poses.contains(&"turning its head right round"));
        assert!(poses.contains(&"blinking"));
        assert_eq!(&poses[poses.len() - 2..], ["taking off", "gliding off"]);
    }
}

#[test]
fn it_glides_without_flapping_but_for_one_slow_beat_and_its_picture_never_jumps() {
    let around = one_window();
    let perching = sent(5);
    let owl = owl(&perching);
    let mut beats = 0;
    let mut last: Option<Look> = None;
    let mut time = 0.0;
    while time < owl.glides {
        let look = at(owl, &around, time).unwrap();
        if look.frame == art::BEAT && last.is_none_or(|last| last.frame != art::BEAT) {
            beats += 1;
        }
        assert!([art::GLIDE, art::BEAT].contains(&look.frame));
        // It moves smoothly: never more than a little from one frame of
        // the screen to the next, at sixty a second.
        if let Some(last) = last {
            let moved = (look.x - last.x).hypot(look.y - last.y);
            assert!(moved < 30.0, "{time}: {moved}");
        }
        last = Some(look);
        time += 1.0 / 60.0;
    }
    assert_eq!(beats, 1);
    // Nor does its head, as it comes down out of the air, and as it springs
    // up into it.
    let eyes = |look: &Look| {
        let rows = art::OWL[look.frame];
        let (mut sum, mut count) = ((0.0, 0.0), 0.0);
        for (y, row) in rows.iter().enumerate() {
            for (x, c) in row.chars().enumerate() {
                if c == 'y' {
                    let x = if look.mirrored { row.len() - 1 - x } else { x };
                    sum = (sum.0 + x as f32 + 0.5, sum.1 + y as f32 + 0.5);
                    count += 1.0;
                }
            }
        }
        let size = PIXEL as f32;
        (look.x + sum.0 / count * size, look.y + sum.1 / count * size)
    };
    let switch = |from: f32, to: f32, pictures: [usize; 2]| {
        let (a, b) = (
            at(owl, &around, from).unwrap(),
            at(owl, &around, to).unwrap(),
        );
        assert_eq!([a.frame, b.frame], pictures);
        let moved = distance(eyes(&a), eyes(&b)) / PIXEL as f32;
        assert!(moved < 3.0, "{pictures:?}: {moved}");
    };
    let glides = owl.glides;
    switch(glides - 0.001, glides + 0.001, [art::GLIDE, art::FLARE]);
    let leaves = owl.lands() + owl.stays;
    switch(leaves - 0.001, leaves + 0.001, [art::SIT, art::LIFT]);
    // From the air to its seat the point it is placed by does not jump.
    let path = owl.approach(&around, PIXEL);
    let (end, ..) = owl.coming(&path, owl.glides - 0.001);
    let (down, ..) = owl.coming(&path, owl.glides + 0.001);
    assert!(distance(end, down) < 2.0);
    let (landed, ..) = owl.coming(&path, owl.glides + DROPS + 0.001);
    assert_eq!(landed, path.seat);
}

#[test]
fn none_of_it_is_cut_off_by_the_top_of_the_window_as_it_comes_and_goes() {
    // How many rows of its picture that have anything in them are above the
    // top of the window.
    let cut = |look: &Look| {
        let rows = art::OWL[look.frame];
        let drawn = |row: &&str| row.contains(|c| c != '.');
        let blank = rows.iter().position(drawn).unwrap();
        (-look.y / look.pixel as f32 - blank as f32).max(0.0)
    };
    // The most of it that is, over every way in and out that forty seeds
    // give, its edge so many of its pixels down the window, at one pixel to
    // a point and at two: in the air, going when it means to and startled.
    let most = |edge: f32| -> f32 {
        let mut most = 0.0f32;
        for pixel in [2, 4] {
            let mut around = one_window();
            around.ground.ledges[0].y = edge * pixel as f32;
            around.ground.taken.clear();
            for seed in 0..40 {
                let place = 500.0 + 45.0 * seed as f32;
                let ledge = around.ground.ledges[0];
                let now = Instant::now();
                let mut owl = Owl::new(seed, &ledge, place, now, None, &around, pixel);
                let leaves = owl.lands() + owl.stays;
                for startled in [false, true] {
                    if startled {
                        let from = owl.seat_was();
                        let leave = Leave::new(leaves, from, 1.0, true, &around, pixel);
                        owl.off = Some(leave);
                    }
                    let ways = [(0.0, owl.lands()), (leaves, owl.length(&around, pixel))];
                    for (from, to) in ways {
                        for step in 0..((to - from) * 60.0) as usize {
                            let time = from + step as f32 / 60.0;
                            let now = owl.kept.began + secs(time);
                            if let Some(look) = owl.look(now, &around, pixel) {
                                most = most.max(cut(&look));
                            }
                        }
                    }
                }
            }
        }
        most
    };
    // None of it, over a window whose top edge is where the first one's is,
    // or lower down.
    for edge in [EDGE / PIXEL as f32, 24.0, 40.0, 120.0, 300.0] {
        assert_eq!(most(edge), 0.0, "{edge}");
    }
    // Over one as near the top as it still sits on, no more than the tips
    // of its wings.
    assert!(most(SEAT.1) <= 3.0, "{}", most(SEAT.1));
}

#[test]
fn sitting_it_blinks_slowly_and_turns_its_head_right_round_at_least_once() {
    for seed in 0..500 {
        let perching = sent(seed);
        let owl = owl(&perching);
        let rounds = owl
            .acts
            .iter()
            .filter(|(_, does)| matches!(does, Does::Round(_)))
            .count();
        assert!(rounds >= 1, "{seed}");
        assert!(owl.acts.iter().any(|(_, does)| *does == Does::Blink));
        // One thing at a time, all within its stay.
        for pair in owl.acts.windows(2) {
            assert!(pair[0].0 + pair[0].1.lasts() < pair[1].0, "{seed}");
        }
        let (at, does) = owl.acts.last().unwrap();
        assert!(at + does.lasts() <= owl.stays, "{seed}");
    }
    // A blink: half shut, shut, half shut; slow, half a second and more.
    let pictures: Vec<usize> = Does::Blink
        .steps()
        .iter()
        .map(|(frame, _)| *frame)
        .collect();
    assert_eq!(pictures, [art::HALF, art::SHUT, art::HALF]);
    assert!(Does::Blink.lasts() >= 0.5);
    // Right round: to the side, the back of its head, and back again,
    // over the one shoulder or the other.
    let pictures: Vec<usize> = Does::Round(true)
        .steps()
        .iter()
        .map(|(frame, _)| *frame)
        .collect();
    assert_eq!(pictures, [art::SIDE, art::BACK, art::SIDE]);
    assert_eq!(Does::Round(true).shows(0.1), (art::SIDE, true, 0.2));
    assert_eq!(Does::Round(false).shows(0.5), (art::BACK, false, 1.5));
}

#[test]
fn it_asks_for_frames_while_it_moves_and_sitting_only_when_its_picture_changes() {
    let around = one_window();
    let mut perching = sent(11);
    let began = owl(&perching).kept.began;
    let lands = owl(&perching).lands();
    let stays = owl(&perching).stays;
    let mut frames = 0;
    let mut wakes = 0;
    let mut time = 0.0;
    while time < lands + stays - 0.1 {
        let now = began + secs(time);
        let owl = perching.owl.as_mut().unwrap();
        let shown = owl.look(now, &around, PIXEL).unwrap();
        let (next, over) = owl.tend(now, None, &around, None, PIXEL);
        assert!(!over);
        match next {
            Next::Flying => {
                assert!(time < lands, "{time}");
                frames += 1;
                time += 1.0 / 60.0;
            }
            Next::At(wake) => {
                assert!(time >= lands, "{time}");
                assert!(wake > now);
                wakes += 1;
                // Until then its picture stays as it is, and then it
                // changes (or its stay is over).
                let mut between = now;
                while between < wake {
                    let look = owl.look(between, &around, PIXEL).unwrap();
                    assert_eq!((look.frame, look.mirrored), (shown.frame, shown.mirrored));
                    between += secs(0.05);
                }
                let after = owl.look(wake + secs(0.001), &around, PIXEL).unwrap();
                let end = wake.duration_since(began).as_secs_f32() >= lands + stays - 0.01;
                assert!(
                    end || (after.frame, after.mirrored) != (shown.frame, shown.mirrored),
                    "{time}"
                );
                time = wake.duration_since(began).as_secs_f32() + 0.0001;
            }
            Next::Nothing => panic!("nothing asked for at {time}"),
        }
    }
    // Some three to five seconds of frames coming in, and sitting a few
    // dozen wake-ups in a minute or less.
    assert!((150..=400).contains(&frames), "{frames}");
    assert!((8..=80).contains(&wakes), "{wakes}");
}

#[test]
fn the_pointer_coming_near_sends_it_off_at_once_away_from_it() {
    let around = one_window();
    let mut perching = sent(2);
    let owl = perching.owl.as_mut().unwrap();
    let sitting = owl.kept.began + secs(owl.lands() + 3.0);
    owl.tend(sitting, None, &around, None, PIXEL);
    let seat = owl.look(sitting, &around, PIXEL).unwrap().bounds();
    // Far off: nothing; near, to its left: off, startled, to the right.
    let far = (seat.from.0 - 600.0, 400.0);
    assert!(!matches!(
        owl.tend(sitting, None, &around, Some(far), PIXEL),
        (Next::Flying, _)
    ));
    let near = (seat.from.0 - 30.0, seat.to.1 + 20.0);
    let (next, over) = owl.tend(sitting, None, &around, Some(near), PIXEL);
    assert_eq!((next, over), (Next::Flying, false));
    let look = owl.look(sitting + secs(0.1), &around, PIXEL).unwrap();
    assert_eq!(look.pose, "taking off, startled");
    assert!(!look.mirrored);
    // Gone in a couple of seconds, and on for the queue no more.
    assert!(owl.look(sitting + secs(3.0), &around, PIXEL).is_none());
    assert!(!perching.on(sitting, Who::Owl));
}

#[test]
fn cut_short_it_goes_its_window_closed_at_once_and_frees_the_queue() {
    let around = one_window();
    // Its window closed: gone there and then, gliding in or sitting.
    for time in [1.0, 20.0] {
        let mut perching = sent(4);
        let began = owl(&perching).kept.began;
        let mut closed = around.clone();
        closed.ground.sessions.clear();
        closed
            .ground
            .ledges
            .retain(|ledge| ledge.home == Home::Floor);
        let now = began + secs(time);
        perching.saw(closed, PIXEL);
        perching.tend(now, None, None, false, None, PIXEL, &mut Turns::default());
        assert!(!perching.owl_here() && !perching.on(now, Who::Owl));
        assert!(perching.sits(now, PIXEL).is_empty());
    }
    // A panel over the windows, or its window moved all at once: it goes,
    // startled, and for the queue it is over at once.
    for moved in [None, Some(300.0)] {
        let mut perching = sent(4);
        let began = owl(&perching).kept.began;
        let now = began + secs(1.0);
        assert!(perching.on(now, Who::Owl));
        let mut shaken = around.clone();
        match moved {
            None => shaken.ground.ledges.clear(),
            Some(by) => shaken.ground.ledges[0].y += by,
        }
        let owl = perching.owl.as_mut().unwrap();
        assert_eq!(
            owl.tend(now, None, &shaken, None, PIXEL),
            (Next::Flying, false)
        );
        assert!(!perching.on(now, Who::Owl));
        let look = owl_look(&perching, now + secs(0.05), &shaken);
        assert!(look.pose.ends_with("startled"), "{look:?}");
    }
    // The window hidden, the snow off, out of season: gone at once.
    let mut perching = sent(4);
    perching.tend(
        Instant::now(),
        None,
        Some(crate::santa::Grounded::Unseen),
        false,
        None,
        PIXEL,
        &mut Turns::default(),
    );
    assert!(!perching.owl_here() && !perching.wants_survey());
}

fn owl_look(perching: &Perching, now: Instant, around: &Around) -> Look {
    owl(perching).look(now, around, PIXEL).unwrap()
}

#[test]
fn a_hand_resized_window_carries_it_along() {
    let around = one_window();
    let mut perching = sent(8);
    let began = owl(&perching).kept.began;
    let now = began + secs(owl(&perching).lands() + 2.0);
    perching.tend(now, None, None, false, None, PIXEL, &mut Turns::default());
    let mut resized = around.clone();
    resized.ground.ledges[0].y += 2.0;
    resized.ground.taken[1].from.1 += 2.0;
    perching.saw(resized.clone(), PIXEL);
    perching.tend(now, None, None, false, None, PIXEL, &mut Turns::default());
    let look = owl_look(&perching, now, &resized);
    assert_eq!(look.pose, "sitting");
    assert_eq!(look.bounds().to.1, EDGE + 2.0);
}

#[test]
fn the_pets_word_bubble_over_where_it_sits_does_not_send_it_off_nor_a_bird() {
    // Whatever the pet says, its bubble may come to be over the owl's seat
    // (or a bird's): it is words passing, not the window moving.
    let sitting = |perching: &mut Perching, now: Instant| {
        perching.tend(now, None, None, false, None, PIXEL, &mut Turns::default());
        let room = perching.sits(now, PIXEL);
        assert_eq!(room.len(), 1);
        room[0]
    };
    let poses = |perching: &mut Perching, from: Instant, around: &Around| {
        perching.saw(around.clone(), PIXEL);
        (1..40)
            .map(|step| {
                let now = from + secs(step as f32 * 0.05);
                perching.tend(now, None, None, false, None, PIXEL, &mut Turns::default());
                let (bird, _, owl) = perching.looks(now, around, PIXEL);
                bird.or(owl).map(|look| look.pose).unwrap_or_default()
            })
            .collect::<Vec<_>>()
    };
    for who in [Who::Owl, Who::Bird] {
        let make = |seed| match who {
            Who::Bird => {
                let mut perching = perching(22);
                let kind = (Some(Kind::Robin), None);
                perching
                    .send(Instant::now(), who, seed, PIXEL, kind)
                    .unwrap();
                let bird = perching.bird.as_ref().unwrap();
                let landed = bird.kept.began + secs(bird.flies_in + 1.0);
                (perching, landed)
            }
            _ => {
                let perching = sent(seed);
                let landed = owl(&perching).kept.began + secs(owl(&perching).lands() + 1.0);
                (perching, landed)
            }
        };
        for seed in 0..12 {
            // The bubble, its tail and its words over all of where it sits,
            // and more: it stays.
            let (mut perching, now) = make(seed);
            let room = sitting(&mut perching, now);
            let mut words = one_window();
            let over = |grow: f32| Block {
                from: (room.from.0 - grow, room.from.1 - grow),
                to: (room.to.0 + grow, room.to.1 + grow),
            };
            words.passing = vec![over(40.0), over(0.0), over(-4.0)];
            for pose in poses(&mut perching, now, &words) {
                assert!(!pose.contains("off"), "{who:?} {seed}: {pose}");
            }
            assert_eq!(perching.sits(now + secs(2.0), PIXEL).len(), 1);
            // Something that stays there sends it off, as ever.
            let (mut perching, now) = make(seed);
            let room = sitting(&mut perching, now);
            let mut moved = one_window();
            moved.ground.taken.push(room);
            let off = poses(&mut perching, now, &moved);
            assert!(
                off.iter().any(|pose| pose.contains("startled")),
                "{who:?} {seed}: {off:?}"
            );
        }
    }
}

// ---- with the others ----

/// What they tell the queue.
fn facts(perching: &Perching, now: Instant) -> Facts {
    let mut facts = Facts::default();
    perching.tell(now, &mut facts);
    facts
}

#[test]
fn the_queue_holds_it_like_a_bird_until_it_has_landed_and_no_longer() {
    let start = Instant::now();
    let mut turns = Turns::default();
    let mut perching = perching(22);
    perching.book(start, Who::Owl, 6, &mut turns);
    assert!(perching.finding(Who::Owl) && perching.on(start, Who::Owl));
    perching.saw(one_window(), PIXEL);
    let tend = |perching: &mut Perching, turns: &mut Turns, now: Instant| {
        turns.tend(now, &facts(perching, now));
        // (The clock is the real one, which hardly goes on meanwhile: they
        // go by the app's own time.)
        let wall = crate::santa::Wall::now();
        perching.tend(now, wall, None, false, None, PIXEL, turns);
        turns.settle(now, &facts(perching, now));
    };
    let began = start + secs(0.016);
    tend(&mut perching, &mut turns, began);
    assert!(perching.owl_here());
    let lands = owl(&perching).lands();
    // It is on while it glides in, lands and settles, and no longer: a
    // bird, due as it lands, waits out the pause and comes while it sits.
    let mut at = 0.0;
    let mut landed = None;
    while at < lands + 70.0 {
        at += 0.05;
        let now = began + secs(at);
        tend(&mut perching, &mut turns, now);
        assert_eq!(perching.on(now, Who::Owl), at < lands, "{at}");
        assert_eq!(facts(&perching, now).on[Turn::Owl.index()], at < lands);
        if at >= lands && landed.is_none() {
            landed = Some(at);
            perching.book(now, Who::Bird, 1, &mut turns);
            assert!(turns.waits(Turn::Bird));
            // Another owl does not come to one that is here.
            perching.book(now, Who::Owl, 2, &mut turns);
            assert!(!turns.waits(Turn::Owl));
        }
        if perching.bird_kind().is_some() {
            assert!(perching.owl_here());
            break;
        }
        if perching.wants_survey() {
            perching.saw(one_window(), PIXEL);
        }
    }
    let waited = at - landed.unwrap();
    assert!((29.9..=61.0).contains(&waited), "{waited}");
    // On for the queue no longer than it is told it can be.
    assert_eq!(longest(Who::Owl), f64::from(LANDS) + LATE);
    assert!(Turn::Owl.longest() >= longest(Who::Owl));
    for seed in 0..200 {
        assert!(owl(&sent(seed)).lands() <= LANDS);
    }
}

#[test]
fn it_does_not_come_while_a_bird_is_here_and_a_bird_that_comes_keeps_clear_of_it() {
    let now = Instant::now();
    // A bird sits: the owl does not come, nor wait for it.
    let mut perching = perching(22);
    perching
        .send(now, Who::Bird, 3, PIXEL, (Some(Kind::Robin), None))
        .unwrap();
    let mut turns = Turns::default();
    perching.book(now, Who::Owl, 1, &mut turns);
    assert!(!perching.finding(Who::Owl) && !turns.waits(Turn::Owl));
    // The owl sits: a bird that comes lands clear of it, and the elf, and
    // a present; and it says where it sits.
    for seed in 0..60 {
        let mut perching = sent(seed);
        let began = owl(&perching).kept.began;
        let sitting = began + secs(owl(&perching).lands() + 1.0);
        let around = one_window();
        let room = perching.sits(sitting, PIXEL);
        assert_eq!(room.len(), 1);
        let owl_at = owl_look(&perching, sitting, &around).bounds();
        assert!(room[0].from.0 <= owl_at.from.0 && room[0].to.0 >= owl_at.to.0);
        assert!(room[0].from.1 <= owl_at.from.1 && room[0].to.1 >= owl_at.to.1);
        if perching
            .send(sitting, Who::Bird, seed, PIXEL, (None, None))
            .is_err()
        {
            continue;
        }
        let bird = perching.bird.as_ref().unwrap();
        let after = sitting + secs(bird.flies_in + 0.5);
        for step in 0..200 {
            let now = after + secs(step as f32 * 0.1);
            let (bird, _, _) = perching.looks(now, &around, PIXEL);
            if let Some(bird) = bird.filter(|look| look.pose != "flying off") {
                assert!(!meet(&bird.bounds(), &room[0]), "{seed}: {bird:?}");
            }
        }
        let ground = around.ground.clear_of(perching.sits(sitting, PIXEL));
        assert!(ground.passing.contains(&room[0]));
    }
}

#[test]
fn it_lands_out_of_the_pointers_reach_and_only_where_there_is_room() {
    let around = one_window();
    let now = Instant::now();
    for seed in 0..40 {
        let (ledge, place) = spot(&around, seed, PIXEL, None).unwrap();
        let room = Owl::room((place, ledge.y), PIXEL);
        // Clear of the title, the tags and the close button.
        for label in &around.ground.taken[2..] {
            assert!(!meet(&room, label), "{seed}: {room:?} {label:?}");
        }
        let pointer = ((room.from.0 + room.to.0) / 2.0, room.from.1);
        if let Ok((_, away)) = spot(&around, seed, PIXEL, Some(pointer)) {
            let room = Owl::room((away, ledge.y), PIXEL);
            assert!(!shy(&room, pointer, PIXEL));
        }
    }
    // No session's window, or no room on it: none, and why.
    let mut none = around.clone();
    none.ground.ledges.retain(|ledge| ledge.home == Home::Floor);
    assert!(spot(&none, 1, PIXEL, None).is_err());
    let mut narrow = around.clone();
    narrow.ground.ledges[0].to = narrow.ground.ledges[0].from + 40.0;
    let mut perching = perching(22);
    perching.saw(narrow, PIXEL);
    assert!(
        perching
            .send(now, Who::Owl, 1, PIXEL, (None, None))
            .is_err()
    );
    assert!(!perching.owl_here());
}

#[test]
fn the_pet_is_told_once_when_it_has_landed_and_now_and_then_to_say_so() {
    let mut said = 0;
    for seed in 0..400 {
        let mut perching = sent(seed);
        let began = owl(&perching).kept.began;
        let lands = owl(&perching).lands();
        assert_eq!(perching.owl_landed(began + secs(lands - 0.1)), None);
        let told = perching.owl_landed(began + secs(lands + 0.1));
        assert!(told.is_some());
        said += usize::from(told == Some(true));
        assert_eq!(perching.owl_landed(began + secs(lands + 0.2)), None);
    }
    assert!((150..=250).contains(&said), "{said}");
}

#[test]
fn it_says_where_it_is() {
    let mut perching = sent(3);
    perching.hold(0.5, PIXEL);
    let line = perching.describe(Instant::now(), None, None, true, PIXEL, 2.0);
    assert!(
        line.starts_with("perch: bird=none; elf=none; owl=on=session 1 at="),
        "{line}"
    );
    assert!(line.contains(" size=32x38 pose="), "{line}");
    assert!(line.contains("into a visit of"), "{line}");
}

// ---- its pictures ----

#[test]
fn every_picture_is_outlined_sits_on_its_feet_and_turned_over_is_its_mirror() {
    for (index, frame) in art::OWL.iter().enumerate() {
        let (wide, high) = size_of(Who::Owl, index);
        assert_eq!(frame.len(), high);
        for row in *frame {
            assert_eq!(row.len(), wide, "{index}: {row}");
            assert!(
                row.chars()
                    .all(|c| c == '.' || art::OWL_PALETTE.iter().any(|(key, _)| *key == c)),
                "{index}: {row}"
            );
        }
        // Outlined: of what is drawn next to nothing, most is the outline.
        let at = |x: i32, y: i32| -> char {
            if x < 0 || y < 0 || x >= wide as i32 || y >= high as i32 {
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
        assert!(outline * 100 >= edge * 75, "{index}: {outline} of {edge}");
        // Those it sits or lands in stand on their bottom row, and are an
        // even number wide, so that the middle of their feet is on a
        // pixel's edge; those in the air are one size.
        match index {
            art::GLIDE | art::BEAT | art::LIFT => {
                assert_eq!((wide, high), size_of(Who::Owl, art::GLIDE));
            }
            _ => {
                assert!(frame[high - 1].contains('k'), "{index}");
                assert_eq!(wide % 2, 0, "{index}");
            }
        }
        let rgba = owl_picture(index, false);
        let turned = owl_picture(index, true);
        assert_eq!(rgba.len(), wide * high * 4);
        for y in 0..high {
            for x in 0..wide {
                let one = (y * wide + x) * 4;
                let other = (y * wide + wide - 1 - x) * 4;
                assert_eq!(rgba[one..one + 4], turned[other..other + 4]);
            }
        }
    }
    // Every colour is used, and none twice.
    for (index, (key, _)) in art::OWL_PALETTE.iter().enumerate() {
        assert!(
            art::OWL_PALETTE[..index]
                .iter()
                .all(|(other, _)| other != key)
        );
        assert!(
            art::OWL
                .iter()
                .any(|frame| frame.iter().any(|row| row.contains(*key)))
        );
    }
    // About the size of a robin or a little larger, sitting, at its pixel
    // size: never shrunk.
    let (wide, high) = size_of(Who::Owl, art::SIT);
    assert!(wide * high >= crate::perch::BIRD_WIDTH * crate::perch::BIRD_HEIGHT);
    assert!(wide * high <= 2 * crate::perch::BIRD_WIDTH * crate::perch::BIRD_HEIGHT);
    assert_eq!(SEAT, (18.0, 19.0));
    assert_eq!(size_of(Who::Owl, art::RUFFLE), (18, 19));
}
