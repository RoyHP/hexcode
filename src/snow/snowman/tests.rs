use super::*;

/// A weather with no storm in it, so heavy a fall.
fn fall(amount: f64) -> Weather {
    Weather {
        amount,
        speed: 1.0,
        lean: 0.0,
        storm: None,
    }
}

/// A storm at its height.
fn storm() -> Weather {
    Weather {
        amount: 4.0,
        speed: 2.5,
        lean: 0.3,
        storm: Some(Stage::Height),
    }
}

/// Let a weather last so many seconds of fall, and say how the snowman
/// looked at each step of it: as luck has it, of every chance in its
/// time the middling one.
fn through(life: &mut Life, weather: Weather, seconds: f64) -> Vec<Option<Look>> {
    lucky(life, weather, seconds, 0.5)
}

/// The same, with every chance in its time so: 0 the least, 1 the most.
fn lucky(life: &mut Life, weather: Weather, seconds: f64, luck: f64) -> Vec<Option<Look>> {
    let steps = (seconds / drift::STEP) as usize;
    (0..steps)
        .map(|_| {
            life.step(weather, drift::STEP, luck);
            life.look()
        })
        .collect()
}

/// The looks one after another, each once.
fn in_turn(looks: &[Option<Look>]) -> Vec<Option<Look>> {
    let mut each = looks.to_vec();
    each.dedup();
    each
}

fn named(name: &str) -> Option<Look> {
    Some(Look::named(name, false).unwrap())
}

fn with_hat(name: &str) -> Option<Look> {
    Some(Look::named(name, true).unwrap())
}

/// The snowman of a seed at a moment, summed from where the snow began.
fn at(seed: u64, fallen: f64) -> Life {
    Snowman::default().when(seed, fallen)
}

#[test]
fn every_picture_is_drawn_whole_and_in_colours_there_are() {
    let known = |c: char| c == '.' || art::PALETTE.iter().any(|(key, _)| *key == c);
    let forms = [
        Form::Mound,
        Form::Ball,
        Form::Two,
        Form::Whole,
        Form::Slumped,
        Form::Tilted,
        Form::Heap,
    ];
    for form in forms {
        let rows = form.rows();
        assert!(rows.len() <= HEIGHT, "{form:?}");
        for row in rows {
            assert_eq!(row.chars().count(), WIDTH, "{form:?}: {row}");
            assert!(row.chars().all(known), "{form:?}: {row}");
        }
        // It stands on its last row: the outline under it, and nothing
        // else in that row.
        let last = rows.last().unwrap();
        assert!(last.chars().all(|c| c == '.' || c == 'k'), "{form:?}");
        assert!(last.contains('k'), "{form:?}");
        // Only one with a head, or the heap of one, wears anything; and
        // all it wears is within the picture, the hat too.
        assert_eq!(form.worn().is_some(), form.dressed(), "{form:?}");
        let Some(worn) = form.worn() else { continue };
        let each = [worn.arms, worn.coal, worn.scarf, worn.carrot, worn.hat];
        for piece in each.into_iter().flatten() {
            assert!(!piece.rows.is_empty(), "{form:?}");
            assert!(piece.at.1 + piece.rows.len() <= HEIGHT, "{form:?}");
            for row in piece.rows {
                assert!(piece.at.0 + row.chars().count() <= WIDTH, "{form:?}: {row}");
                assert!(row.chars().all(known), "{form:?}: {row}");
            }
        }
    }
    // The highest of them, hat and all, is as high as the picture.
    let finished = picture(Look::named("finished", false).unwrap());
    assert_eq!(finished.len(), WIDTH * HEIGHT * 4);
    assert!(finished[..WIDTH * 4].chunks(4).any(|pixel| pixel[3] != 0));
}

#[test]
fn each_stage_looks_unlike_every_other() {
    let stages = [
        "mound", "ball", "two", "head", "coal", "carrot", "arms", "scarf", "slumped", "tilted",
        "heap",
    ];
    let mut pictures: Vec<(String, Vec<u8>)> = Vec::new();
    for name in stages {
        for hat in [false, true] {
            let Some(look) = Look::named(name, hat) else {
                panic!("{name}");
            };
            // (One with no head has no hat to tell it by.)
            if hat && !look.wears.hat {
                continue;
            }
            pictures.push((look.describe(), picture(look)));
        }
    }
    assert_eq!(pictures.len(), 3 + 8 * 2);
    for (index, (name, picture)) in pictures.iter().enumerate() {
        for (other, same) in &pictures[..index] {
            assert_ne!(picture, same, "{name} and {other}");
        }
    }
    // What a melting one wore is in the picture of what is left of it.
    let bare = |form| Look {
        form,
        wears: Wears::default(),
    };
    for form in [Form::Slumped, Form::Tilted, Form::Heap] {
        let coal = Wears {
            coal: true,
            ..Wears::default()
        };
        assert_ne!(picture(bare(form)), picture(Look { form, wears: coal }));
    }
    // And one with no head is drawn the same whatever it is said to wear.
    let all = Wears {
        coal: true,
        carrot: true,
        arms: true,
        scarf: true,
        hat: true,
    };
    for form in [Form::Mound, Form::Ball, Form::Two] {
        assert_eq!(picture(bare(form)), picture(Look { form, wears: all }));
    }
}

#[test]
fn it_is_built_stage_by_stage_as_the_snow_falls_and_not_in_minutes() {
    // An ordinary fall, with no storm: each stage in its turn, none left
    // out and none gone back on, and no hat.
    let mut life = Life::default();
    let looks = through(&mut life, fall(1.0), 1.5 * 3600.0);
    let order = [
        None,
        named("mound"),
        named("ball"),
        named("two"),
        named("head"),
        named("coal"),
        named("carrot"),
        named("arms"),
        named("scarf"),
    ];
    assert_eq!(in_turn(&looks), order);
    // Nothing for the first few minutes (until enough lies), a head
    // after some twenty-five, and all but the hat in some three quarters
    // of an hour: from the mound to the scarf, half an hour to three
    // quarters.
    let first = |look: Option<Look>| {
        let step = looks.iter().position(|at| *at == look).unwrap();
        (step + 1) as f64 * drift::STEP / 60.0
    };
    assert!((4.0..9.0).contains(&first(named("mound"))));
    assert!((20.0..30.0).contains(&first(named("head"))));
    let building = first(named("scarf")) - first(named("mound"));
    assert!((30.0..45.0).contains(&building), "{building}");
    assert_eq!(life.phase(), Phase::Finished);
    // A heavier fall builds it sooner, by as much as it is heavier.
    let mut heavy = Life::default();
    let looks = through(&mut heavy, fall(1.5), 2.0 * 3600.0);
    let sooner = looks.iter().position(|at| *at == named("scarf")).unwrap();
    let scarf = first(named("scarf")) * 60.0 / drift::STEP;
    assert!((sooner as f64) < scarf * 0.8 && (sooner as f64) > scarf * 0.55);
    // And a storm, with four times the snow, much sooner: it is finished
    // in a quarter of an hour by the clock on the wall.
    let mut stormy = Life {
        lying: 4.0,
        ..Life::default()
    };
    let looks = through(&mut stormy, storm(), 3600.0);
    let wall = looks
        .iter()
        .position(|at| *at == with_hat("scarf"))
        .unwrap() as f64
        * drift::STEP
        / storm().speed;
    assert!((8.0 * 60.0..15.0 * 60.0).contains(&wall), "{wall}");
}

#[test]
fn a_storm_leaves_it_a_hat_once_it_has_a_head_to_wear_it() {
    // A storm that finds a ball leaves no hat on it.
    let mut life = Life::default();
    through(&mut life, fall(1.0), 700.0);
    assert_eq!(life.look(), named("ball"));
    let looks = through(&mut life, storm(), 300.0);
    assert!(looks.iter().flatten().all(|look| !look.wears.hat));
    assert!(!life.hat);
    // It builds on through the storm, and faster for it.
    assert_eq!(life.look(), named("two"));
    // No hat comes of an ordinary fall.
    through(&mut life, fall(1.0), 400.0);
    assert_eq!(life.look(), named("head"));
    // The next storm finds it with a head: the hat is on at its first
    // step, and stays when the storm is over.
    let looks = through(&mut life, storm(), 40.0);
    assert!(looks.iter().flatten().all(|look| look.wears.hat));
    through(&mut life, fall(1.0), 1200.0);
    assert_eq!(life.look(), with_hat("scarf"));
    // A storm that comes when it is finished leaves one too.
    let mut finished = Life::default();
    through(&mut finished, fall(1.0), 3000.0);
    assert_eq!(finished.look(), named("scarf"));
    through(&mut finished, storm(), 40.0);
    assert_eq!(finished.look(), with_hat("scarf"));
    // A storm whose wind is only rising or dropping is not one yet.
    let mut early = Life::default();
    through(&mut early, fall(1.0), 1800.0);
    for stage in [Stage::Building, Stage::Easing] {
        let weather = Weather {
            storm: Some(stage),
            ..storm()
        };
        through(&mut early, weather, 60.0);
        assert!(!early.hat, "{stage:?}");
    }
}

/// A snowman built in an ordinary fall, with the hat a storm left it.
fn finished() -> Life {
    let mut life = Life::default();
    through(&mut life, fall(1.0), 3000.0);
    through(&mut life, storm(), 40.0);
    through(&mut life, fall(1.0), 600.0);
    assert_eq!(life.look(), with_hat("scarf"));
    life
}

#[test]
fn a_finished_one_stands_its_time_then_melts_and_the_next_waits_an_hour_or_two() {
    for luck in [0.0, 0.5, 1.0] {
        // From when it is finished, it stands three quarters of an hour to
        // an hour and a half, as its chance has it, however it snows: here
        // a heavy fall.
        let mut life = Life::default();
        let built = lucky(&mut life, fall(1.0), 3000.0, luck);
        let finished = built.iter().position(|at| *at == named("scarf")).unwrap();
        let stands = STANDS.0 + (STANDS.1 - STANDS.0) * luck;
        assert_eq!(life.stands, stands);
        assert_eq!(life.phase(), Phase::Finished);
        let mut looks = built[finished..].to_vec();
        looks.extend(lucky(&mut life, fall(1.7), 4.0 * 3600.0, luck));
        let first = |look: Option<Look>| looks.iter().position(|at| *at == look).unwrap();
        let took = |from: usize, to: usize| (to - from) as f64 * drift::STEP;
        let melts = first(named("slumped"));
        assert!(
            (took(0, melts) - stands).abs() <= 2.0 * drift::STEP,
            "{luck}"
        );
        // Then it melts in ten minutes, whatever the weather: a heavy
        // fall mends nothing now. Slumped, tilted, a heap, a third of the
        // time each, and gone.
        let ended = [
            named("scarf"),
            named("slumped"),
            named("tilted"),
            named("heap"),
            None,
            named("mound"),
        ];
        assert_eq!(in_turn(&looks)[..6], ended, "{luck}");
        let gone = melts + looks[melts..].iter().position(Option::is_none).unwrap();
        assert!(
            (took(melts, gone) - ENDS).abs() <= 2.0 * drift::STEP,
            "{luck}"
        );
        let tilts = first(named("tilted"));
        assert!((took(melts, tilts) - ENDS / 3.0).abs() <= 2.0 * drift::STEP);
        // And the next is begun an hour or two later, as its chance has
        // it, though it snows heavily all the while.
        let rests = RESTS.0 + (RESTS.1 - RESTS.0) * luck;
        let begun = first(named("mound"));
        let waited = took(gone, begun);
        assert!(
            waited >= rests && waited <= rests + 60.0,
            "{luck}: {waited}"
        );
    }
    // In a storm, all of that is by the clock on the wall: the snow's own
    // clock goes two and a half times as fast.
    let mut life = finished();
    life.stood = life.stands;
    let looks = through(&mut life, storm(), 2.0 * ENDS * storm().speed);
    let gone = looks.iter().position(Option::is_none).unwrap() as f64 * drift::STEP;
    assert!(
        (gone / storm().speed - ENDS).abs() <= 2.0 * drift::STEP,
        "{gone}"
    );
    assert_eq!(life.phase(), Phase::Resting);
    // Nothing is given a hat or built while it rests.
    through(&mut life, storm(), 600.0);
    assert_eq!((life.look(), life.packed, life.hat), (None, 0.0, false));
}

#[test]
fn when_little_lies_it_melts_away_and_begins_again_with_the_snow() {
    let mut life = finished();
    // A fall that is light for a moment does nothing: what lies is still
    // more than it melts under.
    through(&mut life, fall(0.5), 60.0);
    through(&mut life, fall(1.0), 600.0);
    assert_eq!((life.look(), life.thawed), (with_hat("scarf"), 0.0));
    // One that stays light melts it, after a few minutes: slumped, then
    // its head tilting, then a heap with what it wore on it, then
    // nothing. Once it has begun it goes on in an ordinary fall: here
    // the snow is back half way through, and the new one is begun as
    // soon as the old has gone and enough lies.
    let mut looks = through(&mut life, fall(0.5), 500.0);
    let light = looks
        .iter()
        .position(|at| *at != with_hat("scarf"))
        .unwrap();
    let minutes = light as f64 * drift::STEP / 60.0;
    assert!((2.0..4.0).contains(&minutes), "{minutes}");
    assert!(life.thawed > 0.0 && life.lying < THAWS_BELOW && !life.ending);
    looks.extend(through(&mut life, fall(1.1), 900.0));
    let melted = [
        with_hat("scarf"),
        with_hat("slumped"),
        with_hat("tilted"),
        with_hat("heap"),
        None,
        named("mound"),
        named("ball"),
        named("two"),
    ];
    assert_eq!(in_turn(&looks), melted);
    // It takes seven minutes, a third of them for each, and then there is
    // nothing for a little while.
    let first = |look: Option<Look>| looks.iter().position(|at| *at == look).unwrap();
    let took = |from: usize, to: usize| (to - from) as f64 * drift::STEP;
    let (slumped, tilted) = (first(with_hat("slumped")), first(with_hat("tilted")));
    let (heap, gone) = (first(with_hat("heap")), first(None));
    assert!((MELTS - 8.0..=MELTS + 4.0).contains(&took(slumped, gone)));
    assert!((136.0..=144.0).contains(&took(slumped, tilted)));
    assert!((136.0..=144.0).contains(&took(tilted, heap)));
    assert!(took(gone, first(named("mound"))) > 30.0);
    // The new one has no hat: that went with the old.
    assert!(!life.hat && life.thawed == 0.0);

    // A fall that turns heavy while it melts so mends it, once enough
    // lies again: back the way it went, as fast, and it stands as it
    // stood, hat and all.
    let mut mended = finished();
    let mut looks = through(&mut mended, fall(0.5), 260.0);
    assert_eq!(mended.look(), with_hat("slumped"));
    looks.extend(through(&mut mended, fall(1.7), 1200.0));
    let back = [
        with_hat("scarf"),
        with_hat("slumped"),
        with_hat("tilted"),
        with_hat("slumped"),
        with_hat("scarf"),
    ];
    assert_eq!(in_turn(&looks), back);
    assert_eq!((mended.thawed, mended.packed), (0.0, SCARF));
    assert_eq!(mended.phase(), Phase::Finished);
    // So does a storm, however far gone it is.
    through(&mut mended, fall(0.5), 720.0);
    assert_eq!(mended.look(), with_hat("heap"));
    let looks = through(&mut mended, storm(), 1500.0);
    assert_eq!(looks.last(), Some(&with_hat("scarf")));
    assert!(looks.iter().all(Option::is_some));

    // One that had no head yet goes back the way it came.
    let mut small = Life::default();
    through(&mut small, fall(1.0), 1100.0);
    assert_eq!(small.look(), named("two"));
    let looks = through(&mut small, fall(0.45), 1500.0);
    let back = [named("two"), named("ball"), named("mound"), None];
    assert_eq!(in_turn(&looks), back);
    // While so little lies, nothing is begun.
    assert_eq!(small.packed, 0.0);
    let looks = through(&mut small, fall(0.45), 3600.0);
    assert_eq!(in_turn(&looks), [None]);
    // And nothing melts that is not there.
    assert_eq!(small.thawed, 0.0);
}

#[test]
fn where_it_is_in_its_time_is_said_with_what_comes_next() {
    let mut life = Life::default();
    assert_eq!(life.phase(), Phase::Waiting);
    assert!(life.describe(1.0).starts_with("waiting; 0 of 2250"));
    through(&mut life, fall(1.0), 1200.0);
    assert_eq!(life.phase(), Phase::Building);
    assert!(
        life.describe(1.0).contains("; the next part in "),
        "{}",
        life.describe(1.0)
    );
    let mut life = finished();
    let said = life.describe(1.0);
    assert!(said.starts_with("finished; it melts in "), "{said}");
    life.stood = life.stands;
    through(&mut life, fall(1.0), 60.0);
    assert_eq!(life.phase(), Phase::Ending);
    assert!(
        life.describe(1.0).starts_with("ending; gone in 9."),
        "{}",
        life.describe(1.0)
    );
    through(&mut life, fall(1.0), ENDS);
    assert_eq!(life.phase(), Phase::Resting);
    assert!(
        life.describe(1.0)
            .starts_with("resting; the next is begun in ")
    );
    let mut thawing = finished();
    through(&mut thawing, fall(0.5), 260.0);
    assert_eq!(thawing.phase(), Phase::Thawing);
    for name in [
        "waiting", "building", "finished", "thawing", "ending", "resting",
    ] {
        assert_eq!(Phase::named(name).map(Phase::name), Some(name));
    }
    assert_eq!(Phase::named("melting"), None);
}

#[test]
fn the_next_moment_of_each_phase_can_be_found_to_be_shown() {
    for seed in [1, 2, 7] {
        let mut from = 0.0;
        for phase in [
            Phase::Building,
            Phase::Finished,
            Phase::Ending,
            Phase::Resting,
            Phase::Building,
        ] {
            let found = Snowman::next(seed, from, phase).unwrap();
            assert!(found >= from);
            assert_eq!(at(seed, found).phase(), phase, "{seed} {phase:?}");
            from = found;
        }
    }
}

#[test]
fn it_is_the_same_whenever_it_is_asked_for() {
    for seed in [1, 2, 7, 0xfeed] {
        // Carried on from frame to frame, a few steps at a time, as the
        // window does.
        let mut carried = Snowman::default();
        let (mut fallen, mut last) = (0.0, 0.0);
        let mut asked = 0;
        while fallen < 5.0 * 3600.0 {
            let life = carried.when(seed, fallen);
            // Asked again, it has nothing to sum.
            let summed = carried.summed();
            assert_eq!(carried.when(seed, fallen), life);
            assert_eq!(carried.summed(), summed);
            if asked % 97 == 0 {
                assert_eq!(life, at(seed, fallen), "{seed} at {fallen}");
            }
            last = fallen;
            fallen += 0.1 + f64::from(asked % 13) * 1.7;
            asked += 1;
        }
        // All of it was summed once, and no step twice.
        assert_eq!(carried.summed(), (last / drift::STEP).floor() as u64);
        // Asked about an earlier moment, about another seed, and about
        // this one again: each is what it is from the start.
        let now = carried.when(seed, last);
        assert_eq!(carried.when(seed, 1234.0), at(seed, 1234.0));
        assert_eq!(carried.when(seed + 1, last), at(seed + 1, last));
        assert_eq!(carried.when(seed, last), now);
        // It goes by whole steps, as the drift does.
        assert_eq!(at(seed, 4000.0), at(seed, 4003.9));
        // No moment is too odd to ask about.
        for odd in [-5.0, f64::NAN, 0.0, f64::NEG_INFINITY] {
            assert_eq!(Snowman::default().when(seed, odd), Life::default());
        }
    }
    // One absurdly far on is as far on as the sum goes, and no further.
    let mut far = Snowman::default();
    let furthest = far.when(1, FURTHEST * drift::STEP);
    assert_eq!(far.summed(), FURTHEST as u64);
    for further in [FURTHEST * drift::STEP * 2.0, 1e300, f64::INFINITY] {
        assert_eq!(far.when(1, further), furthest);
    }
    assert_eq!(far.summed(), FURTHEST as u64);
    // A clock says the same as its seed and its moment do.
    let clock = Clock::at(1, 3836.0);
    assert_eq!(Snowman::default().at(&clock), at(1, 3836.0));
}

#[test]
fn it_goes_by_the_snow_that_lies_as_the_drift_does() {
    // How much lies is the drift's own figure, all the way.
    for seed in [1, 2, 3] {
        let mut snowman = Snowman::default();
        for minute in (0..600).step_by(7) {
            let clock = Clock::at(seed, f64::from(minute) * 60.0);
            let (ours, theirs) = (snowman.at(&clock).lying, drift::lying(&clock, 0.0));
            assert!(
                (ours - theirs).abs() < 0.02,
                "{seed} at {minute}: {ours} {theirs}"
            );
        }
    }
    // Over two days of a seed's weather it never begins to melt early but
    // when less lies than it melts under, and whenever so little lies
    // under one that stands, it melts (or has just melted away).
    let (mut melts, mut mended) = (0, 0);
    for seed in 1..=12 {
        let mut snowman = Snowman::default();
        let mut was = Life::default();
        for step in 1..(48 * 900) {
            let life = snowman.when(seed, f64::from(step) * drift::STEP);
            if life.thawed > 0.0 && was.thawed == 0.0 && !life.ending {
                assert!(life.lying < THAWS_BELOW, "{seed} at {step}");
                assert!(was.look().is_some(), "{seed} at {step}");
                melts += 1;
            }
            if life.lying < THAWS_BELOW && was.look().is_some() {
                assert!(life.thawed > 0.0 || life.packed == 0.0, "{seed} at {step}");
            }
            // And it is mended only when much lies.
            if life.thawed < was.thawed && life.packed > 0.0 {
                assert!(life.lying >= MENDS, "{seed} at {step}");
                mended += 1;
            }
            // It is only ever added to while enough lies.
            if life.packed > was.packed {
                assert!(life.lying >= THAWS_BELOW && life.thawed == 0.0);
            }
            was = life;
        }
    }
    assert!(melts > 12 && mended > 0, "{melts} {mended}");
}

#[test]
fn through_a_season_one_stands_an_hour_or_so_and_after_a_while_another() {
    let (mut steps, mut there, mut finished, mut resting) = (0u32, 0u32, 0u32, 0u32);
    let (mut ends, mut early, mut hats, mut changes) = (0u32, 0u32, 0u32, 0u32);
    for seed in 1..=20 {
        let mut snowman = Snowman::default();
        let mut was = Life::default();
        for step in 1..(48 * 900) {
            let life = snowman.when(seed, f64::from(step) * drift::STEP);
            let look = life.look();
            steps += 1;
            there += u32::from(look.is_some());
            let built = look.filter(|look| look.form == Form::Whole);
            finished += u32::from(built.is_some_and(|look| look.wears.scarf));
            resting += u32::from(life.phase() == Phase::Resting);
            ends += u32::from(life.ending && !was.ending);
            early += u32::from(life.thawed > 0.0 && was.thawed == 0.0 && !life.ending);
            hats += u32::from(life.hat && !was.hat);
            changes += u32::from(look != was.look());
            was = life;
        }
    }
    let part = |count: u32| f64::from(count) / f64::from(steps);
    // Something of it for most of the time, finished for a good part of
    // it, and nothing between one and the next for a third or so.
    assert!(part(there) > 0.5, "{}", part(there));
    assert!(part(finished) > 0.25, "{}", part(finished));
    assert!((0.2..0.5).contains(&part(resting)), "{}", part(resting));
    // In forty days of snow, some five snowmen a day stand their time
    // and melt; and a few times a day one melts early, as the fall turns
    // light for a few minutes.
    let days = 20.0 * 2.0;
    let a_day = f64::from(ends) / days;
    assert!((3.0..9.0).contains(&a_day), "{a_day}");
    let a_day = f64::from(early) / days;
    assert!((2.0..12.0).contains(&a_day), "{a_day}");
    // Nearly every one got its hat.
    assert!(
        hats >= ends / 2 && hats <= ends + early + 20,
        "{hats} {ends}"
    );
    // And its picture is made again some dozens of times a day: it
    // stands still.
    let a_day = f64::from(changes) / days;
    assert!((20.0..200.0).contains(&a_day), "{a_day}");
}

#[test]
fn a_small_one_is_never_all_under_the_snow_before_it() {
    let forms = [
        Form::Mound,
        Form::Ball,
        Form::Two,
        Form::Whole,
        Form::Slumped,
        Form::Tilted,
        Form::Heap,
    ];
    for form in forms {
        // Two rows of it are over the snow at the least, and it is in
        // the snow a pixel deep at the least.
        let high = form.rows().len();
        assert!((1..=high - 2).contains(&form.wades()), "{form:?}");
    }
    // A mound and a heap are low, and the snow before them is too; the
    // others are in a storm's bank as deep as any is.
    assert!(Form::Mound.wades() < WADES);
    assert!(Form::Heap.wades() < WADES);
    for form in [Form::Ball, Form::Two, Form::Whole, Form::Slumped] {
        assert!(form.wades() >= WADES, "{form:?}");
    }
}

#[test]
fn a_look_is_named_as_a_step_names_it() {
    assert_eq!(Look::named("snowman", false), None);
    assert_eq!(Look::named("", true), None);
    let ball = Look::named("ball", true).unwrap();
    assert_eq!((ball.form, ball.wears), (Form::Ball, Wears::default()));
    let head = Look::named("head", true).unwrap();
    assert!(head.wears.hat && !head.wears.coal);
    let arms = Look::named("arms", false).unwrap();
    assert!(arms.wears.coal && arms.wears.carrot && arms.wears.arms);
    assert!(!arms.wears.scarf && !arms.wears.hat);
    assert_eq!(Look::named("finished", false), Look::named("scarf", true));
    assert_eq!(arms.describe(), "all three with coal, carrot, arms");
    assert_eq!(ball.describe(), "the bottom ball");
    let heap = Look::named("heap", true).unwrap();
    assert_eq!(
        heap.describe(),
        "a heap with coal, carrot, arms, scarf, hat"
    );
}

/// A corner of a window of 1300 by 800 points on a display of scale 2,
/// nothing to keep clear of left of `clear`.
fn corner(clear: f32) -> Corner {
    Corner {
        viewport: (2600, 1600),
        scale: 2.0,
        right: 2566.0,
        clear,
    }
}

#[test]
fn it_has_its_place_whole_or_it_has_none() {
    // In a window of ordinary size: on the bank's own pixels, its own
    // three of their four, its right side a little in from where the
    // windows end, on the bottom edge, a hundred and eighteen points high.
    let place = corner(0.0).place().unwrap();
    assert_eq!((place.pixel, place.grid, place.foot), (3, 4, 1600.0));
    assert_eq!(place.bounds(), ((2380.0, 1363.0), (2554.0, 1600.0)));
    assert_eq!(place.columns(), (WIDTH * 3).div_ceil(4));
    // Kept clear of what is to its left, it is smaller, and on the bank's
    // pixels still; and where it cannot be, it is not there at all.
    let kept = corner(2400.0).place().unwrap();
    assert_eq!((kept.pixel, kept.left), (2, 2436.0));
    assert_eq!(kept.columns(), WIDTH.div_ceil(2));
    assert_eq!(corner(2500.0).place(), Err(NoRoom::Narrow));
    let narrow = Corner {
        viewport: (60, 1600),
        ..corner(0.0)
    };
    assert_eq!(narrow.place(), Err(NoRoom::Narrow));
    // Never more than three tenths of the window high: smaller in a low
    // window, and none in one too low for pixels of the screen's own.
    for (high, pixel) in [(1000, Some(3)), (600, Some(2)), (500, Some(1)), (260, None)] {
        let low = Corner {
            viewport: (2600, high),
            ..corner(0.0)
        };
        let place = low.place();
        assert_eq!(place.map(|place| place.pixel).ok(), pixel, "{high}");
        if let Ok(place) = place {
            let ((_, top), (_, bottom)) = place.bounds();
            assert!(bottom - top <= high as f32 * 0.3);
        }
    }
    let low = Corner {
        viewport: (2600, 260),
        ..corner(0.0)
    };
    let Err(NoRoom::Low { room, needs }) = low.place() else {
        panic!();
    };
    assert_eq!(room, 130.0);
    assert!((needs - 131.7).abs() < 0.1, "{needs}");
    // It stands a pixel deep in an ordinary fall's snow, and deeper in a
    // storm's bank: as deep as the bank, to the middle of its bottom ball
    // and no deeper; a mound less deep, so as not to be under it.
    let wades = [0.0, 0.9, 2.0, 4.1, 15.0, 24.0, f32::NAN];
    let wades = wades.map(|bank| place.wades(bank, Form::Whole));
    assert_eq!(wades, [1, 1, 2, 5, 15, WADES, 1]);
    assert_eq!(place.wades(24.0, Form::Mound), Form::Mound.wades() * 3 / 4);
    assert_eq!(kept.wades(24.0, Form::Mound), Form::Mound.wades() / 2);
    // Its pixels are seven tenths of the bank's at any scale, made whole,
    // or smaller where the window is low: whole ones of the screen,
    // counted from the window's left edge and its bottom.
    for (scale, grid, pixel) in [
        (1.0, 2, 1),
        (1.25, 3, 2),
        (1.5, 3, 2),
        (2.0, 4, 3),
        (3.0, 6, 3),
    ] {
        for right in [401.0, 777.5, 1290.0] {
            let corner = Corner {
                viewport: (1301, 807),
                scale,
                right,
                clear: 0.0,
            };
            let place = corner.place().unwrap();
            assert_eq!((place.grid, place.pixel), (grid, pixel), "{scale}");
            assert_eq!(place.left % grid as f32, 0.0);
            let ((left, top), (right_side, bottom)) = place.bounds();
            assert_eq!((left, bottom), (place.left, 807.0));
            assert_eq!(807.0 - top, (HEIGHT as u32 * pixel) as f32);
            // (Six points in from where the windows end, and less than a
            // pixel of the bank's more.)
            let inset = right - right_side;
            let least = (6.0 * scale).round();
            assert!(inset >= least && inset < least + grid as f32, "{inset}");
        }
    }
}
