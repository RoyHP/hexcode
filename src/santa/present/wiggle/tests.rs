use super::super::super::Next;
use super::super::{FADES, Ground, Home, Ledge, Look, STAYS, Shown};
use super::*;

/// A present's pixels at two pixels to a point, as the sleigh's are.
const PIXEL: u32 = 6;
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

/// When the wiggles of the first present start, one after another.
fn its_wiggles(present: &Present, since: Instant) -> Vec<Instant> {
    starts(present.gifts[0].wiggle.seed, since).collect()
}

#[test]
fn a_wiggle_comes_every_eight_to_fifteen_seconds_by_chance_and_the_same_each_time_it_is_asked() {
    let mut least = f64::MAX;
    let mut most = f64::MIN;
    let mut sum = 0.0;
    let mut count = 0.0;
    for serial in 1..200 {
        let seed = Wiggle::new(serial, WALL + serial as f64).seed;
        for nth in 0..40 {
            let gap = gap(seed, nth).as_secs_f64();
            assert!((EVERY.0..=EVERY.1).contains(&gap), "{gap}");
            assert_eq!(gap, super::gap(seed, nth).as_secs_f64());
            (least, most) = (least.min(gap), most.max(gap));
            sum += gap;
            count += 1.0;
        }
    }
    // All of the range is used, about evenly.
    assert!(least < 8.2 && most > 14.8, "{least} {most}");
    let mean = sum / count;
    assert!((11.0..=12.0).contains(&mean), "{mean}");
    // Two presents do not keep time together.
    let one = Wiggle::new(1, WALL).seed;
    let two = Wiggle::new(2, WALL).seed;
    assert_ne!(gap(one, 0), gap(two, 0));
    // A wiggle is half a second: rocking over and back twice.
    assert_eq!(LASTS, Duration::from_millis(500));
    let leans: Vec<i8> = BEATS.iter().map(|beat| beat.0).collect();
    let turns = leans
        .windows(2)
        .filter(|pair| pair[0] != pair[1] && pair[1] != 0)
        .count();
    assert!(turns >= 3, "{leans:?}");
    assert!(leans.iter().all(|lean| lean.abs() <= 1));
}

#[test]
fn lying_there_it_asks_for_frames_only_during_its_wiggles_and_at_their_start() {
    let now = Instant::now();
    let mut present = lying(now);
    let wiggles = its_wiggles(&present, now);
    let fades = now + STAYS - FADES;
    // The app as it runs with nothing else on: a frame when one is asked
    // for, and none between.
    let mut frames = vec![now];
    let mut at = now;
    loop {
        let next = tend(&mut present, now, at);
        let Next::At(due) = next else {
            panic!("{next:?}");
        };
        assert!(due > at, "{due:?} {at:?}");
        if due >= fades {
            assert_eq!(due, fades);
            break;
        }
        frames.push(due);
        at = due;
    }
    // Every frame after the first is in a wiggle, from its start to its
    // end, one at each beat.
    let during = |frame: &Instant| {
        wiggles
            .iter()
            .any(|start| *frame >= *start && *frame <= *start + LASTS)
    };
    assert!(frames[1..].iter().all(during));
    let whole = wiggles
        .iter()
        .take_while(|start| **start + LASTS <= fades)
        .count();
    assert!((80..=150).contains(&whole), "{whole}");
    assert_eq!(frames.len() - 1, whole * (BEATS.len() + 1));
    // It leans and its sparkle shows only in a wiggle; at rest it glows.
    for after in [0, 1000, 7900] {
        assert_eq!(look(&present, now, now + ms(after)).pose, Pose::STILL);
    }
    let first = wiggles[0];
    let poses: Vec<Pose> = (0..BEATS.len() as u64)
        .map(|beat| look(&present, now, first + ms(25 + 50 * beat)).pose)
        .collect();
    assert!(poses.iter().any(|pose| pose.lean == 1));
    assert!(poses.iter().any(|pose| pose.lean == -1));
    assert!(poses.iter().any(|pose| pose.sparkle > 0));
    // (Every beat differs from it at rest, the last too: no frame is
    // drawn that shows nothing new.)
    assert!(poses.iter().all(|pose| pose.glow > Pose::STILL.glow));
    assert_eq!(look(&present, now, first + LASTS).pose, Pose::STILL);
    assert_eq!(look(&present, now, first - ms(10)).pose, Pose::STILL);
}

#[test]
fn where_it_cannot_be_seen_it_asks_for_nothing_for_its_wiggles() {
    use super::super::super::Grounded;
    let now = Instant::now();
    let mut present = lying(now);
    let first = its_wiggles(&present, now)[0];
    for grounded in [Some(Grounded::Unseen), Some(Grounded::Small)] {
        for at in [now, first, first + ms(200)] {
            let wall = wall(now, at);
            let next = present.tend(at, wall, grounded, &ground(), Some(PIXEL), 2.0);
            assert_eq!(next, Next::Nothing);
        }
    }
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
    let next = present.tend(now, WALL, None, &away, Some(PIXEL), 2.0);
    assert_eq!(next, Next::At(now + STAYS - FADES));
}

#[test]
fn it_does_not_wiggle_in_the_air_as_it_opens_or_as_it_fades() {
    let now = Instant::now();
    // In the air: plain, without a glow, and a wiggle asked for is not
    // had.
    let mut present = lying(now);
    present.gifts[0].stage = Stage::Falling {
        from: (900.0, 0.0),
        left: now,
        wall: WALL,
        held: Some(0.5),
    };
    assert!(!present.wiggle(now, None));
    let falling = look(&present, now, now + ms(9000));
    assert!(falling.over);
    assert_eq!(falling.pose, Pose::BARE);
    assert_eq!(
        picture(0, Pose::BARE),
        super::super::picture(0, Shown::Whole)
    );
    // Opening: nothing of its own is drawn, and no wiggle is asked for.
    let mut present = lying(now);
    let at_rest = look(&present, now, now);
    assert!(present.open(now, &at_rest, Some(ms(300))));
    let first = its_wiggles(&present, now)[0];
    assert_eq!(tend(&mut present, now, first), Next::Nothing);
    let opening = present.look(first, wall(now, first), &ground(), Some(PIXEL), 2.0);
    assert!(opening.is_none());
    // Fading: none in its last moments, and none that would run into
    // them. Here it begins to fade 200 ms into what would have been its
    // first wiggle, so that one does not come: it is looked at again only
    // when it fades. (It is made older by the clock on the wall, which is
    // not kept to the nanosecond: so about then.)
    let mut present = lying(now);
    let first = its_wiggles(&present, now)[0];
    present.age(STAYS - FADES - (first - now) - ms(200));
    let about = |next: Next, at: Instant| matches!(next, Next::At(due) if due.max(at) - due.min(at) < ms(1));
    let next = tend(&mut present, now, first - ms(100));
    assert!(about(next, first + ms(200)), "{next:?}");
    assert_eq!(look(&present, now, first + ms(100)).pose, Pose::STILL);
    assert_eq!(tend(&mut present, now, first + ms(300)), Next::Flying);
    assert_eq!(look(&present, now, first + ms(400)).pose, Pose::STILL);
}

#[test]
fn a_wiggle_within_two_seconds_of_a_key_typed_where_it_lies_is_let_go_by() {
    let now = Instant::now();
    let mut present = lying(now);
    let wiggles = its_wiggles(&present, now);
    let (first, second) = (wiggles[0], wiggles[1]);
    // A key typed into its session a second before the first wiggle: no
    // wiggle then, and no frame asked for it. The next is as it was.
    present.heard(Some(1), Some(first - ms(1000)));
    assert_eq!(tend(&mut present, now, first - ms(500)), Next::At(second));
    for at in [first, first + ms(100), first + ms(300)] {
        assert_eq!(look(&present, now, at).pose, Pose::STILL);
        assert_eq!(tend(&mut present, now, at), Next::At(second));
    }
    assert_ne!(look(&present, now, second + ms(100)).pose, Pose::STILL);
    // Typed into another session, it wiggles all the same.
    present.heard(Some(2), Some(first - ms(1000)));
    assert_ne!(look(&present, now, first + ms(100)).pose, Pose::STILL);
    // Typed into its own three seconds before, it wiggles.
    present.heard(Some(1), Some(first - ms(3000)));
    assert_ne!(look(&present, now, first + ms(100)).pose, Pose::STILL);
    // A key in the middle of one stops it, and its frames with it.
    present.heard(Some(1), Some(first + ms(200)));
    assert_eq!(look(&present, now, first + ms(250)).pose, Pose::STILL);
    assert_eq!(tend(&mut present, now, first + ms(250)), Next::At(second));
    // One at the bottom is on no session's window: typing does not keep
    // it still.
    let mut present = Present::default();
    present.rest(now, WALL, 0, Home::Floor, 0.5);
    let first = its_wiggles(&present, now)[0];
    present.heard(Some(1), Some(first));
    assert_ne!(look(&present, now, first + ms(100)).pose, Pose::STILL);
}

#[test]
fn a_test_can_have_it_wiggle_now_or_keep_it_part_way_through_one() {
    let now = Instant::now();
    let mut present = lying(now);
    assert!(present.wiggle(now, Some(0.35)));
    let held = look(&present, now, now).pose;
    assert_eq!(held, Pose::at(0.35));
    assert_ne!(held, Pose::STILL);
    assert_eq!(look(&present, now, now + ms(3000)).pose, held);
    // Kept still, it asks for no frame for it.
    let first = its_wiggles(&present, now)[0];
    let next = tend(&mut present, now, now + ms(1000));
    assert_eq!(next, Next::At(now + STAYS - FADES));
    let line = present.describe(now, WALL, None, &ground(), Some(PIXEL), 2.0);
    assert!(line.contains(" wiggle held at 0.35 goes in "), "{line}");
    // Set going, it wiggles now, a frame a beat, and then as before.
    let mut present = lying(now);
    let go = now + ms(1000);
    assert!(present.wiggle(go, None));
    assert_eq!(tend(&mut present, now, go), Next::At(go + BEAT));
    assert_ne!(look(&present, now, go + ms(10)).pose, Pose::STILL);
    let line = present.describe(go, wall(now, go), None, &ground(), Some(PIXEL), 2.0);
    assert!(line.contains(" wiggling goes in "), "{line}");
    let last = go + LASTS - ms(10);
    assert_eq!(tend(&mut present, now, last), Next::At(go + LASTS));
    assert_eq!(tend(&mut present, now, go + LASTS), Next::At(first));
    let after = go + LASTS;
    let line = present.describe(after, wall(now, after), None, &ground(), Some(PIXEL), 2.0);
    let due = (first - after).as_secs_f32();
    assert!(line.contains(&format!(" wiggles in {due:.1}s")), "{line}");
}

#[test]
fn its_glow_is_faint_in_its_ribbons_colour_and_none_is_below_its_foot() {
    for design in 0..super::super::DESIGNS {
        let bare = picture(design, Pose::BARE);
        let still = picture(design, Pose::STILL);
        let bright = picture(
            design,
            Pose {
                glow: 4,
                ..Pose::BARE
            },
        );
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
            // Its ribbon's colour, faint: never more than a sixth of it,
            // and it covers less of what is behind than it adds.
            let strength = f32::from(lit[0].max(lit[1]).max(lit[2])) / f32::from(r.max(g).max(b));
            assert!(strength <= 0.17, "{design}: {lit:?}");
            for (part, whole) in lit[..3].iter().zip([r, g, b]) {
                let expected = f32::from(whole) * strength;
                assert!((f32::from(*part) - expected).abs() <= 1.0, "{design}");
            }
            assert!(
                f32::from(lit[3]) <= 255.0 * strength * 0.5,
                "{design}: {lit:?}"
            );
            // Brighter in a wiggle.
            let in_wiggle = pixel(&bright);
            let sum = |px: [u8; 4]| px[..3].iter().map(|part| u32::from(*part)).sum::<u32>();
            assert!(sum(in_wiggle) >= sum(lit), "{design}");
        }
        // A soft few pixels all round it, not a ring.
        assert!(glowing >= 30, "{design}: {glowing}");
        // Nothing of it is below the foot the present stands on: the
        // picture ends there.
        let foot = HEIGHT - 1;
        let solid_foot = (0..WIDTH).any(|x| bare[(foot * WIDTH + x) * 4 + 3] == 0xff);
        assert!(solid_foot, "{design}");
    }
}

#[test]
fn as_it_rocks_its_foot_stays_put_and_its_sparkle_is_by_the_bow() {
    for design in 0..super::super::DESIGNS {
        let bare = picture(design, Pose::BARE);
        for lean in [-1, 1] {
            let leaning = picture(design, Pose { lean, ..Pose::BARE });
            assert_ne!(leaning, bare, "{design}");
            // Its bottom half is where it was; its top half a pixel over.
            let rows = |rgba: &[u8], from: usize, to: usize| {
                rgba[from * WIDTH * 4..to * WIDTH * 4].to_vec()
            };
            let half = art::INSET.1 + art::BOX_HEIGHT / 2;
            assert_eq!(rows(&leaning, half, HEIGHT), rows(&bare, half, HEIGHT));
            for y in art::INSET.1..half {
                for x in 1..WIDTH - 1 {
                    let was = (x as isize - isize::from(lean)) as usize;
                    assert_eq!(
                        leaning[(y * WIDTH + x) * 4..][..4],
                        bare[(y * WIDTH + was) * 4..][..4],
                        "{design} {lean}"
                    );
                }
            }
        }
        // The sparkle is in the air above and beside the bow, never on
        // the present.
        let (x, y) = sparkle_at(design);
        let around = [(x, y), (x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)];
        for (ax, ay) in around.into_iter().chain([(x - 2, y), (x + 2, y)]) {
            assert_eq!(bare[(ay * WIDTH + ax) * 4 + 3], 0, "{design}: {ax},{ay}");
        }
        // (Nor higher than its box, as the glow is not: above that is not
        // kept clear for it.)
        assert!(y > art::INSET.1, "{design}");
        let lit = picture(design, Pose::at(0.35));
        assert!(
            lit[..art::INSET.1 * WIDTH * 4]
                .iter()
                .all(|part| *part == 0)
        );
        // Leaning either way, the bow never reaches it.
        for lean in [-1, 1] {
            let leaning = picture(design, Pose { lean, ..Pose::BARE });
            for (ax, ay) in around {
                assert_eq!(leaning[(ay * WIDTH + ax) * 4 + 3], 0, "{design}");
            }
        }
        let sparkling = picture(
            design,
            Pose {
                sparkle: 3,
                ..Pose::BARE
            },
        );
        assert_eq!(sparkling[(y * WIDTH + x) * 4..][..4], [0xff; 4]);
    }
}
