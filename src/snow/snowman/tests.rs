use super::*;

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

/// The snowman of each of a seed's first storms.
fn plans(seed: u64, count: i64) -> Vec<Plan> {
    (0..count)
        .map(|spell| Plan::of(seed, spell, Storm::of(seed, spell)).unwrap())
        .collect()
}

/// A plan's snowman at a moment, every plow on time.
fn life(plan: &Plan, fallen: f64) -> Life {
    Life {
        seed: plan.seed,
        fallen,
        plan: Some(*plan),
        melts: Some(plan.melts),
        coming: Coming::Not,
    }
}

/// How long a stretch of a plan's storm takes by the clock on the wall.
fn took(plan: &Plan, from: f64, to: f64) -> f64 {
    wall(&plan.storm, from, to)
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

/// Every look of a snowman's life, in turn.
fn whole_life() -> Vec<Option<Look>> {
    vec![
        None,
        named("mound"),
        named("ball"),
        named("two"),
        named("head"),
        named("coal"),
        named("carrot"),
        named("arms"),
        named("scarf"),
        with_hat("scarf"),
        with_hat("slumped"),
        with_hat("tilted"),
        with_hat("heap"),
        None,
    ]
}

#[test]
fn only_a_storm_builds_one_and_each_storm_one() {
    for seed in 1..=6 {
        let mut snowman = Snowman::default();
        let mut looks = Vec::new();
        let mut spells = Vec::new();
        let mut fallen = 0.0;
        while fallen < 2.0 * 86_400.0 {
            let clock = Clock::at(seed, fallen);
            let look = snowman.at(&clock, Coming::Not).look();
            // Something of it only from its storm's start until a minute
            // after the plow has crossed: in a storm, or in the minute or
            // two after one, never in the long ordinary fall between.
            let (spell, storm) = spell_of(seed, fallen);
            if look.is_some() {
                let storm = storm.unwrap();
                let melts = storm.ends() + plow::AFTER + crossing();
                assert!(fallen >= storm.begins && fallen < melts + MELTS, "{seed}");
            }
            if let Some(storm) = storm
                && fallen >= storm.ends() + 200.0
            {
                assert_eq!(look, None, "{seed} at {fallen}");
            }
            looks.push(look);
            spells.push(spell);
            fallen += 2.0;
        }
        // Each storm's snowman goes through all of its life once, and
        // nothing comes before the first storm.
        let storms = *spells.last().unwrap();
        assert!(storms > 40, "{storms}");
        for spell in -1..storms {
            let of: Vec<_> = (looks.iter().zip(&spells))
                .filter(|(_, at)| **at == spell)
                .map(|(look, _)| *look)
                .collect();
            if spell == -1 {
                assert_eq!(in_turn(&of), [None], "{seed}");
            } else {
                assert_eq!(in_turn(&of), whole_life(), "{seed} {spell}");
            }
        }
        // A plan for each storm, and only once.
        assert_eq!(snowman.worked(), (storms + 1) as u64);
    }
}

#[test]
fn it_is_built_part_by_part_and_finished_three_quarters_through_the_storm() {
    for seed in [1, 2, 7, 0xfeed] {
        for plan in plans(seed, 12) {
            let storm = plan.storm;
            let lasts = took(&plan, storm.begins, storm.ends());
            assert!((239.0..361.0).contains(&lasts), "{lasts}");
            // The mound is there some ten to fifteen seconds after the
            // storm begins, and each part after it a twelfth of the storm
            // later (twenty to thirty seconds), the hat three quarters of
            // the way through.
            let first = took(&plan, storm.begins, plan.parts[0]);
            let share = lasts * FINISHED / (PARTS as f64 - 0.5);
            assert!((first - share / 2.0).abs() < 0.5, "{first} {share}");
            assert!((9.0..17.0).contains(&first), "{first}");
            for pair in plan.parts.windows(2) {
                let apart = took(&plan, pair[0], pair[1]);
                assert!((apart - share).abs() < 0.5, "{apart} {share}");
                assert!((20.0..32.0).contains(&apart), "{apart}");
            }
            let finished = took(&plan, storm.begins, plan.finished()) / lasts;
            assert!((finished - FINISHED).abs() < 0.005, "{finished}");
            // It is seen so: step by step through the storm, each part in
            // its turn, none left out and none gone back on.
            let mut looks = Vec::new();
            let mut at = storm.begins;
            while at < plan.melts {
                looks.push(life(&plan, at).look());
                at += 0.5;
            }
            assert_eq!(in_turn(&looks), whole_life()[..10], "{seed}");
            // Finished, it stands for the rest of the storm, the plow's
            // ten seconds and its crossing: a minute and a half to two.
            let stands = took(&plan, plan.finished(), plan.melts);
            assert!((85.0..125.0).contains(&stands), "{stands}");
        }
    }
}

#[test]
fn by_the_weather_alone_it_melts_in_a_minute_from_when_a_plow_on_time_has_crossed() {
    for plan in plans(3, 6) {
        let melts = plan.storm.ends() + plow::AFTER + crossing();
        assert_eq!(plan.melts, melts);
        let look = |at: f64| Snowman::when(3, at).look();
        let phase = |at: f64| Snowman::when(3, at).phase();
        assert_eq!(look(melts - 0.01), with_hat("scarf"));
        assert_eq!(phase(melts - 0.01), Phase::Finished);
        // Slumped as it begins, its head tilting a third of the way on,
        // a heap two thirds, and gone at the minute.
        assert_eq!(look(melts), with_hat("slumped"));
        assert_eq!(look(melts + 19.9), with_hat("slumped"));
        assert_eq!(look(melts + 20.1), with_hat("tilted"));
        assert_eq!(look(melts + 39.9), with_hat("tilted"));
        assert_eq!(look(melts + 40.1), with_hat("heap"));
        assert_eq!(look(melts + 59.9), with_hat("heap"));
        assert_eq!(phase(melts + 59.9), Phase::Thawing);
        assert_eq!(look(melts + MELTS), None);
        assert_eq!(phase(melts + MELTS), Phase::Gone);
        // (After a storm a second of fall is one of the wall's.)
        assert_eq!(took(&plan, melts, melts + MELTS), MELTS);
        // So too in the window, where the plow crosses until then.
        let mut snowman = Snowman::default();
        let window =
            |snowman: &mut Snowman, at: f64, coming| snowman.at(&Clock::at(3, at), coming).look();
        assert_eq!(
            window(&mut snowman, melts - 9.0, Coming::Crossing),
            with_hat("scarf")
        );
        assert_eq!(
            window(&mut snowman, melts, Coming::Not),
            with_hat("slumped")
        );
        assert_eq!(
            window(&mut snowman, melts + 41.0, Coming::Not),
            with_hat("heap")
        );
        // And nothing until the next storm.
        let next = Storm::of(3, plan.spell + 1).unwrap().begins;
        assert_eq!(phase(next - 0.01), Phase::Gone);
        assert_eq!(phase(next), Phase::Building);
    }
}

#[test]
fn a_late_plow_is_waited_for_and_one_that_does_not_come_is_not() {
    let plans = plans(5, 2);
    let (plan, other) = (&plans[0], &plans[1]);
    let own = plan.melts;
    // Before its moment nothing is decided, whatever is on its way.
    let mut hold = Hold::default();
    for coming in [Coming::Not, Coming::Waits, Coming::Crossing] {
        assert_eq!(hold.heed(plan, own - 5.0, coming), Some(own));
        assert_eq!(hold, Hold::default());
    }
    // No plow on its way at its moment (it has passed, or it does not
    // come): it melts from then, and a plow after that changes nothing.
    assert_eq!(hold.heed(plan, own, Coming::Not), Some(own));
    assert_eq!(hold.heed(plan, own + 5.0, Coming::Waits), Some(own));
    assert_eq!(hold.heed(plan, own + 9.0, Coming::Crossing), Some(own));
    // One that waits for its turn, or is still crossing, is waited for
    // until it has passed.
    for coming in [Coming::Waits, Coming::Crossing] {
        let mut hold = Hold::default();
        assert_eq!(hold.heed(plan, own + 0.1, coming), None);
        assert_eq!(hold.heed(plan, own + 30.0, Coming::Waits), None);
        assert_eq!(hold.heed(plan, own + 40.0, Coming::Crossing), None);
        assert_eq!(hold.melts(plan, own + 41.0), None);
        assert_eq!(hold.heed(plan, own + 58.0, Coming::Not), Some(own + 58.0));
        assert_eq!(hold.heed(plan, own + 70.0, Coming::Waits), Some(own + 58.0));
        assert_eq!(hold.melts(plan, own + 70.0), Some(own + 58.0));
    }
    // But not for ever: for as long as a plow waits at the most, and as
    // long as a crossing takes more for one crossing then.
    let mut hold = Hold::default();
    assert_eq!(hold.heed(plan, own, Coming::Waits), None);
    assert_eq!(hold.heed(plan, own + HOLDS - 0.1, Coming::Waits), None);
    assert_eq!(
        hold.heed(plan, own + HOLDS + 3.0, Coming::Waits),
        Some(own + HOLDS)
    );
    let mut hold = Hold::default();
    assert_eq!(hold.heed(plan, own, Coming::Waits), None);
    assert_eq!(hold.heed(plan, own + HOLDS + 3.0, Coming::Crossing), None);
    let latest = own + HOLDS + crossing();
    assert_eq!(
        hold.heed(plan, latest + 9.0, Coming::Crossing),
        Some(latest)
    );
    // First seen long after its moment (the snow put there), with a plow
    // still on its way: no later than that either.
    let mut hold = Hold::default();
    assert_eq!(
        hold.heed(plan, own + 900.0, Coming::Waits),
        Some(own + HOLDS)
    );
    // The snow put back before its moment, or on to the next storm:
    // nothing that was seen holds.
    let mut hold = Hold::default();
    assert_eq!(hold.heed(plan, own + 1.0, Coming::Waits), None);
    assert_eq!(hold.melts(other, other.melts + 1.0), Some(other.melts));
    assert_eq!(
        hold.heed(other, other.melts + 1.0, Coming::Not),
        Some(other.melts)
    );
    let mut hold = Hold::default();
    assert_eq!(hold.heed(plan, own + 1.0, Coming::Waits), None);
    assert_eq!(hold.heed(plan, own - 1.0, Coming::Waits), Some(own));
    assert_eq!(hold.heed(plan, own, Coming::Not), Some(own));

    // As the window has it: it stands finished while the plow waits and
    // crosses, and melts in a minute once it has passed.
    let mut snowman = Snowman::default();
    let at = |fallen: f64| Clock::at(5, fallen);
    let life = snowman.at(&at(own + 1.0), Coming::Waits);
    assert_eq!(
        (life.phase(), life.look()),
        (Phase::Finished, with_hat("scarf"))
    );
    assert_eq!(snowman.seen(&at(own + 1.0)), life);
    let life = snowman.at(&at(own + 50.0), Coming::Crossing);
    assert_eq!(life.phase(), Phase::Finished);
    assert!(
        life.describe().contains("the plow is crossing"),
        "{}",
        life.describe()
    );
    let life = snowman.at(&at(own + 70.0), Coming::Not);
    assert_eq!(life.look(), with_hat("slumped"));
    let life = snowman.at(&at(own + 70.0 + MELTS), Coming::Not);
    assert_eq!(life.phase(), Phase::Gone);
    // So, whatever happens to the plow, it never stands finished for
    // more than about five minutes.
    for seed in [1, 2, 7, 0xfeed] {
        for plan in self::plans(seed, 12) {
            let most = took(&plan, plan.finished(), plan.melts) + HOLDS + crossing();
            assert!(most < 5.0 * 60.0 + 10.0, "{most}");
        }
    }
}

/// The band under the sessions' windows of a window of 1300 by 800
/// points at two pixels to a point: room for the plow.
const BAND: plow::Band = plow::Band {
    viewport: (2600, 1600),
    room: 62.0,
    scale: 2.0,
};

/// The end of a seed's first storm, a frame every tenth of a second as
/// the window has it: the queue, a real plow taking its turn, and the
/// snowman, with something else (a reindeer) on for `busy` seconds from
/// the plow's moment. Returns, from that moment, when the plow set out,
/// when it had crossed and when the snowman began to melt; and checks at
/// every frame that it never melts while the plow is crossing.
fn past_the_plow(seed: u64, busy: f64) -> (f64, f64, f64) {
    use crate::turns::{Act, Facts, Turns};
    let plan = plans(seed, 1)[0];
    let moment = plan.storm.ends() + plow::AFTER;
    let start = std::time::Instant::now();
    let mut turns = Turns::default();
    let mut plow = plow::Plow::default();
    let mut snowman = Snowman::default();
    let (mut set_out, mut crossed, mut melts) = (None, None, None);
    for frame in 0..6000u64 {
        let since = frame as f64 / 10.0 - 2.0;
        let now = start + std::time::Duration::from_millis(frame * 100);
        let clock = Clock::at(seed, moment + since);
        let facts = |plow: &plow::Plow| {
            let mut facts = Facts::default();
            facts.on[Act::Reindeer.index()] = since < busy;
            facts.on[Act::Plow.index()] = plow.driving();
            facts
        };
        turns.tend(now, &facts(&plow));
        plow.tend_in_turn(now, None, &clock, Some(BAND), &mut turns);
        turns.settle(now, &facts(&plow));
        let coming = if plow.driving() {
            Coming::Crossing
        } else if plow.waits() {
            Coming::Waits
        } else {
            Coming::Not
        };
        let life = snowman.at(&clock, coming);
        if plow.driving() {
            set_out.get_or_insert(since);
            assert_eq!(life.phase(), Phase::Finished, "{since}");
        } else if set_out.is_some() {
            crossed.get_or_insert(since);
        } else {
            assert_eq!(life.phase(), Phase::Finished, "{since}");
        }
        if life.phase() == Phase::Thawing {
            melts.get_or_insert(since);
        }
        if life.phase() == Phase::Gone {
            assert!(since >= melts.unwrap() + MELTS - 0.15, "{since}");
            return (set_out.unwrap(), crossed.unwrap(), melts.unwrap());
        }
    }
    panic!("it never went");
}

#[test]
fn with_a_real_plow_it_melts_as_soon_as_the_plow_has_crossed_on_time_or_late() {
    for seed in [1, 2, 7] {
        // On time: the plow sets out at its moment, and it melts as the
        // plow is out of sight, which is its own moment.
        let (set_out, crossed, melts) = past_the_plow(seed, -10.0);
        assert!(set_out.abs() <= 0.15, "{set_out}");
        assert!((crossed - set_out - crossing()).abs() <= 0.15, "{crossed}");
        assert!(melts >= crossed && melts - crossed <= 0.15, "{melts}");
        // Held back behind a reindeer and the pause after it: it stands
        // until the late plow has crossed, and melts then.
        let (set_out, crossed, melts) = past_the_plow(seed, 20.0);
        let least = 20.0 + crate::turns::PAUSE.0;
        assert!(set_out >= least && set_out <= HOLDS, "{set_out}");
        assert!(melts >= crossed && melts - crossed <= 0.15, "{melts}");
    }
}

#[test]
fn where_it_is_in_its_time_is_said_with_what_comes_next() {
    let plan = plans(1, 1)[0];
    let said = |at: f64| Snowman::when(1, at).describe();
    let before = said(plan.storm.begins - 120.0);
    assert!(
        before.starts_with("waiting; the next storm builds the next, in 2.0 min"),
        "{before}"
    );
    let building = said(plan.parts[2] + 1.0);
    assert!(
        building.starts_with("building; the head in ") && building.ends_with("; 3 of 9 parts"),
        "{building}"
    );
    let finished = said(plan.melts - 30.0);
    assert_eq!(
        finished,
        "finished; it melts in 30s, when the plow has been by"
    );
    // With a plow on its way, it says so, and when it melts at the latest.
    let mut snowman = Snowman::default();
    let clock = Clock::at(1, plan.melts - 30.0);
    let waits = snowman.at(&clock, Coming::Waits).describe();
    let latest = HOLDS + 30.0;
    assert_eq!(
        waits,
        format!(
            "finished; the plow is waiting for its turn, and it melts once that has passed, in {latest:.0}s at the latest"
        )
    );
    assert_eq!(snowman.seen(&clock).describe(), waits);
    let clock = Clock::at(1, plan.melts + 10.0);
    let crossing = snowman.at(&clock, Coming::Crossing).describe();
    let latest = HOLDS + super::crossing() - 10.0;
    assert_eq!(
        crossing,
        format!(
            "finished; the plow is crossing, and it melts once that has passed, in {latest:.0}s at the latest"
        )
    );
    let thawing = said(plan.melts + 25.0);
    assert!(
        thawing.starts_with("thawing; it is a heap in 15s, gone in 35s"),
        "{thawing}"
    );
    let heap = said(plan.melts + 50.0);
    assert_eq!(heap, "thawing; it is gone in 10s");
    let gone = said(plan.melts + MELTS);
    assert!(gone.starts_with("gone; the next storm builds the next, in "));
    for name in ["waiting", "building", "finished", "thawing", "gone"] {
        assert_eq!(Phase::named(name).map(Phase::name), Some(name));
    }
    for old in ["ending", "resting", "melting"] {
        assert_eq!(Phase::named(old), None);
    }
}

#[test]
fn the_next_moment_of_each_phase_can_be_found_to_be_shown() {
    for seed in [1, 2, 7] {
        // Before the first storm it waits, and never again.
        assert_eq!(Snowman::next(seed, 0.0, Phase::Waiting), Some(0.0));
        let first = plans(seed, 1)[0].storm.begins;
        assert_eq!(Snowman::next(seed, first, Phase::Waiting), None);
        // Asked for in the storm's first moments, it is the mound's.
        let found = Snowman::next(seed, first, Phase::Building).unwrap();
        assert_eq!(found, plans(seed, 1)[0].parts[0]);
        let mut from = 0.0;
        for (phase, look) in [
            (Phase::Building, named("mound")),
            (Phase::Finished, with_hat("scarf")),
            (Phase::Thawing, with_hat("slumped")),
            (Phase::Gone, None),
            (Phase::Building, named("mound")),
        ] {
            let found = Snowman::next(seed, from, phase).unwrap();
            assert!(found >= from);
            let life = Snowman::when(seed, found);
            assert_eq!(
                (life.phase(), life.look()),
                (phase, look),
                "{seed} {phase:?}"
            );
            from = found + 0.5;
        }
    }
}

#[test]
fn it_is_the_same_whenever_it_is_asked_for() {
    for seed in [1, 2, 7, 0xfeed] {
        // Carried on from frame to frame, as the window does, and asked
        // about earlier moments and another seed: each is what it is.
        let mut carried = Snowman::default();
        let mut fallen = 0.0;
        let mut asked = 0;
        while fallen < 5.0 * 3600.0 {
            let clock = Clock::at(seed, fallen);
            assert_eq!(carried.at(&clock, Coming::Not), Snowman::when(seed, fallen));
            assert_eq!(carried.seen(&clock), Snowman::when(seed, fallen));
            fallen += 0.1 + f64::from(asked % 13) * 1.7;
            asked += 1;
        }
        let back = Clock::at(seed, 1234.0);
        assert_eq!(carried.at(&back, Coming::Not), Snowman::when(seed, 1234.0));
        let other = Clock::at(seed + 1, fallen);
        assert_eq!(
            carried.at(&other, Coming::Not),
            Snowman::when(seed + 1, fallen)
        );
        // No moment is too odd to ask about.
        for odd in [-5.0, f64::NAN, 0.0, f64::NEG_INFINITY] {
            assert_eq!(Snowman::when(seed, odd).phase(), Phase::Waiting);
            assert_eq!(Snowman::when(seed, odd).look(), None);
        }
        for far in [1e12, 1e300, f64::INFINITY] {
            let life = Snowman::when(seed, far);
            assert!(life.look().is_none() || life.phase() != Phase::Waiting);
            let _ = life.describe();
            let _ = Snowman::next(seed, far, Phase::Building);
        }
    }
    // A clock says the same as its seed and its moment do.
    let clock = Clock::at(1, 3836.0);
    assert_eq!(
        Snowman::default().at(&clock, Coming::Not),
        Snowman::when(1, 3836.0)
    );
}

#[test]
fn through_a_season_it_is_there_only_now_and_then_and_its_picture_changes_little() {
    // (By the clock on the wall: a storm gets through its seconds of
    // fall faster.)
    let (mut seconds, mut there, mut finished, mut changes) = (0.0, 0.0, 0.0, 0u64);
    let mut storms = 0;
    for seed in 1..=10 {
        let mut snowman = Snowman::default();
        let mut was = None;
        let mut fallen = 0.0;
        while fallen < 86_400.0 {
            let life = snowman.at(&Clock::at(seed, fallen), Coming::Not);
            let wall = 2.0 / crate::snow::weather(seed, fallen).speed;
            let look = life.look();
            seconds += wall;
            there += if look.is_some() { wall } else { 0.0 };
            finished += if life.phase() == Phase::Finished {
                wall
            } else {
                0.0
            };
            changes += u64::from(look != was);
            was = look;
            fallen += 2.0;
        }
        storms += snowman.worked();
    }
    // A storm every forty minutes or so, and something of it for some
    // six minutes of each, finished for one and a half to two of them.
    let part = |count: f64| count / seconds;
    assert!((0.1..0.2).contains(&part(there)), "{}", part(there));
    assert!(
        (0.025..0.06).contains(&part(finished)),
        "{}",
        part(finished)
    );
    // Its picture is made again thirteen times a storm: nine parts, three
    // forms of melting, and gone. (A day's last storm may not be over.)
    assert!(
        changes <= 13 * storms && changes > 13 * (storms - 10),
        "{changes} {storms}"
    );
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
