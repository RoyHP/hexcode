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
/// looked at each step of it.
fn through(life: &mut Life, weather: Weather, seconds: f64) -> Vec<Option<Look>> {
    let steps = (seconds / drift::STEP) as usize;
    (0..steps)
        .map(|_| {
            life.step(weather, drift::STEP);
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
    let looks = through(&mut life, fall(1.0), 3.0 * 3600.0);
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
    // Nothing for the first few minutes, a head after some three quarters
    // of an hour, and all but the hat in an hour and a half or so.
    let first = |look: Option<Look>| {
        let step = looks.iter().position(|at| *at == look).unwrap();
        (step + 1) as f64 * drift::STEP / 60.0
    };
    assert!((4.0..10.0).contains(&first(named("mound"))));
    assert!((35.0..60.0).contains(&first(named("head"))));
    assert!((80.0..110.0).contains(&first(named("scarf"))));
    // And then it stands as it is, however long it snows.
    let more = through(&mut life, fall(1.2), 6.0 * 3600.0);
    assert_eq!(in_turn(&more), [named("scarf")]);
    // A heavier fall builds it sooner, by as much as it is heavier.
    let mut heavy = Life::default();
    let looks = through(&mut heavy, fall(1.5), 3.0 * 3600.0);
    let sooner = looks.iter().position(|at| *at == named("head")).unwrap();
    let head = first(named("head")) * 60.0 / drift::STEP;
    assert!((sooner as f64) < head * 0.75 && (sooner as f64) > head * 0.55);
}

#[test]
fn a_storm_leaves_it_a_hat_once_it_has_a_head_to_wear_it() {
    // A storm that finds a ball leaves no hat on it.
    let mut life = Life::default();
    through(&mut life, fall(1.0), 1200.0);
    assert_eq!(life.look(), named("ball"));
    let looks = through(&mut life, storm(), 600.0);
    assert!(looks.iter().flatten().all(|look| !look.wears.hat));
    assert!(!life.hat);
    // It builds on through the storm, and faster for it.
    assert_eq!(life.look(), named("two"));
    // No hat comes of an ordinary fall, however long.
    through(&mut life, fall(1.0), 2400.0);
    assert_eq!(life.look(), named("carrot"));
    // The next storm finds it with a head: the hat is on at its first
    // step, and stays when the storm is over.
    let looks = through(&mut life, storm(), 40.0);
    assert!(looks.iter().flatten().all(|look| look.wears.hat));
    through(&mut life, fall(1.0), 3600.0);
    assert_eq!(life.look(), with_hat("scarf"));
    // A storm whose wind is only rising or dropping is not one yet.
    let mut early = Life::default();
    through(&mut early, fall(1.0), 3600.0);
    for stage in [Stage::Building, Stage::Easing] {
        let weather = Weather {
            storm: Some(stage),
            ..storm()
        };
        through(&mut early, weather, 60.0);
        assert!(!early.hat, "{stage:?}");
    }
}

#[test]
fn when_little_lies_it_melts_away_and_begins_again_with_the_snow() {
    let mut life = Life::default();
    through(&mut life, fall(1.0), 2.0 * 3600.0);
    through(&mut life, storm(), 40.0);
    through(&mut life, fall(1.0), 1800.0);
    assert_eq!(life.look(), with_hat("scarf"));
    // A fall that is light for a moment does nothing: what lies is still
    // more than it melts under.
    through(&mut life, fall(0.5), 60.0);
    through(&mut life, fall(1.0), 1200.0);
    assert_eq!((life.look(), life.thawed), (with_hat("scarf"), 0.0));
    // One that stays light melts it: slumped, then its head tilting, then
    // a heap with what it wore on it, then nothing. Once it has begun it
    // goes on in an ordinary fall: here the snow is back half way through,
    // and the new one is begun as soon as the old has gone.
    let mut looks = through(&mut life, fall(0.5), 500.0);
    assert!(life.thawed > 0.0 && life.lying < THAWS_BELOW);
    looks.extend(through(&mut life, fall(1.1), 2400.0));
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
    // nothing for a while.
    let first = |look: Option<Look>| looks.iter().position(|at| *at == look).unwrap();
    let took = |from: usize, to: usize| (to - from) as f64 * drift::STEP;
    let (slumped, tilted) = (first(with_hat("slumped")), first(with_hat("tilted")));
    let (heap, gone) = (first(with_hat("heap")), first(None));
    assert!((MELTS - 8.0..=MELTS + 4.0).contains(&took(slumped, gone)));
    assert!((136.0..=144.0).contains(&took(slumped, tilted)));
    assert!((136.0..=144.0).contains(&took(tilted, heap)));
    assert!(took(gone, first(named("mound"))) > 120.0);
    // The new one has no hat: that went with the old.
    assert!(!life.hat && life.thawed == 0.0);

    // A fall that turns heavy while it melts mends it, once enough lies
    // again: back the way it went, as fast, and it stands as it stood,
    // hat and all.
    let mut mended = Life::default();
    through(&mut mended, fall(1.0), 2.0 * 3600.0);
    through(&mut mended, storm(), 40.0);
    through(&mut mended, fall(1.0), 1800.0);
    let mut looks = through(&mut mended, fall(0.5), 400.0);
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
    // So does a storm, however far gone it is.
    through(&mut mended, fall(0.5), 900.0);
    assert_eq!(mended.look(), with_hat("heap"));
    let looks = through(&mut mended, storm(), 1500.0);
    assert_eq!(looks.last(), Some(&with_hat("scarf")));
    assert!(looks.iter().all(Option::is_some));

    // One that had no head yet goes back the way it came.
    let mut small = Life::default();
    through(&mut small, fall(1.0), 2000.0);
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
    // Over two days of a seed's weather it never begins to melt but when
    // less lies than it melts under, and whenever so little lies under
    // one that stands, it melts (or has just melted away).
    let (mut melts, mut mended) = (0, 0);
    for seed in 1..=12 {
        let mut snowman = Snowman::default();
        let mut was = Life::default();
        for step in 1..(48 * 900) {
            let life = snowman.when(seed, f64::from(step) * drift::STEP);
            if life.thawed > 0.0 && was.thawed == 0.0 {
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
fn through_a_season_it_stands_most_of_the_time_and_melts_now_and_then() {
    let (mut steps, mut there, mut whole, mut finished) = (0u32, 0u32, 0u32, 0u32);
    let (mut melts, mut hats, mut changes) = (0u32, 0u32, 0u32);
    for seed in 1..=20 {
        let mut snowman = Snowman::default();
        let mut was = Life::default();
        for step in 1..(48 * 900) {
            let life = snowman.when(seed, f64::from(step) * drift::STEP);
            let look = life.look();
            steps += 1;
            there += u32::from(look.is_some());
            let built = look.filter(|look| look.form == Form::Whole);
            whole += u32::from(built.is_some());
            finished += u32::from(built.is_some_and(|look| look.wears.scarf && look.wears.hat));
            melts += u32::from(life.thawed > 0.0 && was.thawed == 0.0);
            hats += u32::from(life.hat && !was.hat);
            changes += u32::from(look != was.look());
            was = life;
        }
    }
    let part = |count: u32| f64::from(count) / f64::from(steps);
    // Something of it nearly always, all three balls for most of the
    // time, and finished for more than two thirds of it.
    assert!(part(there) > 0.95, "{}", part(there));
    assert!(part(whole) > 0.8, "{}", part(whole));
    assert!(part(finished) > 0.66, "{}", part(finished));
    // In forty days of snow it melts a hundred times or so: once in some
    // hours, not once in minutes and not once in a week.
    let days = 20.0 * 2.0;
    let a_day = f64::from(melts) / days;
    assert!((1.5..6.0).contains(&a_day), "{a_day}");
    // Nearly every one got its hat.
    assert!(hats >= melts / 2 && hats <= melts + 20, "{hats} {melts}");
    // And its picture is made again some dozens of times a day: it
    // stands still.
    let a_day = f64::from(changes) / days;
    assert!((10.0..80.0).contains(&a_day), "{a_day}");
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
    assert_eq!(Form::Mound.wades(), 1);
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
/// its strip so many pixels high.
fn corner(room: f32) -> Corner {
    Corner {
        viewport: (2600, 1600),
        scale: 2.0,
        right: 2566.0,
        room,
    }
}

#[test]
fn it_has_its_place_whole_or_it_has_none() {
    // In a strip just high enough: on the bank's own pixels, its right
    // side a little in from where the windows end, and no higher than
    // the bottom edge.
    let place = corner(61.0).place().unwrap();
    assert_eq!((place.pixel, place.foot), (4, 1600.0));
    assert_eq!(place.left, 2552.0 - 17.0 * 4.0);
    assert_eq!(place.bounds(), ((2484.0, 1540.0), (2552.0, 1600.0)));
    // A pixel of the screen lower, and it is not there: never smaller,
    // never cut off.
    let low = corner(60.0).place();
    let Err(NoRoom::Low { room, needs }) = low else {
        panic!("{low:?}");
    };
    assert_eq!((room, needs), (30.0, 30.5));
    assert!(corner(0.0).place().is_err() && corner(-5.0).place().is_err());
    // In a higher strip it is in the same place, on the bottom edge: it
    // does not move.
    for room in [64.0, 65.0, 73.0, 112.0, 5000.0] {
        assert_eq!(corner(room).place(), Ok(place), "{room}");
    }
    // It stands a pixel deep in an ordinary fall's snow, and deeper in a
    // storm's bank: to the middle of its bottom ball, and no deeper.
    let wades = [0.0, 0.9, 2.0, 4.0, 4.1, 8.0, 8.5, 15.0, 24.0, f32::NAN];
    let wades = wades.map(|bank| place.wades(bank));
    assert_eq!(wades, [1, 1, 1, 1, 2, 2, 3, 3, 3, 1]);
    // A window too narrow for it has none.
    let narrow = Corner {
        viewport: (70, 1600),
        ..corner(80.0)
    };
    assert_eq!(narrow.place(), Err(NoRoom::Narrow));
    // Its pixels are the bank's at any scale: whole ones of the screen,
    // counted from the window's left edge and its bottom.
    for (scale, pixel) in [(1.0, 2), (1.25, 3), (1.5, 3), (2.0, 4), (3.0, 6)] {
        for right in [401.0, 777.5, 1290.0] {
            let corner = Corner {
                viewport: (1301, 807),
                scale,
                right,
                room: 140.0,
            };
            let place = corner.place().unwrap();
            assert_eq!(place.pixel, pixel);
            assert_eq!(place.left % pixel as f32, 0.0);
            let ((left, top), (right_side, bottom)) = place.bounds();
            assert_eq!((left, bottom), (place.left, 807.0));
            assert_eq!(807.0 - top, (HEIGHT as u32 * pixel) as f32);
            // (Six points in from where the windows end, and less than a
            // pixel of its own more.)
            let inset = right - right_side;
            let least = (6.0 * scale).round();
            assert!(inset >= least && inset < least + pixel as f32, "{inset}");
        }
    }
}
