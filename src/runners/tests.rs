use super::*;

/// A window of 1300 by 800 points at two pixels to a point: the band
/// under its sessions' windows (seventy-two pixels high) and the tag
/// under its focused window.
const BAND: Band = Band {
    viewport: (2600, 1600),
    room: 72.0,
    scale: 2.0,
    tag: Some((434.0, 616.0)),
    bank: 0.0,
};
/// An hour of the clock, some time in 2027.
const HOUR: i64 = 1_800_000_000;

fn wall(hour: i64, into: f64) -> Option<Wall> {
    Some(Wall { hour, into })
}

fn secs(secs: f32) -> Duration {
    Duration::from_secs_f32(secs)
}

/// The first hour from `HOUR` on with a visit of a kind, and its moment.
fn an_hour_with(kind: Kind) -> (i64, f64) {
    (0..)
        .map(|hours| HOUR + hours * 3600)
        .find_map(|hour| {
            let moments = moments(SEED, santa::SEED, hour);
            let found = moments.iter().find(|(_, which)| *which == kind);
            found.map(|(at, _)| (hour, *at))
        })
        .unwrap()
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

#[test]
fn every_hour_has_a_reindeer_and_penguins_and_one_in_three_a_chase_never_near_another_or_the_sleigh()
 {
    // Ten years of hours.
    let hours = 87_600;
    let mut counts = [0usize; 3];
    let mut last = f64::MIN;
    for count in 0..hours {
        let hour = HOUR + count * 3600;
        let these = moments(SEED, santa::SEED, hour);
        // The same whenever it is asked for.
        assert_eq!(these, moments(SEED, santa::SEED, hour));
        assert!(these.windows(2).all(|pair| pair[0].0 <= pair[1].0));
        let flights = santa::Moments::of(santa::SEED, hour);
        let flights = [Some(flights.first), flights.second];
        for (at, kind) in &these {
            counts[Kind::ALL.iter().position(|k| k == kind).unwrap()] += 1;
            // In the middle fifty minutes of the hour, five minutes or
            // more from each flight of the sleigh.
            assert!((APART..=3600.0 - APART).contains(at), "{at}");
            for flight in flights.iter().flatten() {
                assert!((at - flight).abs() >= APART - 1e-6, "{at} {flight}");
            }
            // And from the visit before, in this hour or the last.
            let at = (count * 3600) as f64 + at;
            assert!(at - last >= APART - 1e-6, "{last} {at}");
            last = at;
        }
        // One reindeer and one lot of penguins, every hour.
        let of = |kind: Kind| these.iter().filter(|(_, k)| *k == kind).count();
        assert_eq!((of(Kind::Reindeer), of(Kind::Penguins)), (1, 1));
        assert!(of(Kind::Chase) <= 1);
    }
    assert_eq!(counts[0], hours as usize);
    assert_eq!(counts[1], hours as usize);
    let chases = counts[2] as f64 / hours as f64;
    assert!((0.32..=0.35).contains(&chases), "{chases}");
    // An hour's are not the next one's, and another seed has others.
    assert_ne!(
        moments(SEED, santa::SEED, HOUR),
        moments(SEED, santa::SEED, HOUR + 3600)
    );
    assert_ne!(
        moments(SEED, santa::SEED, HOUR),
        moments(SEED + 1, santa::SEED, HOUR)
    );
    // Every minute of their fifty is used.
    let mut minutes = [0usize; 60];
    for count in 0..20_000 {
        for (at, _) in moments(SEED, santa::SEED, HOUR + count * 3600) {
            minutes[(at / 60.0) as usize] += 1;
        }
    }
    assert!(minutes[..5].iter().chain(&minutes[55..]).all(|n| *n == 0));
    assert!(minutes[5..55].iter().all(|n| *n > 300), "{minutes:?}");
}

#[test]
fn somewhere_clear_of_what_is_taken_is_found_by_how_far_through_the_time_left() {
    assert_eq!(clear_of(0.0, &[]), Some(300.0));
    assert_eq!(clear_of(0.5, &[]), Some(1800.0));
    assert_eq!(clear_of(1.0, &[]), Some(3300.0));
    // Ten minutes around 1800 are gone: halfway through what is left is
    // just past them.
    assert_eq!(clear_of(0.5, &[1800.0]), Some(2100.0));
    for chance in 0..=100 {
        let taken = [100.0, 900.0, 1500.0, 2900.0, 3500.0];
        let at = clear_of(f64::from(chance) / 100.0, &taken).unwrap();
        assert!(taken.iter().all(|t| (at - t).abs() >= APART), "{at}");
    }
    // Nothing left, nothing found.
    let all: Vec<f64> = (0..=6).map(|n| 300.0 + 500.0 * f64::from(n)).collect();
    assert_eq!(clear_of(0.5, &all), None);
}

#[test]
fn a_visit_sets_out_at_its_moment_once_and_only_on_a_clear_stage() {
    let start = Instant::now();
    let (hour, at) = an_hour_with(Kind::Reindeer);
    let mut runners = Runners::new(SEED, true);
    // Before it, a wake-up at its moment and nothing else.
    let (next, cues) = runners.tend(start, wall(hour, at - 100.0), None, Some(BAND), true);
    assert_eq!(next, Next::At(start + Duration::from_secs(100)));
    assert!(cues.is_empty() && !runners.busy());
    // At it, the reindeer sets out, and is drawn frame by frame.
    let began = start + Duration::from_secs(100);
    let (next, _) = runners.tend(began, wall(hour, at), None, Some(BAND), true);
    assert_eq!(next, Next::Flying);
    let look = runners.look(began).unwrap();
    assert_eq!(look.kind, Kind::Reindeer);
    assert!(runners.busy());
    // Put back to its moment after, it does not come again.
    runners.off();
    let (next, _) = runners.tend(began, wall(hour, at + 0.5), None, Some(BAND), true);
    assert!(matches!(next, Next::At(_)), "{next:?}");
    assert!(!runners.busy());
    // Something else crossing at its moment: it does not set out then, but
    // it may still in the second or two it has once the stage is clear.
    let mut runners = Runners::new(SEED, true);
    let (next, _) = runners.tend(began, wall(hour, at), None, Some(BAND), false);
    assert_eq!(next, Next::At(began + Duration::from_millis(250)));
    assert!(!runners.busy());
    let (next, _) = runners.tend(began, wall(hour, at + 1.0), None, Some(BAND), true);
    assert_eq!(next, Next::Flying);
}

#[test]
fn a_moment_that_was_missed_is_not_made_up_and_the_next_is_not_missed_for_it() {
    let now = Instant::now();
    let (hour, at) = an_hour_with(Kind::Penguins);
    let after = moments(SEED, santa::SEED, hour)
        .into_iter()
        .map(|(at, _)| at)
        .find(|moment| *moment > at)
        .unwrap_or_else(|| moments(SEED, santa::SEED, hour + 3600)[0].0 + 3600.0);
    // The stage is never clear while it may set out: it is missed, and
    // the next is waited for.
    let mut runners = Runners::new(SEED, true);
    for tenth in 0..20 {
        let into = at + f64::from(tenth) / 10.0;
        runners.tend(now, wall(hour, into), None, Some(BAND), false);
        assert!(!runners.busy());
    }
    let (next, _) = runners.tend(now, wall(hour, at + 2.0), None, Some(BAND), true);
    assert_eq!(
        next,
        Next::At(now + Duration::from_secs_f64(after - at - 2.0))
    );
    assert!(!runners.busy());
    // The window was not seen at its moment: nothing asked for then, and
    // seen again later, the next.
    let mut runners = Runners::new(SEED, true);
    let unseen = Some(Grounded::Unseen);
    let (next, _) = runners.tend(now, wall(hour, at), unseen, None, true);
    assert_eq!(next, Next::Nothing);
    let (next, _) = runners.tend(now, wall(hour, at + 5.0), None, Some(BAND), true);
    assert_eq!(
        next,
        Next::At(now + Duration::from_secs_f64(after - at - 5.0))
    );
    // No room for them at their moment: missed too.
    let mut runners = Runners::new(SEED, true);
    let low = Band { room: 20.0, ..BAND };
    runners.tend(now, wall(hour, at), None, Some(low), true);
    assert!(!runners.busy());
    // A little late (the app was busy), it still sets out.
    let mut runners = Runners::new(SEED, true);
    let (next, _) = runners.tend(now, wall(hour, at + 1.5), None, Some(BAND), true);
    assert_eq!(next, Next::Flying);
}

#[test]
fn a_long_stretch_of_the_clock_has_about_one_of_each_an_hour_and_a_chase_every_three() {
    // A day of the clock, looked at every half second as a window does
    // that is drawn now and then; each visit gone through to its end.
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
        runners.tend(now, wall(hour, into), None, Some(BAND), true);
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
            let (next, cues) = runners.tend(now, wall, Some(grounded), None, true);
            assert_eq!(next, Next::Nothing);
            assert!(cues.is_empty() && !runners.busy());
        }
        // One under way is over at once.
        runners.start(now, Kind::Chase, 1, &BAND, None);
        let (next, _) = runners.tend(now, wall(HOUR, 10.0), Some(grounded), None, true);
        assert_eq!(next, Next::Nothing);
        assert!(!runners.busy() && runners.look(now).is_none());
        assert_eq!(
            runners.describe(now, wall(HOUR, 10.0), Some(grounded), 2.0, None),
            format!("runner: none: {}", grounded.why())
        );
    }
    // Offscreen none come by the clock, only those asked for.
    let mut runners = Runners::new(SEED, false);
    for hours in 0..48 {
        let hour = HOUR + hours * 3600;
        for (at, _) in moments(SEED, santa::SEED, hour) {
            let (next, _) = runners.tend(now, wall(hour, at), None, Some(BAND), true);
            assert_eq!(next, Next::Nothing);
            assert!(!runners.busy());
        }
    }
}

#[test]
fn a_visit_is_over_once_the_window_is_not_seen_and_never_carries_on_from_half_way() {
    let start = Instant::now();
    let (hour, at) = an_hour_with(Kind::Reindeer);
    let going = |runners: &mut Runners| {
        let (next, _) = runners.tend(start, wall(hour, at), None, Some(BAND), true);
        assert_eq!(next, Next::Flying);
        let half = start + secs(0.5);
        let (next, _) = runners.tend(half, wall(hour, at + 0.5), None, Some(BAND), true);
        assert_eq!(next, Next::Flying);
    };
    // Covered a second in: over, and not there when it is uncovered.
    let mut runners = Runners::new(SEED, true);
    going(&mut runners);
    let then = start + secs(1.0);
    runners.tend(
        then,
        wall(hour, at + 1.0),
        Some(Grounded::Unseen),
        None,
        true,
    );
    assert!(!runners.busy());
    runners.tend(then, wall(hour, at + 1.2), None, Some(BAND), true);
    assert!(!runners.busy());
    // The Mac sleeps in the middle of it: three hours later, gone.
    let mut runners = Runners::new(SEED, true);
    going(&mut runners);
    let woken = start + secs(0.6);
    runners.tend(
        woken,
        wall(hour + 3 * 3600, at + 0.6),
        None,
        Some(BAND),
        true,
    );
    assert!(!runners.busy());
    // The app stands still for more than a second: over as well.
    let mut runners = Runners::new(SEED, true);
    going(&mut runners);
    runners.tend(
        start + secs(2.0),
        wall(hour, at + 2.0),
        None,
        Some(BAND),
        true,
    );
    assert!(!runners.busy());
    // The window is made another size: over.
    let mut runners = Runners::new(SEED, true);
    going(&mut runners);
    let other = Band {
        viewport: (2000, 1600),
        ..BAND
    };
    runners.tend(
        start + secs(0.9),
        wall(hour, at + 0.9),
        None,
        Some(other),
        true,
    );
    assert!(!runners.busy());
    // One kept for a picture stays, but not in a window that cannot show
    // it.
    let mut runners = Runners::new(SEED, false);
    assert!(runners.start(start, Kind::Penguins, 4, &BAND, Some(0.4)));
    let (next, _) = runners.tend(start + secs(60.0), None, None, Some(BAND), true);
    assert_eq!(next, Next::Nothing);
    assert!(runners.look(start + secs(60.0)).is_some());
    runners.tend(start + secs(61.0), None, Some(Grounded::Unseen), None, true);
    assert!(runners.look(start + secs(61.0)).is_none());
}

#[test]
fn a_visit_asks_for_frames_only_while_something_in_it_moves() {
    let start = Instant::now();
    let mut runners = Runners::new(SEED, false);
    assert!(runners.start(start, Kind::Reindeer, 1, &BAND, None));
    let lasts = runners.visit.as_ref().unwrap().plan.lasts();
    let mut now = start;
    let (mut frames, mut waits) = (0, 0);
    loop {
        let (next, _) = runners.tend(now, None, None, Some(BAND), true);
        match next {
            Next::Flying => {
                frames += 1;
                now += Duration::from_micros(16_667);
            }
            Next::At(at) => {
                // While it stands still: a wake-up when it next looks
                // different, and it looks the same until then.
                assert!(at > now && at <= now + secs(STILL + 0.02), "{now:?} {at:?}");
                let before = at - Duration::from_millis(5);
                assert_eq!(runners.look(before), runners.look(now));
                waits += 1;
                now = at;
            }
            Next::Nothing => break,
        }
    }
    assert!(waits >= 6, "{waits}");
    assert!((now - start).as_secs_f32() >= lasts);
    // (It stood still for three seconds of its visit.)
    assert!(frames as f32 <= (lasts - 3.0) * 61.0, "{frames} {lasts}");
    assert!(!runners.busy());
    let (next, _) = runners.tend(now, None, None, Some(BAND), true);
    assert_eq!(next, Next::Nothing);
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
            bank: 0.0,
        },
        Band {
            viewport: (1600, 1000),
            room: 50.0,
            scale: 2.0,
            tag: None,
            bank: 6.0,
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
fn the_reindeer_stops_in_the_first_half_clear_of_the_tag_and_looks_up_at_the_pet() {
    for seed in 0..300 {
        let plan = Plan::new(Kind::Reindeer, seed, &BAND).unwrap();
        let p = plan.pixel as f32;
        let wide = art::REINDEER.width as f32 * p;
        let (from, to) = BAND.tag.unwrap();
        let mut still = Vec::new();
        let mut looked = false;
        for (_, figures) in crossing(&plan) {
            let Some(figure) = figures.first() else {
                continue;
            };
            if figure.moving {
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
        bank: 0.0,
    };
    let plan = Plan::new(Kind::Reindeer, 1, &narrow).unwrap();
    assert!(crossing(&plan).all(|(_, figures)| figures.iter().all(|f| f.moving)));
    assert!(plan.cues().is_empty());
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
    let (_, cues) = runners.tend(start, None, None, Some(BAND), true);
    assert_eq!(cues, [Cue::Off]);
    assert!(runners.dog_out());
    let mut now = start;
    let mut all = Vec::new();
    while runners.busy() {
        now += Duration::from_millis(16);
        let (_, cues) = runners.tend(now, None, None, Some(BAND), true);
        all.extend(cues);
    }
    assert_eq!(all, [Cue::Chase, Cue::Back]);
    assert!(!runners.dog_out());
    assert!((now - start).as_secs_f32() >= lasts);
}

#[test]
fn they_fit_the_band_they_walk_in_or_do_not_come() {
    // At two pixels to a point, the snow's pixels are four across: the
    // tallest of them, seventeen of its own high and half of one free,
    // needs seventy of the band, less at a smaller size; under
    // thirty-five, none comes.
    for (room, pixel) in [
        (72.0, Some(4)),
        (70.0, Some(4)),
        (69.9, Some(3)),
        (52.5, Some(3)),
        (52.4, Some(2)),
        (35.0, Some(2)),
        (34.9, None),
        (0.0, None),
    ] {
        let band = Band { room, ..BAND };
        assert_eq!(band.pixel(Kind::Reindeer), pixel, "{room}");
    }
    assert_eq!(BAND.needs(Kind::Reindeer), 35.0);
    // On snow they are smaller, so as to stand on it, down to half size;
    // on snow deeper than that, as large as the band has room for, in
    // front of it.
    for (bank, pixel) in [
        (2.0, Some(4)),
        (2.5, Some(3)),
        (19.0, Some(3)),
        (20.0, Some(2)),
        (37.0, Some(2)),
        (38.0, Some(4)),
    ] {
        let band = Band { bank, ..BAND };
        assert_eq!(band.pixel(Kind::Reindeer), pixel, "{bank}");
    }
    // Penguins are lower: they come in a lower band.
    let low = Band { room: 30.0, ..BAND };
    assert_eq!(low.pixel(Kind::Penguins), Some(2));
    assert_eq!(low.pixel(Kind::Chase), None);
    // However deep the snow and whatever the band, a figure stands on a
    // whole pixel, no lower than the bottom edge and with its head in the
    // band; on the snow where that leaves it room.
    for pixel in 1..=4 {
        for high in [3, 13, 16, 17] {
            for room in (0..120).map(|room| room as f32) {
                for bank in (0..100).map(|bank| bank as f32 * 0.7) {
                    let lift = lift(bank, room, high, pixel);
                    assert!(lift >= 0.0 && lift.rem_euclid(pixel as f32) == 0.0);
                    let top = lift + (high as f32 + AIR) * pixel as f32;
                    if lift > 0.0 {
                        assert!(top <= room, "{bank} {room} {high} {pixel}");
                    }
                    if top + pixel as f32 <= room {
                        assert!((lift - bank).abs() <= pixel as f32 / 2.0);
                    }
                }
            }
        }
    }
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
    let (next, _) = runners.tend(now, wall(hour, 130.0), None, Some(BAND), true);
    assert_eq!(next, Next::Flying);
}

#[test]
fn the_window_is_looked_over_for_them_only_while_one_is_under_way_or_due() {
    let now = Instant::now();
    let (hour, at) = an_hour_with(Kind::Chase);
    let mut runners = Runners::new(SEED, true);
    assert!(!runners.wanted(wall(hour, at - 10.0)));
    assert!(runners.wanted(wall(hour, at)));
    assert!(runners.wanted(wall(hour, at + 1.9)));
    assert!(!runners.wanted(wall(hour, at + 2.0)));
    assert!(!runners.wanted(None));
    // Offscreen, none by the clock: only one under way.
    let mut offscreen = Runners::new(SEED, false);
    assert!(!offscreen.wanted(wall(hour, at)));
    offscreen.start(now, Kind::Penguins, 1, &BAND, None);
    assert!(offscreen.wanted(None));
    runners.tend(now, wall(hour, at), None, Some(BAND), true);
    assert!(runners.wanted(None) && runners.dog_out());
}
