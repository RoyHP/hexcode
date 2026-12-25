use super::super::super::Next;
use super::super::{FADES, Ground, Home, Ledge, Look, MOST, STAYS, Shown, corner, stands_at};
use super::*;

/// A present's pixels at two pixels to a point.
const PIXEL: u32 = 4;
/// The clock on the wall when the present came to rest.
const WALL: f64 = 1_800_000_000.0;

/// A window with one session's window up, its top edge a long way
/// across, and the bottom of the app's window.
fn ground() -> Ground {
    Ground {
        ledges: vec![
            Ledge {
                home: Home::Window(1),
                y: 400.0,
                from: 100.0,
                to: 2400.0,
            },
            Ledge {
                home: Home::Floor,
                y: 1600.0,
                from: 20.0,
                to: 2580.0,
            },
        ],
        sessions: vec![1, 2],
        ..Ground::default()
    }
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// One present lying on the session's window from `now`.
fn lying(now: Instant) -> Present {
    let mut present = Present::default();
    present.rest(now, WALL, 0, Home::Window(1), 0.5);
    present
}

/// As many as there may be, on the window and at the bottom.
fn several(now: Instant) -> Present {
    let mut present = lying(now);
    for (design, home, share) in [(1, Home::Window(1), 0.2), (2, Home::Floor, 0.3)] {
        let more = (design, home, share);
        assert!(present.rest_another(now, WALL, more, &ground(), PIXEL));
    }
    assert_eq!(present.each().count(), MOST);
    present
}

/// The clock on the wall at `at`, for one that came to rest at `now`.
fn wall(now: Instant, at: Instant) -> f64 {
    WALL + at.saturating_duration_since(now).as_secs_f64()
}

/// What it asks for at `at`, the window seen.
fn tend(present: &mut Present, now: Instant, at: Instant) -> Next {
    present.tend(at, wall(now, at), None, &ground(), Some(PIXEL), 2.0)
}

fn look(present: &Present, now: Instant, at: Instant) -> Look {
    present
        .look(at, wall(now, at), &ground(), Some(PIXEL), 2.0)
        .unwrap()
}

/// The app as it runs with nothing else on: a frame when one is asked for,
/// and none between, for so long from `now`. At each frame, when it was,
/// and which move each present had under way after it, and since when.
type Seen = (Instant, Vec<Option<(Instant, Move)>>);

fn run(present: &mut Present, now: Instant, long: Duration) -> Vec<Seen> {
    let mut frames = Vec::new();
    let mut at = now;
    while at < now + long {
        let next = tend(present, now, at);
        let under = present.gifts.iter().map(|gift| gift.wiggle.under);
        frames.push((at, under.collect()));
        let Next::At(due) = next else {
            panic!("{next:?}");
        };
        assert!(due > at, "{due:?} {at:?}");
        at = due;
    }
    frames
}

/// The moves of the present numbered `which` in what was seen, one after
/// another.
fn moves(frames: &[Seen], which: usize) -> Vec<(Instant, Move)> {
    let mut moves: Vec<(Instant, Move)> = Vec::new();
    for (_, under) in frames {
        if let Some(under) = under[which]
            && moves.last() != Some(&under)
        {
            moves.push(under);
        }
    }
    moves
}

#[test]
fn each_moves_every_three_to_five_seconds_in_its_own_time_and_never_the_same_way_twice_running() {
    let now = Instant::now();
    let mut present = several(now);
    let frames = run(&mut present, now, ms(600_000));
    let mut times = std::collections::HashMap::new();
    let mut starts = Vec::new();
    for which in 0..MOST {
        let moves = moves(&frames, which);
        // The first within four seconds of coming to rest, and then one
        // every three to five from start to start: about four on the whole,
        // and all of that range used.
        assert!(moves[0].0 - now <= ms(3800));
        let gaps: Vec<f64> = moves
            .windows(2)
            .map(|pair| (pair[1].0 - pair[0].0).as_secs_f64())
            .collect();
        assert!(gaps.iter().all(|gap| (2.99..=5.01).contains(gap)));
        let mean = gaps.iter().sum::<f64>() / gaps.len() as f64;
        assert!((3.8..=4.2).contains(&mean), "{mean}");
        assert!(gaps.iter().any(|gap| *gap < 3.2) && gaps.iter().any(|gap| *gap > 4.8));
        // A second at the most, and still for most of the time.
        assert!(moves.iter().all(|(_, one)| one.lasts() <= ms(1000)));
        for pair in moves.windows(2) {
            assert_ne!(pair[0].1, pair[1].1, "the same twice running");
        }
        for (_, one) in &moves {
            *times.entry(*one).or_insert(0) += 1;
        }
        starts.push(moves);
    }
    // Each of the four comes, the glint less often than the others.
    let all: i32 = times.values().sum();
    let share = |one: Move| f64::from(times[&one]) / f64::from(all);
    assert!((0.10..=0.22).contains(&share(Move::Glint)), "{times:?}");
    for one in [Move::Rock, Move::Lid, Move::Bounce] {
        assert!((0.22..=0.34).contains(&share(one)), "{times:?}");
    }
    // They do not keep time together: two of them hardly ever begin at
    // the same moment.
    for a in 0..MOST {
        for b in 0..a {
            let together = starts[a].iter().filter(|(at, _)| {
                let near = |(other, _): &&(Instant, Move)| *at.max(other) - *at.min(other) < ms(50);
                starts[b].iter().any(|other| near(&other))
            });
            assert!(together.count() < 15, "{a} {b}");
        }
    }
}

#[test]
fn frames_are_asked_for_only_while_one_moves_and_when_one_begins() {
    let now = Instant::now();
    // Alone: for thirty-two minutes, a frame at each beat of a move, one as it
    // ends, and none between.
    let mut present = lying(now);
    let fades = now + STAYS - FADES;
    let frames = run(&mut present, now, STAYS - FADES);
    let moves = moves(&frames, 0);
    let beats = |one: Move| one.beats().len() + SINKS.len() + 1;
    let wanted: usize = moves.iter().map(|(_, one)| beats(*one)).sum();
    assert_eq!(frames.len() - 1, wanted);
    let during = |frame: &Instant| {
        moves
            .iter()
            .any(|(began, one)| (*began - LAG..=*began + one.lasts()).contains(frame))
    };
    assert!(frames[1..].iter().all(|(at, _)| during(at)));
    // That is about four a second on the whole, and in a move some fifteen,
    // a twentieth of a second apart.
    let secs = (STAYS - FADES).as_secs_f64();
    let rate = frames.len() as f64 / secs;
    assert!((3.0..=4.5).contains(&rate), "{rate}");
    // None runs into its fading.
    let (began, last) = moves.last().unwrap();
    assert!(*began + last.lasts() <= fades);
    // Where the window is drawn for the snow anyway, ten times a second,
    // none is asked for to begin one with: the move begins with the first
    // of the snow's that comes when it is due, and every other beat falls
    // on one of them. (Those come a little late, as they do; and now and
    // then there is a frame for something else, which begins none.)
    let mut present = several(now);
    let (mut own, mut snows, mut began) = (0, 0, 0);
    let mut flake = now;
    let mut due: Option<Instant> = None;
    let mut late = 0u64;
    while flake < now + ms(60_000) {
        let step = flake + ms(late % 3);
        late = late.wrapping_mul(7) + 5;
        let (at, moved) = match due {
            Some(due) if due < step => {
                own += 1;
                (due, false)
            }
            _ => {
                snows += 1;
                flake += ms(100);
                (step, true)
            }
        };
        if moved && snows % 3 == 0 {
            present.snowed(Some(false));
            tend(&mut present, now, at - ms(37));
        }
        present.snowed(Some(moved));
        let was: Vec<_> = present.gifts.iter().map(|gift| gift.wiggle.under).collect();
        let next = tend(&mut present, now, at);
        for (gift, was) in present.gifts.iter().zip(was) {
            let begins = gift.wiggle.under.is_some() && was.is_none();
            assert!(!begins || moved);
            began += usize::from(begins);
        }
        due = match next {
            Next::At(due) if due < now + STAYS - FADES - ms(1000) => Some(due),
            _ => None,
        };
        // Nothing is asked for while none of them moves.
        let moving = present.gifts.iter().any(|gift| gift.wiggle.under.is_some());
        assert_eq!(due.is_some(), moving);
    }
    assert_eq!(snows, 600);
    assert!((36..=57).contains(&began), "{began}");
    // Forty-odd moves in the minute and under three hundred frames for them,
    // where they would be over six hundred each asked for by itself.
    assert!((90..=300).contains(&own), "{own}");
}

#[test]
fn at_each_beat_it_looks_otherwise_and_between_moves_it_lies_still_and_glows() {
    for one in Move::ALL {
        let now = Instant::now();
        let mut present = lying(now);
        let go = now + ms(100);
        assert!(present.wiggle(go, Some(one), None));
        let mut poses = Vec::new();
        let mut at = go;
        while at < go + one.lasts() {
            let next = tend(&mut present, now, at);
            poses.push(look(&present, now, at).pose);
            let Next::At(due) = next else {
                panic!("{next:?}");
            };
            at = due;
        }
        assert_eq!(at, go + one.lasts());
        tend(&mut present, now, at);
        assert_eq!(look(&present, now, at).pose, Pose::STILL);
        // No frame is drawn that shows nothing new, but for a beat or two
        // held twice as long.
        let same = poses.windows(2).filter(|pair| pair[0] == pair[1]).count();
        assert!(same <= 1, "{one:?}");
        // The glow swells and sinks again, a step at a time at the end.
        let glows: Vec<u8> = poses.iter().map(|pose| pose.glow).collect();
        let peak = *glows.iter().max().unwrap();
        assert_eq!(usize::from(peak), GLOWS.len() - 1, "{one:?}");
        assert!(glows.iter().all(|glow| *glow > REST), "{one:?}");
        assert_eq!(glows[glows.len() - 3..], [4, 3, 2], "{one:?}");
        // Each has something of its own.
        let any = |of: fn(&Pose) -> bool| poses.iter().any(of);
        match one {
            Move::Rock => {
                assert!(any(|pose| pose.lean > 0) && any(|pose| pose.lean < 0));
                assert!(any(|pose| pose.hop > 0));
            }
            Move::Lid => assert!(any(|pose| pose.lid.1 > 2) && any(|pose| pose.lid.0 < 0)),
            Move::Bounce => assert!(any(|pose| pose.hop > 3) && any(|pose| pose.bow > 1)),
            Move::Glint => assert!(any(|pose| pose.glint > 9)),
        }
        // All of it is in the picture, however high it goes: nothing of the
        // present is cut off at the picture's top.
        let topmost = |rgba: &[u8]| rgba[..WIDTH * 4].iter().all(|part| *part < 0xff);
        for design in 0..super::super::DESIGNS {
            for pose in &poses {
                assert!(topmost(&picture(design, *pose)), "{design} {pose:?}");
            }
        }
    }
}

#[test]
fn where_it_cannot_be_seen_it_asks_for_nothing_for_its_moves() {
    use super::super::super::Grounded;
    let now = Instant::now();
    let mut present = several(now);
    for grounded in [Some(Grounded::Unseen), Some(Grounded::Small)] {
        for after in (0..20_000).step_by(700) {
            let at = now + ms(after);
            let next = present.tend(at, wall(now, at), grounded, &ground(), Some(PIXEL), 2.0);
            assert_eq!(next, Next::Nothing);
        }
    }
    // Seen again, they do not all begin at once with what they missed: each
    // in its own time again, within a few seconds.
    let again = now + ms(20_000);
    let Next::At(first) = tend(&mut present, now, again) else {
        panic!("it is seen");
    };
    assert!(first > again + ms(500));
    assert!(
        present
            .gifts
            .iter()
            .all(|gift| gift.wiggle.under.is_none() && gift.wiggle.next.is_some())
    );
    // Nor where the app stood still for a while.
    let stood = again + ms(60_000);
    tend(&mut present, now, stood);
    assert!(present.gifts.iter().all(|gift| gift.wiggle.under.is_none()));
    // Out of season, or with the snow off, it is gone.
    for gone in [Grounded::Off, Grounded::Season] {
        let mut present = lying(now);
        let next = present.tend(now, WALL, Some(gone), &ground(), Some(PIXEL), 2.0);
        assert_eq!(next, Next::Nothing);
        assert!(!present.lies());
    }
    // Its window not up: nothing either, but for its fading.
    let mut present = lying(now);
    let mut away = ground();
    away.ledges.remove(0);
    for after in (0..20_000).step_by(700) {
        let at = now + ms(after);
        let next = present.tend(at, wall(now, at), None, &away, Some(PIXEL), 2.0);
        assert_eq!(next, Next::At(now + STAYS - FADES));
    }
}

#[test]
fn it_does_not_move_in_the_air_as_it_opens_or_as_it_fades() {
    let now = Instant::now();
    // In the air: plain, without a glow, and a move asked for is not had.
    let mut present = lying(now);
    present.gifts[0].stage = Stage::Falling {
        leaving: super::super::Leaving {
            design: 0,
            from: (900.0, 200.0),
            sleigh: 6,
            at: now,
            sure: false,
            aim: super::super::Aim::LANDS,
            baked: None,
        },
        wall: WALL,
        held: Some(0.5),
    };
    assert!(!present.wiggle(now, None, None));
    let falling = look(&present, now, now + ms(9000));
    assert!(falling.over);
    assert_eq!(falling.pose, Pose::BARE);
    assert_eq!(
        picture(0, Pose::BARE),
        super::super::picture(0, Shown::Whole)
    );
    // Opening: nothing of its own is drawn, and no move is asked for.
    let mut present = lying(now);
    let at_rest = look(&present, now, now);
    assert!(present.open(now, &at_rest, Some(ms(300))));
    for after in (0..8000).step_by(500) {
        assert_eq!(tend(&mut present, now, now + ms(after)), Next::Nothing);
    }
    let opening = present.look(now, WALL, &ground(), Some(PIXEL), 2.0);
    assert!(opening.is_none());
    // Fading: none in its last moments, and none that would run into them.
    // (It is made older by the clock on the wall, which is not kept to the
    // nanosecond: so about then.)
    let mut present = lying(now);
    present.age(super::super::Kind::Present, STAYS - FADES - ms(600));
    for after in [0, 200, 500] {
        let next = tend(&mut present, now, now + ms(after));
        let about = now + ms(600);
        assert!(
            matches!(next, Next::At(due) if due.max(about) - due.min(about) < ms(1)),
            "{next:?}"
        );
        assert_eq!(look(&present, now, now + ms(after)).pose, Pose::STILL);
    }
    assert!(!present.gifts[0].wiggle.describe(now).contains("moving"));
    assert_eq!(tend(&mut present, now, now + ms(900)), Next::Flying);
    assert_eq!(look(&present, now, now + ms(900)).pose, Pose::STILL);
}

#[test]
fn beside_somebody_typing_none_begins_to_move_and_after_it_each_does_in_its_own_time() {
    let now = Instant::now();
    let on = |home: Home| {
        let mut present = Present::default();
        present.rest(now, WALL, 0, home, 0.5);
        tend(&mut present, now, now);
        present
    };
    let begins = |present: &mut Present, from: Instant| {
        let mut at = from;
        loop {
            let next = tend(present, now, at);
            if let Some((began, _)) = present.gifts[0].wiggle.under {
                return began;
            }
            let Next::At(due) = next else {
                panic!("{next:?}");
            };
            at = due;
        }
    };
    let (window, bottom) = (Home::Window(1), Home::Floor);
    // When its first move begins with nobody typing.
    let first = begins(&mut on(window), now);
    assert_eq!(begins(&mut on(bottom), now), first);
    // On the window that is typed in, or at the bottom, just under that,
    // whichever session is typed in: a move due within a second and a half
    // of a key does not come, and not the moment that is over either. The
    // next is due as long after it as it would have been.
    for (home, session) in [(window, 1), (bottom, 1), (bottom, 2)] {
        for before in [0, 100, 1400] {
            let key = first - ms(before);
            let mut present = on(home);
            present.heard(Some(session), Some(key));
            let began = begins(&mut present, key);
            assert!((first + ms(2990)..=first + ms(5010)).contains(&began));
        }
        // A key longer ago than that is nothing to it.
        let key = first - ms(1600);
        let mut present = on(home);
        present.heard(Some(session), Some(key));
        assert_eq!(begins(&mut present, key), first);
        // One under way when a key is typed goes on to its end.
        let during = first + ms(200);
        present.heard(Some(session), Some(during));
        tend(&mut present, now, during + ms(20));
        assert_ne!(look(&present, now, during + ms(20)).pose, Pose::STILL);
    }
    // Typed into another session than the one whose window it lies on, it is
    // not held up at all.
    let mut present = on(window);
    present.heard(Some(2), Some(first - ms(100)));
    assert_eq!(begins(&mut present, first - ms(100)), first);

    // Several lie there, and somebody is at work in the session: words of five
    // keys and a space, a fifth of a second apart, with a pause of up to
    // 1.2 seconds after each, for a minute; then they stop to think for
    // twelve seconds; and so on, ten times over. While they type nothing
    // moves; while they think everything does.
    let mut present = several(now);
    let (mut keys, mut stops) = (Vec::new(), Vec::new());
    let mut at = now;
    for _ in 0..10 {
        let begun = at;
        let mut words = 0u64;
        while at < begun + ms(60_000) {
            keys.extend((0..6).map(|nth| at + ms(200 * nth)));
            words += 1;
            at += ms(1200 + words * 397 % 1000);
        }
        stops.push(*keys.last().unwrap());
        at = stops.last().copied().unwrap() + ms(12_000);
    }
    let last = at;
    let mut typed = keys.iter().peekable();
    let (mut at, mut heard) = (now, None);
    let mut starts: Vec<(Instant, usize)> = Vec::new();
    while at < last {
        while typed.peek().is_some_and(|key| **key <= at) {
            heard = typed.next().copied();
        }
        present.heard(Some(1), heard);
        let was: Vec<_> = present.gifts.iter().map(|gift| gift.wiggle.under).collect();
        let next = tend(&mut present, now, at);
        for (index, (gift, was)) in present.gifts.iter().zip(was).enumerate() {
            if let Some((began, _)) = gift.wiggle.under
                && gift.wiggle.under != was
            {
                starts.push((began, index));
                // (What was typed when it was looked at: a key a few thousandths
                // of a second later, before its first beat, is one typed during it.)
                assert!(heard.is_none_or(|key| began + EARLY >= key + HUSH));
            }
        }
        let Next::At(due) = next else {
            panic!("{next:?}");
        };
        // (A key has the window drawn too.)
        at = typed.peek().map_or(due, |key| due.min(**key));
    }
    for (began, _) in &starts {
        let since = stops.iter().rfind(|stop| **stop <= *began);
        assert!(since.is_some_and(|stop| *began - *stop < ms(12_010)));
    }
    for stop in &stops {
        let after: Vec<_> = starts
            .iter()
            .filter(|(at, _)| (*stop..*stop + ms(12_000)).contains(at))
            .collect();
        // Each of them has moved again within five seconds and the wait,
        // and they do not all begin at once.
        for which in 0..MOST {
            let first = after.iter().find(|(_, one)| *one == which).unwrap().0;
            assert!((HUSH - ms(10)..=ms(6600)).contains(&(first - *stop)));
        }
        let firsts = after
            .iter()
            .take_while(|(at, _)| *at < after[0].0 + ms(200));
        assert!(firsts.count() < MOST);
    }
}

#[test]
fn a_test_can_have_it_move_now_or_keep_it_part_way_through_a_move() {
    let now = Instant::now();
    let mut present = lying(now);
    assert!(present.wiggle(now, Some(Move::Lid), Some(0.5)));
    let held = look(&present, now, now).pose;
    assert_eq!(held, Move::Lid.part(0.5));
    assert_ne!(held, Pose::STILL);
    assert_eq!(look(&present, now, now + ms(3000)).pose, held);
    // Kept still, it asks for no frame for it.
    let next = tend(&mut present, now, now + ms(1000));
    assert_eq!(next, Next::At(now + STAYS - FADES));
    let line = present.describe(
        super::super::Kind::Present,
        (now, WALL),
        None,
        &ground(),
        Some(PIXEL),
        2.0,
    );
    assert!(
        line.contains(" held at 0.50 of its lid move goes in "),
        "{line}"
    );
    // Set going, it moves now, a frame a beat, and then as before.
    for one in Move::ALL {
        assert_eq!(Move::named(one.name()), Some(one));
        let mut present = lying(now);
        let go = now + ms(1000);
        assert!(present.wiggle(go, Some(one), None));
        assert_eq!(tend(&mut present, now, go), Next::At(go + BEAT));
        assert_ne!(look(&present, now, go + ms(10)).pose, Pose::STILL);
        let line = present.describe(
            super::super::Kind::Present,
            (go, wall(now, go)),
            None,
            &ground(),
            Some(PIXEL),
            2.0,
        );
        let says = format!(" moving: {} goes in ", one.name());
        assert!(line.contains(&says), "{line}");
        let ends = go + one.lasts();
        assert_eq!(tend(&mut present, now, ends - ms(20)), Next::At(ends));
        let Next::At(next) = tend(&mut present, now, ends) else {
            panic!("it has more to come");
        };
        assert!((go + ms(3000)..=go + ms(5000)).contains(&next));
        let line = present.describe(
            super::super::Kind::Present,
            (ends, wall(now, ends)),
            None,
            &ground(),
            Some(PIXEL),
            2.0,
        );
        let due = (next - ends).as_secs_f32();
        assert!(line.contains(&format!(" moves in {due:.1}s")), "{line}");
    }
    assert_eq!(Move::named("wiggle"), None);
}

#[test]
fn its_glow_is_faint_in_its_ribbons_colour_and_none_is_below_its_foot() {
    for design in 0..super::super::DESIGNS {
        let bare = picture(design, Pose::BARE);
        let still = picture(design, Pose::STILL);
        let bright = picture(design, Pose::glows(GLOWS.len() as u8 - 1));
        let [r, g, b] = ribbon(design);
        let mut glowing = 0;
        for at in 0..WIDTH * HEIGHT {
            let pixel = |rgba: &[u8]| -> [u8; 4] { rgba[at * 4..][..4].try_into().unwrap() };
            let (plain, lit) = (pixel(&bare), pixel(&still));
            if plain[3] == 0xff {
                // The present itself is as it was.
                assert_eq!(plain, lit);
                continue;
            }
            if lit == [0; 4] {
                continue;
            }
            glowing += 1;
            // Its ribbon's colour, faint: never more than a fifth of it,
            // and it covers less of what is behind than it adds.
            let strength = f32::from(lit[0].max(lit[1]).max(lit[2])) / f32::from(r.max(g).max(b));
            assert!(strength <= 0.2, "{design}: {lit:?}");
            for (part, whole) in lit[..3].iter().zip([r, g, b]) {
                let expected = f32::from(whole) * strength;
                assert!((f32::from(*part) - expected).abs() <= 1.0, "{design}");
            }
            assert!(
                f32::from(lit[3]) <= 255.0 * strength * 0.5,
                "{design}: {lit:?}"
            );
            // At the height of a move about twice as bright, and still a
            // light: well under half of it.
            let in_move = pixel(&bright);
            let sum = |px: [u8; 4]| px[..3].iter().map(|part| u32::from(*part)).sum::<u32>();
            assert!(sum(in_move) >= sum(lit), "{design}");
            assert!(in_move[3] <= 40, "{design}: {in_move:?}");
        }
        // A soft few pixels all round it, not a ring.
        assert!(glowing >= 200, "{design}: {glowing}");
        // Nothing of it is below the foot the present stands on: the
        // picture ends there.
        let foot = HEIGHT - 1;
        let solid_foot = (0..WIDTH).any(|x| bare[(foot * WIDTH + x) * 4 + 3] == 0xff);
        assert!(solid_foot, "{design}");
    }
}

#[test]
fn as_it_rocks_its_foot_stays_put_and_its_sparkles_are_beside_the_bow() {
    let foot = |rgba: &[u8]| rgba[(HEIGHT - 2) * WIDTH * 4..].to_vec();
    for design in 0..super::super::DESIGNS {
        let bare = picture(design, Pose::BARE);
        for lean in [-2, -1, 1, 2] {
            let leaning = picture(design, Pose::BARE.leans(lean));
            // Its top is over by so much, its foot is where it was, and no
            // row is further over than the one above it.
            assert_eq!(super::leaning(lean, 0), isize::from(lean));
            assert_eq!(foot(&leaning), foot(&bare), "{design}");
            assert_ne!(leaning, bare, "{design}");
            for row in 1..art::BOX_HEIGHT {
                let (above, here) = (super::leaning(lean, row - 1), super::leaning(lean, row));
                assert!(above.abs() >= here.abs() && above * here >= 0);
            }
        }
        // A lid that lifts leaves the box under it as it was, with light in
        // the gap.
        let (_, under) = super::super::lid(design);
        let lifted = picture(design, Pose::BARE.lid(0, 3));
        let below = |rgba: &[u8]| rgba[under * WIDTH * 4..].to_vec();
        assert_eq!(below(&lifted), below(&bare), "{design}");
        let middle = (under - 2) * WIDTH + WIDTH / 2;
        assert_eq!(lifted[middle * 4..][..3], LIGHT, "{design}");
        // The sparkles are in the air either side of the bow, never on the
        // present, whatever it is doing as they show.
        let sparkling = Move::ALL
            .iter()
            .flat_map(|one| one.beats())
            .filter(|pose| pose.sparkle > 0);
        for pose in sparkling {
            let plain = picture(
                design,
                Pose {
                    glow: 0,
                    sparkle: 0,
                    ..*pose
                },
            );
            for (x, y) in sparkles_at(design) {
                for (ax, ay) in [(x, y), (x - 2, y), (x + 2, y), (x, y - 2), (x, y + 2)] {
                    assert_eq!(plain[(ay * WIDTH + ax) * 4 + 3], 0, "{design}: {pose:?}");
                }
            }
            let lit = picture(design, *pose);
            let (x, y) = sparkles_at(design)[0];
            assert!(lit[(y * WIDTH + x) * 4 + 3] >= 0xc0, "{design}");
        }
    }
    // Where its picture stands and where its foot is are told from one
    // another both ways.
    assert_eq!(
        stands_at(corner(300.0, 118.0, PIXEL), PIXEL),
        (300.0, 118.0)
    );
}
