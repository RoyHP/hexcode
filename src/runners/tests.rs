use super::*;

/// A window of 1300 by 800 points at two pixels to a point: the band
/// under its sessions' windows (seventy-two pixels high) and the tag
/// under its focused window.
const BAND: Band = Band {
    viewport: (2600, 1600),
    room: 72.0,
    scale: 2.0,
    tag: Some((434.0, 616.0)),
};
/// An hour of the clock, some time in 2027.
const HOUR: i64 = 1_800_000_000;

fn wall(hour: i64, into: f64) -> Option<Wall> {
    Some(Wall { hour, into })
}

fn secs(secs: f32) -> Duration {
    Duration::from_secs_f32(secs)
}

/// When the sleigh sets out in an hour, as it does but on Christmas Eve.
fn sleigh(hour: i64) -> Vec<f64> {
    let moments = santa::Moments::of(santa::SEED, hour);
    [Some(moments.first), moments.second]
        .into_iter()
        .flatten()
        .collect()
}

/// When it sets out on Christmas Eve: once in every five minutes, so far
/// into them and up to a minute later, as chance has it.
fn eve(phase: f64) -> impl Fn(i64) -> Vec<f64> {
    move |hour| {
        (0..12)
            .map(|n| phase + n as f64 * 300.0 + 60.0 * chance(7, hour, n))
            .collect()
    }
}

/// The window as a test has it: a band (or none), whether the stage is
/// clear, and the dog awake.
fn stage(band: Option<Band>, clear: bool) -> Stage<'static> {
    Stage {
        band,
        clear,
        dog_free: true,
        flights: &sleigh,
    }
}

fn visits(hour: i64, flights: &dyn Fn(i64) -> Vec<f64>) -> Vec<(f64, Kind)> {
    moments(SEED, hour, &perch::flights_near(hour, flights))
}

/// The first hour from `HOUR` on with a visit of a kind, and its moment.
fn an_hour_with(kind: Kind) -> (i64, f64) {
    (0..)
        .map(|hours| HOUR + hours * 3600)
        .find_map(|hour| {
            let moments = visits(hour, &sleigh);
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

/// How many hours of so many have each kind, how many visits in all, and
/// checks on the way that every visit keeps its distance: from each flight
/// of the sleigh by its margin (and never less than `LEAST`), from the
/// visit before by `OWN_LEAST` (and `APART` where the hour had room).
fn rates(flights: &dyn Fn(i64) -> Vec<f64>, hours: i64) -> [f64; 3] {
    let mut counts = [0usize; 3];
    let mut last = f64::MIN;
    for count in 0..hours {
        let hour = HOUR + count * 3600;
        let these = visits(hour, flights);
        // The same whenever it is asked for.
        assert_eq!(these, visits(hour, flights));
        assert!(these.windows(2).all(|pair| pair[0].0 <= pair[1].0));
        let near = perch::flights_near(hour, flights);
        for (at, kind) in &these {
            counts[Kind::ALL.iter().position(|k| k == kind).unwrap()] += 1;
            assert!((EDGE..=3600.0 - EDGE).contains(at), "{at}");
            for (index, flight) in near.iter().enumerate() {
                let gap = if at < flight {
                    index
                        .checked_sub(1)
                        .map_or(f64::INFINITY, |i| flight - near[i])
                } else {
                    near.get(index + 1)
                        .map_or(f64::INFINITY, |next| next - flight)
                };
                let keep = margin(gap);
                assert!(keep >= LEAST);
                assert!((at - flight).abs() >= keep - 1e-6, "{at} {flight} {keep}");
            }
            let at = (count * 3600) as f64 + at;
            assert!(at - last >= OWN_LEAST - 1e-6, "{last} {at}");
            last = at;
        }
        let of = |kind: Kind| these.iter().filter(|(_, k)| *k == kind).count();
        assert!(Kind::ALL.into_iter().all(|kind| of(kind) <= 1));
    }
    counts.map(|count| count as f64 / hours as f64)
}

#[test]
fn every_hour_has_a_reindeer_and_penguins_and_one_in_three_a_chase_never_near_another_or_the_sleigh()
 {
    // Ten years of hours.
    let [reindeer, penguins, chases] = rates(&sleigh, 87_600);
    assert_eq!((reindeer, penguins), (1.0, 1.0));
    assert!((0.32..=0.35).contains(&chases), "{chases}");
    // An ordinary hour has room for five minutes between them all.
    for count in 0..20_000 {
        let hour = HOUR + count * 3600;
        let these = visits(hour, &sleigh);
        for pair in these.windows(2) {
            assert!(pair[1].0 - pair[0].0 >= APART - 1e-6);
        }
        for (at, _) in these {
            for flight in sleigh(hour) {
                assert!((at - flight).abs() >= APART - 1e-6, "{at} {flight}");
            }
        }
    }
    // An hour's are not the next one's, and another seed has others.
    assert_ne!(visits(HOUR, &sleigh), visits(HOUR + 3600, &sleigh));
    assert_ne!(
        visits(HOUR, &sleigh),
        moments(SEED + 1, HOUR, &perch::flights_near(HOUR, &sleigh))
    );
    // Every minute but the first two and a half and the last is used.
    let mut minutes = [0usize; 60];
    for count in 0..20_000 {
        for (at, _) in visits(HOUR + count * 3600, &sleigh) {
            minutes[(at / 60.0) as usize] += 1;
        }
    }
    assert!(minutes[..2].iter().chain(&minutes[58..]).all(|n| *n == 0));
    assert!(minutes[3..57].iter().all(|n| *n > 300), "{minutes:?}");
}

#[test]
fn on_christmas_eve_with_the_sleigh_out_every_five_minutes_they_come_as_often() {
    for phase in [0.0, 30.0, 41.0, 150.0, 222.5, 240.0] {
        let [reindeer, penguins, chases] = rates(&eve(phase), 4000);
        assert!(reindeer >= 0.98, "{phase}: {reindeer}");
        assert!(penguins >= 0.98, "{phase}: {penguins}");
        assert!((0.3..=0.36).contains(&chases), "{phase}: {chases}");
    }
}

#[test]
fn where_the_sleigh_leaves_no_room_none_comes_and_it_says_so() {
    let busy = |_: i64| (0..180).map(|n| n as f64 * 20.0).collect::<Vec<f64>>();
    assert!(visits(HOUR, &busy).is_empty());
    let runners = Runners::new(SEED, true);
    let line = runners.describe(Instant::now(), wall(HOUR, 10.0), None, 2.0, None, &busy);
    assert_eq!(
        line,
        "runner: none, none due for two days (none this hour: no room between the sleigh's flights)"
    );
    assert_eq!(runners.next(wall(HOUR, 10.0), &busy), None);
    // And nothing at all to go by: nothing breaks.
    let none = |_: i64| Vec::new();
    assert!(!visits(HOUR, &none).is_empty());
}

#[test]
fn a_visit_keeps_further_from_the_sleigh_the_more_room_there_is() {
    assert_eq!(margin(f64::INFINITY), APART);
    assert_eq!(margin(2.0 * APART + ROOM), APART);
    assert_eq!(margin(300.0), 120.0);
    assert_eq!(margin(60.0), LEAST);
    assert_eq!(margin(0.0), LEAST);
    // The least is room for the sleigh to cross, the longest visit and
    // a few seconds more.
    assert!(LEAST >= santa::CROSSING.as_secs_f64() + LONGEST + 2.0);
    // Somewhere in what is open, by how far through it.
    let open = [(100.0, 200.0), (300.0, 400.0)];
    assert_eq!(somewhere(&open, 0.0), Some(100.0));
    assert_eq!(somewhere(&open, 0.75), Some(350.0));
    assert_eq!(somewhere(&open, 1.0), Some(400.0));
    assert_eq!(somewhere(&[], 0.5), None);
    assert_eq!(
        left_open(0.0, 100.0, vec![(10.0, 20.0), (15.0, 30.0), (90.0, 120.0)]),
        vec![(0.0, 10.0), (30.0, 90.0)]
    );
}

#[test]
fn a_visit_sets_out_at_its_moment_once_and_only_on_a_clear_stage() {
    let start = Instant::now();
    let (hour, at) = an_hour_with(Kind::Reindeer);
    let mut runners = Runners::new(SEED, true);
    // Before it, a wake-up at its moment and nothing else.
    let (next, cues) = runners.tend(
        start,
        wall(hour, at - 100.0),
        None,
        &stage(Some(BAND), true),
    );
    assert_eq!(next, Next::At(start + Duration::from_secs(100)));
    assert!(cues.is_empty() && !runners.busy());
    // At it, the reindeer sets out, and is drawn as it moves.
    let began = start + Duration::from_secs(100);
    let (next, _) = runners.tend(began, wall(hour, at), None, &stage(Some(BAND), true));
    assert!(moving(next, began), "{next:?}");
    let look = runners.look(began).unwrap();
    assert_eq!(look.kind, Kind::Reindeer);
    assert!(runners.busy());
    // Put back to its moment after, it does not come again.
    runners.off(began);
    let (next, _) = runners.tend(began, wall(hour, at + 0.5), None, &stage(Some(BAND), true));
    assert!(matches!(next, Next::At(_)), "{next:?}");
    assert!(!runners.busy());
    // Something else crossing at its moment: it does not set out then, but
    // it may still in the second or two it has once the stage is clear.
    let mut runners = Runners::new(SEED, true);
    let (next, _) = runners.tend(began, wall(hour, at), None, &stage(Some(BAND), false));
    assert_eq!(next, Next::At(began + Duration::from_millis(250)));
    assert!(!runners.busy());
    let (next, _) = runners.tend(began, wall(hour, at + 1.0), None, &stage(Some(BAND), true));
    assert!(moving(next, began), "{next:?}");
}

#[test]
fn a_moment_that_was_missed_is_not_made_up_and_the_next_is_not_missed_for_it() {
    let now = Instant::now();
    let (hour, at) = an_hour_with(Kind::Penguins);
    let after = visits(hour, &sleigh)
        .into_iter()
        .map(|(at, _)| at)
        .find(|moment| *moment > at)
        .unwrap_or_else(|| visits(hour + 3600, &sleigh)[0].0 + 3600.0);
    // The stage is never clear while it may set out: it is missed, and
    // the next is waited for.
    let mut runners = Runners::new(SEED, true);
    for tenth in 0..20 {
        let into = at + f64::from(tenth) / 10.0;
        runners.tend(now, wall(hour, into), None, &stage(Some(BAND), false));
        assert!(!runners.busy());
    }
    let (next, _) = runners.tend(now, wall(hour, at + 2.0), None, &stage(Some(BAND), true));
    assert_eq!(
        next,
        Next::At(now + Duration::from_secs_f64(after - at - 2.0))
    );
    assert!(!runners.busy());
    // The window was not seen at its moment: nothing asked for then, and
    // seen again later, the next.
    let mut runners = Runners::new(SEED, true);
    let unseen = Some(Grounded::Unseen);
    let (next, _) = runners.tend(now, wall(hour, at), unseen, &stage(None, true));
    assert_eq!(next, Next::Nothing);
    let (next, _) = runners.tend(now, wall(hour, at + 5.0), None, &stage(Some(BAND), true));
    assert_eq!(
        next,
        Next::At(now + Duration::from_secs_f64(after - at - 5.0))
    );
    // No room for them at their moment: missed too.
    let mut runners = Runners::new(SEED, true);
    let low = Band { room: 0.0, ..BAND };
    runners.tend(now, wall(hour, at), None, &stage(Some(low), true));
    assert!(!runners.busy());
    // A little late (the app was busy), it still sets out.
    let mut runners = Runners::new(SEED, true);
    let (next, _) = runners.tend(now, wall(hour, at + 1.5), None, &stage(Some(BAND), true));
    assert!(moving(next, now), "{next:?}");
}

#[test]
fn a_chase_due_while_the_dog_sleeps_is_missed_and_not_made_up() {
    let now = Instant::now();
    let (hour, at) = an_hour_with(Kind::Chase);
    let mut runners = Runners::new(SEED, true);
    let asleep = Stage {
        dog_free: false,
        ..stage(Some(BAND), true)
    };
    for tenth in 0..20 {
        let into = at + f64::from(tenth) / 10.0;
        let (_, cues) = runners.tend(now, wall(hour, into), None, &asleep);
        assert!(cues.is_empty() && !runners.busy() && !runners.dog_out());
    }
    // Awake a moment later: too late.
    runners.tend(now, wall(hour, at + 2.5), None, &stage(Some(BAND), true));
    assert!(!runners.busy() && !runners.dog_out());
    // The others come whether he sleeps or not.
    let (hour, at) = an_hour_with(Kind::Reindeer);
    let mut runners = Runners::new(SEED, true);
    runners.tend(now, wall(hour, at), None, &asleep);
    assert!(runners.busy());
}

#[test]
fn a_long_stretch_of_the_clock_has_about_one_of_each_an_hour_and_a_chase_every_three() {
    // Three days of the clock, looked at every half second as a window
    // does that is drawn now and then; each visit gone through to its end.
    let start = Instant::now();
    let mut runners = Runners::new(SEED, true);
    let mut seen = [0usize; 3];
    let hours = 72;
    let mut tick = 0.0;
    let mut began_at = None;
    while tick < f64::from(hours) * 3600.0 {
        let (hour, into) = (HOUR + (tick / 3600.0).floor() as i64 * 3600, tick % 3600.0);
        let now = start + Duration::from_secs_f64(tick);
        let was = runners.busy();
        runners.tend(now, wall(hour, into), None, &stage(Some(BAND), true));
        if runners.busy() && !was {
            let kind = runners.look(now).unwrap().kind;
            seen[Kind::ALL.iter().position(|k| *k == kind).unwrap()] += 1;
            if let Some(before) = began_at {
                assert!(tick - before >= APART, "{before} {tick}");
            }
            began_at = Some(tick);
        }
        tick += 0.5;
    }
    assert_eq!(seen[0], hours as usize);
    assert_eq!(seen[1], hours as usize);
    assert!((15..=35).contains(&seen[2]), "{seen:?}");
}

#[test]
fn nothing_comes_out_of_season_or_with_the_snow_off_or_in_a_window_not_seen() {
    let now = Instant::now();
    for grounded in [Grounded::Season, Grounded::Off, Grounded::Unseen] {
        let mut runners = Runners::new(SEED, true);
        for sec in 0..24 * 3600 {
            let wall = wall(HOUR + sec / 3600 * 3600, (sec % 3600) as f64);
            let (next, cues) = runners.tend(now, wall, Some(grounded), &stage(None, true));
            assert_eq!(next, Next::Nothing);
            assert!(cues.is_empty() && !runners.busy());
        }
        // One under way is over at once (and the dog back at once too).
        runners.start(now, Kind::Chase, 1, &BAND, None);
        let (next, cues) = runners.tend(now, wall(HOUR, 10.0), Some(grounded), &stage(None, true));
        assert_eq!(next, Next::Nothing);
        assert_eq!(cues, [Cue::Home]);
        assert!(!runners.busy() && runners.look(now).is_none() && !runners.dog_out());
        assert_eq!(
            runners.describe(now, wall(HOUR, 10.0), Some(grounded), 2.0, None, &sleigh),
            format!("runner: none: {}", grounded.why())
        );
    }
    // Offscreen none come by the clock, only those asked for.
    let mut runners = Runners::new(SEED, false);
    for hours in 0..48 {
        let hour = HOUR + hours * 3600;
        for (at, _) in visits(hour, &sleigh) {
            let (next, _) = runners.tend(now, wall(hour, at), None, &stage(Some(BAND), true));
            assert_eq!(next, Next::Nothing);
            assert!(!runners.busy());
        }
    }
}

#[test]
fn a_visit_is_over_once_the_window_is_not_seen_and_never_carries_on_from_half_way() {
    let start = Instant::now();
    let (hour, at) = an_hour_with(Kind::Reindeer);
    let band = stage(Some(BAND), true);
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
    runners.tend(then, wall(hour, at + 1.0), unseen, &stage(None, true));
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
    let other = stage(Some(other), true);
    runners.tend(start + secs(0.9), wall(hour, at + 0.9), None, &other);
    assert!(!runners.busy());
    // The sleigh sets out while it is under way (the stage is not clear):
    // it carries on.
    let mut runners = Runners::new(SEED, true);
    going(&mut runners);
    let taken = stage(Some(BAND), false);
    runners.tend(start + secs(0.9), wall(hour, at + 0.9), None, &taken);
    assert!(runners.busy());
    // One kept for a picture stays, but not in a window that cannot show
    // it.
    let mut runners = Runners::new(SEED, false);
    assert!(runners.start(start, Kind::Penguins, 4, &BAND, Some(0.4)));
    let (next, _) = runners.tend(start + secs(60.0), None, None, &band);
    assert_eq!(next, Next::Nothing);
    assert!(runners.look(start + secs(60.0)).is_some());
    runners.tend(start + secs(61.0), None, unseen, &stage(None, true));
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
                let (next, _) = runners.tend(now, None, None, &stage(Some(BAND), true));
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
    let (Next::At(at), _) = runners.tend(start, None, None, &stage(Some(BAND), true)) else {
        panic!()
    };
    runners.tend(at + secs(1.1), None, None, &stage(Some(BAND), true));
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
            let (next, _) = runners.tend(now, None, None, &stage(Some(BAND), true));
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
        let (next, _) = runners.tend(now, None, None, &stage(Some(BAND), true));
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
        },
        Band {
            viewport: (1600, 1000),
            room: 80.0,
            scale: 2.0,
            tag: None,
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
                        if figure.shape != Shape::Spray {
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
            };
            for seed in 0..30 {
                for (kind, most) in [
                    (Kind::Reindeer, REINDEER_FOR),
                    (Kind::Penguins, PENGUINS_FOR),
                    (Kind::Chase, CHASE_FOR),
                ] {
                    let lasts = Plan::new(kind, seed, &band).unwrap().lasts();
                    assert!(lasts <= most + 0.001, "{kind:?} {points} {lasts}");
                    assert!(f64::from(lasts) <= LONGEST);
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
        let mut trot = [false; 4];
        for (_, figures) in crossing(&plan) {
            let Some(figure) = figures.first() else {
                continue;
            };
            if figure.moving {
                trot[figure.frame] = true;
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
            if [LOOK, FLICK].contains(&figure.frame) {
                assert!(figure.mirrored);
                looked = true;
            }
        }
        assert!(looked, "{seed}");
        // Its trot goes through all four of its frames.
        assert_eq!(trot, [true; 4], "{seed}");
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
    };
    let plan = Plan::new(Kind::Reindeer, 1, &narrow).unwrap();
    assert!(crossing(&plan).all(|(_, figures)| figures.iter().all(|f| f.moving)));
    assert!(plan.cues().is_empty());
}

#[test]
fn a_figure_stopped_where_the_tag_moves_to_goes_on_at_once() {
    let start = Instant::now();
    for kind in [Kind::Reindeer, Kind::Penguins] {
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
            let (Next::At(at), _) = runners.tend(now, None, None, &stage(Some(BAND), true)) else {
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
            ..BAND
        };
        let (next, _) = runners.tend(now, None, None, &stage(Some(moved), true));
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
fn the_penguins_never_overlap_and_are_gone_in_a_few_seconds_and_one_may_stand_up() {
    let mut stood = 0;
    let mut counts = [0; 4];
    for seed in 0..300 {
        let plan = Plan::new(Kind::Penguins, seed, &BAND).unwrap();
        counts[plan.sliders.len()] += 1;
        assert!(plan.lasts() < 9.0, "{seed}: {}", plan.lasts());
        // Slightly different speeds, the later never the faster.
        let speeds: Vec<f32> = plan.sliders.iter().map(|s| s.speed).collect();
        assert!(
            speeds.windows(2).all(|pair| pair[1] < pair[0]),
            "{speeds:?}"
        );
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
    for kind in [Kind::Reindeer, Kind::Penguins, Kind::Chase] {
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
    let (_, cues) = runners.tend(start, None, None, &stage(Some(BAND), true));
    assert_eq!(cues, [Cue::Off]);
    assert!(runners.dog_out());
    let mut now = start;
    let mut all = Vec::new();
    while runners.busy() {
        now += Duration::from_millis(16);
        let (_, cues) = runners.tend(now, None, None, &stage(Some(BAND), true));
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
        runners.tend(start, None, None, &stage(Some(BAND), true));
        let now = start + secs(2.0);
        runners.tend(start + secs(1.5), None, None, &stage(Some(BAND), true));
        let (next, cues) = match cut {
            "off" => {
                runners.off(now);
                runners.tend(now, None, None, &stage(Some(BAND), true))
            }
            "resize" => {
                let other = Band {
                    viewport: (2000, 1600),
                    ..BAND
                };
                runners.tend(now, None, None, &stage(Some(other), true))
            }
            _ => runners.tend(now + secs(3.0), None, None, &stage(Some(BAND), true)),
        };
        let now = if cut == "stall" { now + secs(3.0) } else { now };
        // Nothing crosses any more, but his place is still empty.
        assert!(!runners.busy() && runners.look(now).is_none(), "{cut}");
        assert!(runners.dog_out(), "{cut}");
        assert!(cues.is_empty(), "{cut}: {cues:?}");
        let back = now + secs(RETURN);
        assert_eq!(next, Next::At(back), "{cut}");
        assert!(runners.wanted(None, &sleigh));
        // Then he is back, once.
        let (next, cues) = runners.tend(back, None, None, &stage(Some(BAND), true));
        assert_eq!(cues, [Cue::Home], "{cut}");
        assert_eq!(next, Next::Nothing);
        assert!(!runners.dog_out());
        let (_, cues) = runners.tend(back + secs(1.0), None, None, &stage(Some(BAND), true));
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
            // reindeer, on its long legs, by its height (44 points) less
            // the strip, twelve and a half at the most.
            let high = kind.tallest();
            let over = (high as f32 * pixel as f32 - band.room).max(0.0) / scale;
            let most_over = if kind == Kind::Reindeer { 12.5 } else { 2.5 };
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
            // edge.
            if kind == Kind::Reindeer {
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
                assert!(
                    row.chars()
                        .all(|c| c == '.' || art::PALETTE.iter().any(|(key, _)| *key == c)),
                    "{shape:?} {index}: {row}"
                );
            }
            if shape == Shape::Spray {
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
            // It stands on its last row, and nothing is cut off at the top.
            assert!(frame[art.height - 1].contains(outline));
        }
        // Some frame reaches every edge: no row or column of nothing.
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
    // The reindeer's nose is red, and at the tip of its muzzle, on its
    // upper half: nothing red below the row the mouth is on.
    let walk = art::REINDEER.frames[0];
    let red: Vec<(usize, usize)> = walk
        .iter()
        .enumerate()
        .flat_map(|(y, row)| {
            row.char_indices()
                .filter(|(_, c)| *c == 'N')
                .map(move |(x, _)| (x, y))
        })
        .collect();
    assert!(red.len() >= 3);
    let mouth = walk
        .iter()
        .position(|row| {
            row.find('l')
                .is_some_and(|l| row.find("ee").is_some_and(|e| e > l))
        })
        .unwrap();
    assert!(red.iter().all(|(_, y)| *y < mouth), "{red:?} {mouth}");
    let tip = walk
        .iter()
        .map(|row| row.trim_end_matches('.').len())
        .max()
        .unwrap();
    assert!(red.iter().any(|(x, _)| *x + 2 >= tip), "{red:?}");
    // Its feet may stand in deep snow, up to four of its rows (and the
    // outline under them) hidden: its hooves are all in those rows, and
    // above them its legs still show, the hind ones and the fore ones.
    let high = art::REINDEER.height;
    for (index, frame) in art::REINDEER.frames.iter().enumerate() {
        for (y, row) in frame.iter().enumerate() {
            assert!(!row.contains('g') || y + 5 >= high, "{index} {y}");
        }
        let shown = frame[high - 6];
        let leg = |c: char| c == 'o' || c == 'd';
        assert!(shown[..10].contains(leg), "{index}: {shown}");
        assert!(shown[10..].contains(leg), "{index}: {shown}");
    }
}

#[test]
fn a_visit_asked_for_so_many_seconds_from_now_is_the_next_and_comes_then() {
    let now = Instant::now();
    for hour in [HOUR, HOUR + 7 * 3600, HOUR + 30 * 3600] {
        for secs in [0.0, 1.0, 30.0, 200.0, 600.0] {
            let mut runners = Runners::new(SEED, false);
            let wall = Wall { hour, into: 1234.5 };
            runners.due_in(wall, secs, &sleigh);
            let (wait, kind) = runners.next(Some(wall), &sleigh).unwrap();
            assert!((wait - secs).abs() < 1e-6, "{hour} {secs}: {wait}");
            // Nothing comes before it.
            let mut runners2 = Runners::new(SEED, false);
            runners2.due_in(wall, secs, &sleigh);
            let at = |into: f64| {
                let into = wall.into + into;
                Some(Wall {
                    hour: wall.hour + (into / 3600.0).floor() as i64 * 3600,
                    into: into.rem_euclid(3600.0),
                })
            };
            for tenth in 0..(secs * 10.0) as i64 {
                runners2.tend(now, at(tenth as f64 / 10.0), None, &stage(Some(BAND), true));
                assert!(!runners2.busy(), "{hour} {secs} {tenth}");
            }
            runners2.tend(now, at(secs), None, &stage(Some(BAND), true));
            assert_eq!(runners2.look(now).map(|look| look.kind), Some(kind));
        }
    }
}

#[test]
fn it_says_what_is_crossing_or_when_the_next_is_due() {
    let now = Instant::now();
    let (hour, at) = an_hour_with(Kind::Reindeer);
    let mut runners = Runners::new(SEED, true);
    let says = |runners: &Runners, into: f64| {
        runners.describe(now, wall(hour, into), None, 2.0, None, &sleigh)
    };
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
    runners.due_in(Wall { hour, into: 100.0 }, 30.0, &sleigh);
    let (wait, _) = runners.next(wall(hour, 100.0), &sleigh).unwrap();
    assert!((wait - 30.0).abs() < 1e-6, "{wait}");
    let (next, _) = runners.tend(now, wall(hour, 130.0), None, &stage(Some(BAND), true));
    assert!(moving(next, now), "{next:?}");
}

#[test]
fn the_window_is_looked_over_for_them_only_while_one_is_under_way_or_due() {
    let now = Instant::now();
    let (hour, at) = an_hour_with(Kind::Chase);
    let mut runners = Runners::new(SEED, true);
    assert!(!runners.wanted(wall(hour, at - 10.0), &sleigh));
    assert!(runners.wanted(wall(hour, at), &sleigh));
    assert!(runners.wanted(wall(hour, at + 1.9), &sleigh));
    assert!(!runners.wanted(wall(hour, at + 2.0), &sleigh));
    assert!(!runners.wanted(None, &sleigh));
    // Offscreen, none by the clock: only one under way.
    let mut offscreen = Runners::new(SEED, false);
    assert!(!offscreen.wanted(wall(hour, at), &sleigh));
    offscreen.start(now, Kind::Penguins, 1, &BAND, None);
    assert!(offscreen.wanted(None, &sleigh));
    runners.tend(now, wall(hour, at), None, &stage(Some(BAND), true));
    assert!(runners.wanted(None, &sleigh) && runners.dog_out());
}
