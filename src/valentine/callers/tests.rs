//! What the visits promise, whoever comes, by whatever seed and in whatever
//! window.

use super::*;

/// The window of the pictures: 1300 by 800 points at two pixels to a point,
/// a strip of 36 points under the session's window, two tags and the flower
/// box in it.
fn stage() -> Stage {
    Stage {
        viewport: (2600.0, 1600.0),
        scale: 2.0,
        under: 1528.0,
        kept: vec![(434.0, 612.0), (628.0, 856.0), (2258.0, 2566.0)],
        edges: vec![Edge {
            y: 116.0,
            clear: vec![(440.0, 450.0), (830.0, 1070.0), (2510.0, 2550.0)],
        }],
        pet: Some(((132.0, 102.0), 144.0)),
        asking: false,
        typed: vec![((422.0, 1420.0), (2566.0, 1450.0))],
        front: vec![
            ((434.0, 1536.0), (612.0, 1564.0)),
            ((628.0, 1536.0), (856.0, 1564.0)),
            ((1456.0, 76.0), (2502.0, 104.0)),
            ((422.0, 1420.0), (2566.0, 1450.0)),
        ],
        day: 3,
        skin: Some(Skin::Pixel),
    }
}

/// Windows of other sizes, on other screens.
fn stages() -> Vec<Stage> {
    let small = Stage {
        viewport: (900.0, 500.0),
        scale: 1.0,
        under: 464.0,
        kept: vec![(178.0, 262.0), (275.0, 389.0)],
        edges: vec![Edge {
            y: 58.0,
            clear: vec![(382.0, 490.0)],
        }],
        pet: Some(((66.0, 51.0), 72.0)),
        asking: false,
        typed: vec![((172.0, 410.0), (884.0, 425.0))],
        front: vec![
            ((178.0, 468.0), (389.0, 482.0)),
            ((172.0, 410.0), (884.0, 425.0)),
        ],
        day: 3,
        skin: Some(Skin::Pixel),
    };
    let wide = Stage {
        viewport: (5120.0, 2600.0),
        under: 2528.0,
        kept: vec![(434.0, 856.0), (4700.0, 5060.0)],
        edges: vec![Edge {
            y: 116.0,
            clear: vec![(900.0, 3900.0)],
        }],
        typed: vec![((422.0, 2420.0), (5086.0, 2450.0))],
        front: vec![((422.0, 2420.0), (5086.0, 2450.0))],
        ..stage()
    };
    vec![stage(), small, wide]
}

const FRAME: f32 = 1.0 / 30.0;

/// A visit from its start to its end, a frame at a time.
fn visit(who: Caller, seed: u64, stage: &Stage) -> Vec<Scene> {
    let mut call =
        Call::new(who, seed, false, stage).unwrap_or_else(|| panic!("no {who:?} {seed}"));
    let mut scenes = Vec::new();
    while let Some(scene) = call.scene(stage) {
        scenes.push(scene);
        call.into += FRAME;
        assert!(call.into < 200.0, "{who:?} {seed} never ends");
    }
    scenes
}

fn in_sight(figure: &Figure, stage: &Stage) -> bool {
    let (from, to) = figure.bounds(stage.pixel());
    let (width, height) = stage.viewport;
    let height = figure.down_to.unwrap_or(height).min(height);
    figure.seen > 0.0 && from.0 < width && to.0 > 0.0 && from.1 < height && to.1 > 0.0
}

/// Those that go along the bottom.
const BELOW: [Caller; 3] = [Caller::Hedgehogs, Caller::Pigeon, Caller::Swans];

#[test]
fn each_has_a_name_and_pictures_all_as_large_as_the_first() {
    for who in Caller::ALL {
        assert_eq!(Caller::named(who.name()), Some(who));
        assert_eq!(Caller::ALL[who.place()], who);
    }
    assert_eq!(Caller::named("sleigh"), None);
    let shapes = [
        Shape::Hedgehogs,
        Shape::Pigeon,
        Shape::Letter,
        Shape::Lovebird(Coat::Green),
        Shape::Flying(Coat::Blue),
        Shape::Swan,
        Shape::Water,
        Shape::Balloon,
        Shape::Burst,
        Shape::Bee,
        Shape::Flower,
        Shape::Dot,
        Shape::SmallHeart,
        Shape::LargeHeart,
        Shape::Cupid(Form::Classic),
        Shape::Cupid(Form::Pet(Skin::Pixel)),
        Shape::Cupid(Form::Pet(Skin::Shepherd)),
        Shape::Cupid(Form::Post),
    ];
    for shape in shapes {
        let (wide, high) = shape.size();
        for (frame, rows) in shape.frames().iter().enumerate() {
            assert_eq!(rows.len(), high, "{shape:?} {frame}");
            for row in *rows {
                assert_eq!(row.len(), wide, "{shape:?} {frame}");
                for cell in row.bytes().filter(|cell| *cell != b'.') {
                    assert!(crate::valentine::colour(cell).is_some(), "{shape:?}");
                }
            }
            // Facing the other way it is the same, turned over.
            let (right, left) = (shape.picture(frame, false), shape.picture(frame, true));
            for y in 0..high as i32 {
                for x in 0..wide as i32 {
                    assert_eq!(right.get(x, y), left.get(wide as i32 - 1 - x, y));
                }
            }
        }
    }
    // Two lovebirds are of two coats.
    let coat = |coat| Shape::Lovebird(coat).picture(0, false);
    assert_ne!(coat(Coat::Green), coat(Coat::Blue));
    assert_eq!(coat(Coat::Blue).count(b"GgMm"), 0);
}

/// Those that are drawn in an outline all round.
const OUTLINED: [Shape; 10] = [
    Shape::Hedgehogs,
    Shape::Pigeon,
    Shape::Lovebird(Coat::Green),
    Shape::Flying(Coat::Green),
    Shape::Swan,
    Shape::Balloon,
    Shape::Cupid(Form::Classic),
    Shape::Cupid(Form::Pet(Skin::Pixel)),
    Shape::Cupid(Form::Pet(Skin::Shepherd)),
    Shape::Cupid(Form::Post),
];

#[test]
fn none_is_cut_off_at_the_edge_of_its_picture_and_no_two_frames_of_one_are_alike() {
    for shape in OUTLINED {
        let (name, frames) = (format!("{shape:?}"), shape.frames());
        for (frame, rows) in frames.iter().enumerate() {
            let (wide, high) = (rows[0].len(), rows.len());
            for (y, row) in rows.iter().enumerate() {
                assert_eq!(row.len(), wide, "{name} {frame}");
                for (x, cell) in row.bytes().enumerate() {
                    let known = cell == b'.' || crate::valentine::colour(cell).is_some();
                    assert!(known, "{name} {frame}: {}", char::from(cell));
                    // At the edge there is nothing but its outline. (A swan's
                    // last row is under the water.)
                    let under = shape == Shape::Swan && y == high - 1;
                    let edge = x == 0 || x == wide - 1 || y == 0 || y == high - 1;
                    if edge && !under {
                        assert!(b".kK".contains(&cell), "{name} {frame}: {x},{y}");
                    }
                }
            }
            // (A frame that is another one again is a picture made for
            // nothing.)
            for (other, before) in frames[..frame].iter().enumerate() {
                assert_ne!(rows, before, "{name}: {other} and {frame}");
            }
        }
    }
}

/// The furthest column of a foot of that colour on the ground, within those
/// columns of a frame, if it is down.
fn toes(rows: &[&str], colour: u8, within: std::ops::Range<usize>) -> Option<f32> {
    let ground = rows[rows.len() - 2].as_bytes();
    let last = within.rev().find(|x| ground[*x] == colour);
    last.map(|x| x as f32)
}

#[test]
fn a_foot_that_bears_stays_where_it_is_set_down_as_they_walk() {
    // Each foot by its colour and columns, and the frame it is set down in:
    // it bears in that one and the next two, and is off the ground in the last.
    let hedgehogs = [
        (b'd', 0..21, 0),
        (b'E', 0..21, 2),
        (b'd', 21..47, 3),
        (b'E', 21..47, 1),
    ];
    let pigeon = [(b'r', 0..34, 0), (b'p', 0..34, 2)];
    let walkers = [
        (art::HEDGEHOGS, HEDGEHOG_STEP, &hedgehogs[..]),
        (art::PIGEON, PIGEON_STEP, &pigeon[..]),
    ];
    for (which, (frames, step, feet)) in walkers.into_iter().enumerate() {
        for (colour, within, down) in feet {
            let at = |frame: usize| toes(frames[(down + frame) % 4], *colour, within.clone());
            let name = format!("{which} {}", char::from(*colour));
            let first = at(0).unwrap_or_else(|| panic!("{name}: not down"));
            for on in 1..3 {
                let now = at(on).unwrap_or_else(|| panic!("{name}: off in {on}"));
                let back = first - now;
                let gone = step * on as f32;
                // To the pixel. (As it pushes off its tip may be behind the
                // other foot.)
                let hidden = if on == 2 { 1.0 } else { 0.0 };
                assert!((back - gone).abs() <= hidden, "{name}: {back} of {gone}");
            }
            assert_eq!(at(3), None, "{name}: never off the ground");
        }
        // All the while one of them at least is down.
        for (frame, rows) in frames[..4].iter().enumerate() {
            let on = |(colour, within, _): &&(u8, std::ops::Range<usize>, usize)| {
                toes(rows, *colour, within.clone()).is_some()
            };
            let down = feet.iter().filter(on).count();
            assert!(down >= feet.len() / 2, "{which}: {frame}");
        }
    }
}

#[test]
fn they_take_their_step_as_they_move_on_in_a_window_of_any_width() {
    // Each time they have gone on as far as a step, and not before, they show the
    // next frame; also where the window is not a whole number of their pixels
    // wide.
    for width in [2600.0, 2601.0, 2602.0, 2603.0] {
        let stage = Stage {
            viewport: (width, 1600.0),
            ..stage()
        };
        let pixel = stage.pixel();
        for (who, step) in [
            (Caller::Hedgehogs, HEDGEHOG_STEP),
            (Caller::Pigeon, PIGEON_STEP),
        ] {
            for seed in 0..12 {
                let at = format!("{who:?} {seed} in {width}");
                let scenes = visit(who, seed, &stage);
                let walks = scenes.iter().map(|scene| scene.figures[0]);
                let walks: Vec<Figure> = walks.take_while(|figure| figure.frame < 4).collect();
                let (mut turned, mut first, mut turns) = (None::<f32>, None, 0);
                for pair in walks.windows(2) {
                    if pair[0].frame == pair[1].frame {
                        continue;
                    }
                    assert_eq!(pair[1].frame, (pair[0].frame + 1) % 4);
                    assert_ne!(pair[1].at, pair[0].at, "{at}: on the spot");
                    if let Some(from) = turned {
                        let gone = (pair[1].at.0 - from).abs() / pixel;
                        // (Give or take what it goes in a frame of the window's.)
                        assert!((gone - step).abs() <= 2.0, "{at}: {gone}");
                        turns += 1;
                    }
                    first = first.or(Some(pair[1].at.0));
                    turned = Some(pair[1].at.0);
                }
                assert!(turns > 20, "{at}: {turns}");
                let all = first
                    .zip(turned)
                    .map(|(from, to)| (to - from).abs() / pixel);
                let each = all.unwrap() / turns as f32;
                assert!((each - step).abs() < 0.1, "{at}: {each}");
            }
        }
    }
}

#[test]
fn the_pigeon_takes_off_from_where_it_stands() {
    // Its head, which its letter goes by, is not much lower the moment it takes
    // off; and what hangs lowest of it is well off the ground.
    let stage = stage();
    let pixel = stage.pixel();
    for seed in 0..12 {
        let scenes = visit(Caller::Pigeon, seed, &stage);
        let off = scenes.iter().position(|scene| scene.figures[0].frame > 5);
        let off = off.unwrap_or_else(|| panic!("{seed}: it never does"));
        let letter = |scene: &Scene| scene.figures[1].at.1;
        let drops = (letter(&scenes[off]) - letter(&scenes[off - 1])) / pixel;
        assert!((0.0..=3.0).contains(&drops), "{seed}: {drops}");
        for scene in &scenes[off..] {
            let bird = &scene.figures[0];
            let rows = art::PIGEON[bird.frame];
            let lowest = rows
                .iter()
                .rposition(|row| row.bytes().any(|cell| cell != b'.'));
            let foot = bird.at.1 + (lowest.unwrap() + 1) as f32 * pixel;
            let over = (stage.viewport.1 - foot) / pixel;
            assert!(over >= 4.0, "{seed}: {over}");
        }
    }
}

#[test]
fn the_pigeon_has_its_letter_by_the_tip_of_its_beak_in_every_frame() {
    // Where its beak ends: the furthest it reaches in the rows of its head.
    let stage = stage();
    let pixel = stage.pixel();
    let mut seen = std::collections::BTreeSet::new();
    for seed in 0..6 {
        for scene in visit(Caller::Pigeon, seed, &stage) {
            let [bird, letter] = scene.figures[..] else {
                continue;
            };
            let rows = art::PIGEON[bird.frame];
            let wide = rows[0].len() as f32;
            let tip = rows.iter().enumerate().flat_map(|(y, row)| {
                let last = row.bytes().rposition(|cell| !b".k".contains(&cell));
                last.map(|x| (x as f32, y as f32))
            });
            let (x, y) = tip.fold((0.0, 0.0), |a, b| if b.0 > a.0 { b } else { a });
            let ((left, top), (right, _)) = letter.bounds(pixel);
            // It holds it a little in from the edge that is nearer to it.
            let held = if bird.mirrored {
                (right - bird.at.0) / pixel - (wide - 1.0 - x)
            } else {
                x - (left - bird.at.0) / pixel
            };
            assert!((2.0..=4.0).contains(&held), "{}: {held}", bird.frame);
            // It hangs from it: its upper edge on the row under the beak's.
            let under = (top - bird.at.1) / pixel - y;
            assert!((0.0..=2.0).contains(&under), "{}: {under}", bird.frame);
            seen.insert(bird.frame);
        }
    }
    assert_eq!(seen.len(), 9);
}

#[test]
fn from_one_visit_of_a_kind_to_its_next_is_as_long_as_it_says() {
    for who in Caller::ALL {
        let (least, most) = who.apart(3);
        let from = 1_801_440_000.0;
        let mut at = from;
        let (mut shortest, mut longest, mut count) = (f64::MAX, 0.0f64, 0);
        let (first, _) = who.next(SEED, 3, at);
        assert!(first > at && first - at <= most * 60.0, "{who:?}");
        at = first;
        // The fortnight and a day.
        while at < from + 15.0 * 86_400.0 {
            let (next, which) = who.next(SEED, 3, at);
            let apart = (next - at) / 60.0;
            assert!(
                (least - 0.01..=most + 0.01).contains(&apart),
                "{who:?}: {apart}"
            );
            // Asked at any moment before it, it is the same.
            assert_eq!(who.next(SEED, 3, next - 1.0), (next, which), "{who:?}");
            (shortest, longest) = (shortest.min(apart), longest.max(apart));
            count += 1;
            at = next;
        }
        // And every length between comes.
        let spread = (most - least) * 0.7;
        assert!(
            longest - shortest > spread,
            "{who:?}: {shortest} to {longest}"
        );
        let every = f64::from(count) * (least + most) / 2.0 / 60.0 / 24.0;
        assert!((14.0..16.0).contains(&every), "{who:?}: {count}");
    }
    // Seven or so in an hour, all told.
    let hourly: f64 = Caller::ALL
        .map(|who| 120.0 / (who.apart(3).0 + who.apart(3).1))
        .iter()
        .sum();
    assert!((6.0..7.5).contains(&hourly), "{hourly}");
}

#[test]
fn every_visit_begins_and_ends_out_of_sight_within_its_longest() {
    for stage in stages() {
        for who in Caller::ALL {
            for seed in 0..40 {
                let scenes = visit(who, seed, &stage);
                let lasts = scenes.len() as f32 * FRAME;
                let at = format!("{who:?} {seed} at {:?}", stage.viewport);
                assert!(lasts <= who.longest() + 0.1, "{at}: {lasts}");
                assert!(lasts > 5.0, "{at}: {lasts}");
                assert!(f64::from(lasts) < who.at_most() - f64::from(HOLDS), "{at}");
                let seen = |scene: &Scene| {
                    let figures = scene.figures.iter();
                    figures.filter(|figure| in_sight(figure, &stage)).count()
                };
                // (A pixel of the outline may be at the very edge.)
                let first = &scenes[0].figures;
                let peeks = first.iter().filter(|figure| in_sight(figure, &stage));
                for figure in peeks {
                    let ((x, y), (to_x, to_y)) = figure.bounds(stage.pixel());
                    let (width, height) = stage.viewport;
                    let deep = (to_x.min(width) - x.max(0.0)).min(to_y.min(height) - y.max(0.0));
                    assert!(
                        deep <= 2.0 * stage.pixel(),
                        "{at}: begins in sight: {figure:?}"
                    );
                }
                assert!(
                    scenes[scenes.len() / 3..]
                        .iter()
                        .any(|scene| seen(scene) > 0),
                    "{at}"
                );
                let last = scenes.last().unwrap();
                for figure in last
                    .figures
                    .iter()
                    .filter(|figure| in_sight(figure, &stage))
                {
                    let (from, to) = figure.bounds(stage.pixel());
                    let (width, height) = stage.viewport;
                    let left =
                        (to.0.min(width) - from.0.max(0.0)).min(to.1.min(height) - from.1.max(0.0));
                    let faint = figure.seen < 0.12;
                    let going = left <= 0.12 * stage.viewport.0.min(900.0 * stage.scale);
                    let fast = matches!(figure.shape, Shape::Pigeon | Shape::Letter);
                    let nearly = left <= 10.0 * stage.pixel() || (fast && going);
                    assert!(faint || nearly, "{at}: ends in sight: {figure:?}");
                }
            }
        }
    }
}

#[test]
fn nothing_jumps_from_one_frame_to_the_next() {
    let stage = stage();
    for who in Caller::ALL {
        for seed in 0..25 {
            let scenes = visit(who, seed, &stage);
            for pair in scenes.windows(2) {
                for figure in &pair[1].figures {
                    if matches!(
                        figure.shape,
                        Shape::Dot | Shape::SmallHeart | Shape::LargeHeart
                    ) {
                        continue;
                    }
                    // It is near where one of its kind was, or has only now
                    // come (the flower, a bird just over the top edge).
                    let kind = |shape: Shape| match shape {
                        Shape::Flying(coat) => Shape::Lovebird(coat),
                        shape => shape,
                    };
                    // (One that turns round is another picture, and has its
                    // letter on the other side.)
                    let alike = |scene: &Scene| -> Vec<Figure> {
                        let like = |was: &&Figure| {
                            kind(was.shape) == kind(figure.shape) && was.mirrored == figure.mirrored
                        };
                        scene.figures.iter().filter(like).copied().collect()
                    };
                    let were = alike(&pair[0]);
                    if were.len() != alike(&pair[1]).len() {
                        continue;
                    }
                    let near = were
                        .iter()
                        .map(|was| {
                            let (x, y) = (figure.at.0 - was.at.0, figure.at.1 - was.at.1);
                            x.hypot(y)
                        })
                        .fold(f32::MAX, f32::min);
                    let new = near == f32::MAX;
                    // (A bow is a drift of five of its pixels; the pigeon is
                    // the fastest, and takes off out of the window.)
                    let most = match figure.shape {
                        Shape::Pigeon | Shape::Letter => 90.0,
                        Shape::Flying(_) => 60.0,
                        _ => 40.0,
                    };
                    assert!(new || near <= most, "{who:?} {seed}: {near} {figure:?}");
                }
            }
            let all = scenes.iter().flat_map(|scene| &scene.figures);
            for figure in all {
                assert_eq!((figure.at.0.fract(), figure.at.1.fract()), (0.0, 0.0));
                assert!((0.0..=1.0).contains(&figure.seen));
            }
        }
    }
}

/// The same window with the line that is typed at so far above the lower
/// edge of the session's window, in physical pixels (its lower side), and a
/// strip so high under that.
fn typed_above(edge: f32, strip: f32) -> Stage {
    let under = 1600.0 - strip;
    let line = ((422.0, under - edge - 30.0), (2566.0, under - edge));
    Stage {
        under,
        typed: vec![line],
        front: vec![line],
        ..stage()
    }
}

#[test]
fn along_the_bottom_they_stand_on_it_where_the_line_typed_at_is_well_above_it() {
    for stage in stages() {
        let pixel = stage.pixel();
        for who in BELOW {
            for seed in 0..40 {
                for figure in visit(who, seed, &stage)
                    .iter()
                    .flat_map(|scene| &scene.figures)
                {
                    let ((_, top), (_, foot)) = figure.bounds(pixel);
                    assert_eq!(figure.up_from, None);
                    // On the wing the pigeon is some of its pixels up; a
                    // swan lies one deep.
                    let off = stage.viewport.1 - foot;
                    let may = match figure.shape {
                        Shape::Hedgehogs => 0.0..=0.0,
                        Shape::Pigeon => 0.0..=FLIES_UP * pixel,
                        Shape::Swan => -pixel..=-pixel,
                        _ => continue,
                    };
                    assert!(may.contains(&off), "{figure:?}");
                    // Over the window by a third of its height, and what
                    // the pigeon rises.
                    let over = stage.under - top - may.end().max(0.0);
                    assert!(over <= (foot - top) / 3.0, "{who:?}: {over}");
                }
            }
        }
    }
}

#[test]
fn with_that_line_near_the_edge_they_go_lower_and_then_behind_the_window_and_all_come() {
    let (mut lower, mut behind) = (0, 0);
    // The line from well above the edge down to the edge itself; and the
    // strip as it is, and half as high.
    for strip in [72.0, 40.0] {
        for edge in (0..=80).step_by(2).map(|edge| edge as f32) {
            let stage = typed_above(edge, strip);
            let pixel = stage.pixel();
            for who in BELOW {
                let rows = who.rows().unwrap();
                let low = stage
                    .low(rows)
                    .unwrap_or_else(|| panic!("{who:?} {edge} {strip}"));
                for figure in visit(who, 3, &stage)
                    .iter()
                    .flat_map(|scene| &scene.figures)
                {
                    if !matches!(figure.shape, Shape::Hedgehogs | Shape::Pigeon | Shape::Swan) {
                        continue;
                    }
                    let ((_, top), (_, foot)) = figure.bounds(pixel);
                    // Never over the line, by its own height or by the
                    // window's edge it is behind.
                    let from = figure.up_from.unwrap_or(top);
                    assert!(from >= stage.typed[0].1.1, "{who:?} {edge}: {figure:?}");
                    if let Some(edge) = figure.up_from {
                        assert_eq!(edge, stage.under);
                    }
                    // No lower than it must be, and never by more than a
                    // good quarter of it.
                    let down = foot - stage.viewport.1;
                    assert!(
                        down <= rows * SINKS * pixel + pixel,
                        "{who:?} {edge}: {down}"
                    );
                }
                lower += usize::from(low.down > 0.0 && low.edge.is_none());
                behind += usize::from(low.edge.is_some());
                assert_eq!(low.down % pixel, 0.0);
            }
        }
    }
    assert!(lower > 20 && behind > 10, "{lower} lower, {behind} behind");
    // With hardly any strip at all there would be nothing to see of them.
    for who in BELOW {
        assert_eq!(who.plan(1, &typed_above(10.0, 20.0)), None, "{who:?}");
    }
}

#[test]
fn as_that_line_moves_they_go_down_and_up_by_and_by() {
    let mut world = Watched::new(false);
    world.stage = typed_above(80.0, 72.0);
    world.callers.have_due(Caller::Hedgehogs, 1);
    while world.far() < 3.0 {
        world.frame(FRAME.into());
    }
    let top = |world: &Watched| {
        let scene = world.callers.call().unwrap().scene(&world.stage).unwrap();
        scene.figures[0].at.1
    };
    let stands = top(&world);
    for (edge, lower) in [(14.0, 16.0), (80.0, 0.0)] {
        world.stage = typed_above(edge, 72.0);
        let mut before = top(&world);
        for _ in 0..40 {
            world.frame(FRAME.into());
            let now = top(&world);
            assert!((now - before).abs() <= 4.0, "{before} to {now}");
            before = now;
        }
        assert_eq!(before - stands, lower, "{edge}");
    }
}

#[test]
fn none_stops_at_a_tag_or_a_button_or_before_the_flower_box() {
    for stage in stages() {
        for who in BELOW {
            for seed in 0..60 {
                let scenes = visit(who, seed, &stage);
                // Where it is the same for a second it has stopped.
                for pair in scenes.windows(31) {
                    let of = |scene: &Scene| {
                        scene
                            .figures
                            .iter()
                            .find(|f| f.shape != Shape::Water)
                            .copied()
                    };
                    let (Some(was), Some(now)) = (of(&pair[0]), of(&pair[30])) else {
                        continue;
                    };
                    if was.at != now.at || was.shape != now.shape {
                        continue;
                    }
                    let ((from, _), (to, _)) = now.bounds(stage.pixel());
                    for (left, right) in &stage.kept {
                        assert!(to <= *left || from >= *right, "{who:?} {seed}: {now:?}");
                    }
                }
            }
        }
    }
    // With no place to stop at all it walks on through.
    let full = Stage {
        kept: vec![(0.0, 2600.0)],
        ..stage()
    };
    let Some(Plan::Walk { stops, .. }) = Caller::Hedgehogs.plan(1, &full) else {
        panic!("it does not come");
    };
    assert_eq!(stops, None);
    assert!(visit(Caller::Hedgehogs, 1, &full).len() > 300);
    // (The swans come to meet, and do not come.)
    assert_eq!(Caller::Swans.plan(1, &full), None);
}

#[test]
fn where_there_is_no_room_none_comes() {
    // Nowhere on an edge is clear for as wide as a pair is, or there is no
    // edge.
    for clear in [vec![], vec![(500.0, 610.0), (900.0, 1100.0)]] {
        let edges = vec![Edge { y: 116.0, clear }];
        let taken = Stage { edges, ..stage() };
        assert_eq!(Caller::Lovebirds.plan(1, &taken), None);
    }
    // Nothing is known of the window: nobody.
    for who in Caller::ALL {
        assert_eq!(who.plan(1, &Stage::default()), None, "{who:?}");
    }
}

#[test]
fn whatever_line_is_typed_at_it_cuts_none_of_them_across() {
    // The line at every height a terminal of this size has one at, all the
    // way across the window.
    let mut stood = 0;
    for row in 0..46 {
        let top = 134.0 + 30.0 * row as f32;
        let typed = ((422.0, top), (2566.0, top + 30.0));
        let mut front = stage().front;
        front.pop();
        front.push(typed);
        let stage = Stage {
            typed: vec![typed],
            front: front.clone(),
            ..stage()
        };
        let pixel = stage.pixel();
        for who in Caller::ALL {
            for seed in 0..12 {
                let call = Call::new(who, seed, false, &stage);
                let mut call = call.unwrap_or_else(|| panic!("{who:?} {row}"));
                stood += 1;
                while let Some(scene) = call.scene(&stage) {
                    for figure in &scene.figures {
                        let (from, to) = figure.bounds(pixel);
                        let meets = |(start, end): &Part| {
                            from.0 < end.0 && to.0 > start.0 && from.1 < end.1 && to.1 > start.1
                        };
                        let heart = matches!(figure.shape, Shape::SmallHeart | Shape::LargeHeart);
                        if heart {
                            // Never cut by anything, nor by the window.
                            assert!(!front.iter().any(meets), "{who:?} {row}: {figure:?}");
                            assert!(from.1 >= 0.0, "{who:?}: {figure:?}");
                        }
                        match figure.shape {
                            // It comes up from behind the line.
                            Shape::Balloon => assert_eq!(figure.down_to, Some(top)),
                            // (On its way to the pet the bee may cross it,
                            // and the lovebirds as they fly in, if it is in
                            // the first row; the bee's heart is clear.)
                            Shape::Bee | Shape::Burst | Shape::Flying(_) => {}
                            // (What is behind the window's edge is not cut by
                            // what is in the window.)
                            _ if figure.up_from.is_some_and(|from| from >= typed.1.1) => {}
                            _ => assert!(!meets(&typed), "{who:?} {row}: {figure:?}"),
                        }
                    }
                    call.into += 0.1;
                }
            }
        }
    }
    assert!(stood > 3000, "{stood}");
}

#[test]
fn the_hearts_are_there_where_there_is_room_and_between_the_two_where_there_is_not() {
    let hearts = |who: Caller, stage: &Stage| {
        let scenes = visit(who, 1, stage);
        let shapes = scenes
            .iter()
            .flat_map(|scene| &scene.figures)
            .map(|figure| figure.shape);
        let shapes: Vec<Shape> = shapes.collect();
        [Shape::SmallHeart, Shape::LargeHeart].map(|shape| shapes.contains(&shape))
    };
    assert_eq!(hearts(Caller::Hedgehogs, &stage()), [true, false]);
    assert_eq!(hearts(Caller::Lovebirds, &stage()), [true, true]);
    // Over the swans there is room for a large one with the line higher up,
    // and for small ones only where it is close.
    let line = |top: f32| {
        let typed = ((422.0, top), (2566.0, top + 30.0));
        Stage {
            typed: vec![typed],
            front: vec![typed],
            ..stage()
        }
    };
    assert_eq!(hearts(Caller::Swans, &line(1200.0)), [true, true]);
    assert_eq!(hearts(Caller::Swans, &line(1450.0)), [true, false]);
}

#[test]
fn the_balloon_comes_up_from_behind_the_line_that_is_typed_at() {
    let stage = stage();
    let first = &visit(Caller::Balloon, 1, &stage)[0].figures[0];
    assert_eq!((first.at.1, first.down_to), (1420.0, Some(1420.0)));
    // With no such line in sight, from the bottom of the window.
    let none = Stage {
        typed: vec![],
        ..stage.clone()
    };
    let first = &visit(Caller::Balloon, 1, &none)[0].figures[0];
    assert_eq!((first.at.1, first.down_to), (1600.0, None));
    // Of two windows side by side, the one it rises through.
    let two = Stage {
        typed: vec![
            ((422.0, 1000.0), (700.0, 1030.0)),
            ((720.0, 1300.0), (2566.0, 1330.0)),
        ],
        ..stage
    };
    let first = &visit(Caller::Balloon, 1, &two)[0].figures[0];
    assert_eq!(first.down_to, Some(1300.0));
}

#[test]
fn the_lovebirds_sit_where_it_is_clear_and_end_side_by_side() {
    let stage = stage();
    let pixel = stage.pixel();
    for seed in 0..60 {
        let mut together = 0;
        for scene in visit(Caller::Lovebirds, seed, &stage) {
            let sits = |coat| {
                let of = move |figure: &&Figure| figure.shape == Shape::Lovebird(coat);
                scene.figures.iter().find(of).copied()
            };
            for figure in [sits(Coat::Green), sits(Coat::Blue)].into_iter().flatten() {
                let ((from, top), (to, _)) = figure.bounds(pixel);
                assert!(from >= 830.0 && to <= 1070.0, "{seed}: {from} to {to}");
                // Its feet are on the edge, or just over it in a hop.
                let feet = top + FEET * pixel;
                assert!((108.0..=116.0).contains(&feet), "{seed}: {feet}");
            }
            if let (Some(green), Some(blue)) = (sits(Coat::Green), sits(Coat::Blue)) {
                let apart = blue.at.0 - (green.at.0 + 15.0 * pixel);
                assert!(apart >= 0.0, "{seed}: one in the other");
                assert!(!green.mirrored && blue.mirrored);
                together += usize::from(apart == 0.0);
            }
        }
        // For most of their stay.
        assert!(together as f32 * FRAME > SITS * 0.6, "{seed}: {together}");
    }
}

#[test]
fn the_bee_brings_the_pet_its_flower_and_flies_on_with_it_where_there_is_none() {
    let with = visit(Caller::Bee, 3, &stage());
    let flower = |scenes: &[Scene]| {
        let has = |scene: &&Scene| scene.figures.iter().any(|f| f.shape == Shape::Flower);
        scenes.iter().filter(has).count() as f32 * FRAME
    };
    assert!(flower(&with) > 4.0);
    // It comes to lie on the row the pet stands on, beside it.
    let lies = with[with.len() - 20].figures[0];
    assert_eq!(lies.shape, Shape::Flower);
    let ((left, _), (_, foot)) = lies.bounds(4.0);
    assert_eq!(foot, 144.0);
    assert!(left > 132.0 + 24.0);
    let without = Stage {
        pet: None,
        ..stage()
    };
    let without = visit(Caller::Bee, 3, &without);
    assert_eq!(flower(&without), 0.0);
    // The way it flies is a heart: thirty dots of it, all there at once.
    let dots = |scene: &Scene| {
        scene
            .figures
            .iter()
            .filter(|f| f.shape == Shape::Dot)
            .count()
    };
    assert_eq!(with.iter().map(dots).max(), Some(30));
    assert_eq!(dots(with.last().unwrap()), 0);
}

#[test]
fn the_flower_stays_where_it_fell_when_the_pet_walks_off() {
    let mut world = Watched::new(false);
    world.callers.have_due(Caller::Bee, 3);
    let flower = |world: &Watched| {
        let scene = world.callers.call()?.scene(&world.stage)?;
        let flower = scene.figures.iter().find(|f| f.shape == Shape::Flower);
        flower.map(|flower| flower.at)
    };
    while world.far() < GIVES + 1.2 {
        world.frame(0.05);
    }
    let lies = flower(&world).unwrap();
    world.stage.pet = Some(((260.0, 102.0), 144.0));
    world.frame(0.05);
    assert_eq!(flower(&world), Some(lies));
    // (It is off its place altogether: a panel is open, say.)
    world.stage.pet = None;
    world.frame(0.05);
    assert_eq!(flower(&world), Some(lies));
}

/// The visits by a clock of the test's own, with the queue and a window.
struct Watched {
    start: Instant,
    secs: f64,
    /// What the clock on the wall says at the start.
    wall: f64,
    callers: Callers,
    queue: Queue,
    stage: Stage,
    typed: Option<f64>,
    asking: bool,
    pointer: Option<(f32, f32)>,
    unseen: bool,
    next: Next,
    frames: usize,
}

impl Watched {
    fn new(by_clock: bool) -> Self {
        Self {
            start: Instant::now(),
            secs: 0.0,
            wall: 1_801_440_000.0,
            callers: Callers::new(SEED, by_clock),
            queue: Queue::new(SEED),
            stage: stage(),
            typed: None,
            asking: false,
            pointer: None,
            unseen: false,
            next: Next::Nothing,
            frames: 0,
        }
    }

    fn at(&self, secs: f64) -> Instant {
        self.start + Duration::from_secs_f64(secs)
    }

    /// A frame, `after` so long, as the window draws one: the queue is told,
    /// the visits are tended, and the queue is told again.
    fn frame(&mut self, after: f64) {
        self.secs += after;
        self.frames += 1;
        let now = self.at(self.secs);
        let typed = self.typed.map(|typed| self.at(typed));
        let stage = self.callers.wants_stage().then_some(&self.stage);
        self.queue.tend(now, &self.callers.facts(self.unseen));
        let clock = Some(self.wall + self.secs);
        let world = World {
            clock,
            grounded: self.unseen,
            typed,
            asking: self.asking,
            pointer: self.pointer,
            day: self.stage.day,
        };
        let own = self.callers.tend(now, world, stage, &mut self.queue);
        let queue = self.queue.settle(now, &self.callers.facts(self.unseen));
        self.next = match (own, queue) {
            (Next::Flying, _) | (_, Next::Flying) => Next::Flying,
            (Next::At(a), Next::At(b)) => Next::At(a.min(b)),
            (Next::Nothing, next) | (next, Next::Nothing) => next,
        };
    }

    /// The next frame they ask for: how long until then.
    fn wait(&self) -> Option<f64> {
        match self.next {
            Next::Flying => Some(1.0 / 60.0),
            Next::At(at) => Some(
                (at.saturating_duration_since(self.at(self.secs)))
                    .as_secs_f64()
                    .max(0.001),
            ),
            Next::Nothing => None,
        }
    }

    fn there(&self) -> Option<Caller> {
        self.callers.call().map(|call| call.who)
    }

    fn far(&self) -> f32 {
        self.callers.call().map_or(-1.0, |call| call.into)
    }
}

#[test]
fn through_a_day_they_come_one_at_a_time_with_a_pause_between_and_all_of_them_come() {
    let mut world = Watched::new(true);
    world.frame(0.0);
    let mut came = [0; CALLERS];
    let (mut ended, mut last) = (None::<f64>, None);
    let mut idle = 0;
    while world.secs < 86_400.0 {
        let wait = world.wait().expect("they come by the clock");
        world.frame(wait);
        let there = world.there();
        match (last, there) {
            (None, Some(who)) => {
                came[who.place()] += 1;
                if let Some(ended) = ended {
                    let pause = world.secs - ended;
                    assert!(pause >= turns::PAUSE.0 - 0.1, "{who:?} after {pause}");
                }
            }
            (Some(_), None) => ended = Some(world.secs),
            (Some(was), Some(is)) => assert_eq!(was, is, "one straight after the other"),
            (None, None) => idle += 1,
        }
        last = there;
    }
    for who in Caller::ALL {
        let (least, most) = who.apart(3);
        let due = 1440.0 * 2.0 / (least + most);
        let came = f64::from(came[who.place()]);
        assert!(
            came >= due * 0.85 && came <= due + 2.0,
            "{who:?}: {came} of {due}"
        );
    }
    // Between visits there is hardly a frame: one or two as each falls due.
    let visits: i32 = came.iter().sum();
    assert!(idle < 6 * visits, "{idle} frames with nobody there");
    // And in one no more than thirty a second.
    assert!(world.frames < visits as usize * 30 * 35, "{}", world.frames);
}

#[test]
fn nobody_comes_offscreen_by_itself_nor_while_none_can() {
    let mut world = Watched::new(false);
    world.frame(0.0);
    assert_eq!(world.next, Next::Nothing);
    world.frame(7200.0);
    assert_eq!((world.there(), world.next), (None, Next::Nothing));
    // Out of the season, or not seen: no frame asked for, and whoever is
    // there is gone at once.
    let mut world = Watched::new(true);
    world.callers.have_due(Caller::Balloon, 1);
    for _ in 0..4 {
        world.frame(0.02);
    }
    assert_eq!(world.there(), Some(Caller::Balloon));
    world.unseen = true;
    world.frame(0.02);
    assert_eq!((world.there(), world.next), (None, Next::Nothing));
}

#[test]
fn a_moment_that_was_not_looked_at_in_time_is_missed() {
    // The balloon's next moment.
    let world = Watched::new(true);
    let (at, _) = Caller::Balloon.next(SEED, 3, world.wall);
    for (late, comes) in [
        (0.0, true),
        (1.5, true),
        (3.0, false),
        (3600.0 * 5.0, false),
    ] {
        let mut world = Watched::new(true);
        // (Near it, so that nobody else's moment is in between.)
        world.wall = at - 0.5;
        world.frame(0.0);
        world.frame(0.5 + late);
        let due = world
            .callers
            .due
            .iter()
            .any(|due| due.who == Caller::Balloon);
        let let_go = world
            .callers
            .arriving
            .is_some_and(|(who, ..)| who == Caller::Balloon);
        assert_eq!(due || let_go, comes, "{late}");
    }
}

#[test]
fn none_sets_out_beside_somebody_typing_until_they_pause() {
    let mut world = Watched::new(false);
    world.callers.have_due(Caller::Hedgehogs, 1);
    // A key every third of a second for ten seconds.
    for key in 0..30 {
        world.typed = Some(world.secs);
        world.frame(1.0 / 3.0);
        assert_eq!(world.there(), None, "{key}");
    }
    // It asks to be looked at when they have been quiet for long enough,
    // and sets out then.
    let quiet = world.typed.unwrap() + 1.5;
    let wait = world.wait().unwrap();
    assert!((world.secs + wait - quiet).abs() < 0.01, "{wait}");
    world.frame(wait - 0.05);
    world.frame(0.01);
    assert_eq!(world.there(), None);
    world.frame(0.06);
    world.frame(0.02);
    assert_eq!(world.there(), Some(Caller::Hedgehogs));
}

#[test]
fn while_claude_asks_something_they_are_put_off_and_not_lost() {
    let mut world = Watched::new(false);
    world.callers.have_due(Caller::Balloon, 1);
    world.asking = true;
    // For some minutes, a question left where it is.
    for _ in 0..54 {
        world.frame(10.0);
        assert_eq!(world.there(), None);
    }
    // And nothing asked of the window for it.
    assert_eq!(world.next, Next::Nothing);
    world.asking = false;
    world.frame(0.02);
    world.frame(0.02);
    assert_eq!(world.there(), Some(Caller::Balloon));
}

#[test]
fn one_that_sits_or_stands_begins_no_move_beside_somebody_typing_but_not_for_ever() {
    let mut world = Watched::new(false);
    world.callers.have_due(Caller::Lovebirds, 1);
    while world.far() < FLIES_IN + APART + 0.3 {
        world.frame(0.05);
    }
    // They have landed, and sit apart. Nothing in them moves while keys are
    // pressed.
    let still = world.callers.call().unwrap().scene(&world.stage);
    assert!(!still.as_ref().unwrap().moving);
    let into = world.far();
    let typed_from = world.secs;
    while world.secs < typed_from + f64::from(HOLDS) - 0.3 {
        world.typed = Some(world.secs);
        world.frame(0.1);
        assert_eq!(world.far(), into);
        assert_eq!(world.callers.call().unwrap().scene(&world.stage), still);
    }
    // But after so long they go on, or they would never be off.
    for _ in 0..20 {
        world.typed = Some(world.secs);
        world.frame(0.1);
    }
    assert!(world.far() > into + 1.0);
    // One that is on its way does not stop in the middle of it.
    let mut world = Watched::new(false);
    world.callers.have_due(Caller::Hedgehogs, 1);
    world.frame(0.02);
    world.frame(0.02);
    let from = world.far();
    for _ in 0..10 {
        world.typed = Some(world.secs);
        world.frame(0.1);
    }
    assert!((world.far() - from - 1.0).abs() < 0.05);
}

#[test]
fn the_lovebirds_are_off_when_the_pointer_comes_near_or_their_edge_goes() {
    let land = || {
        let mut world = Watched::new(false);
        world.callers.have_due(Caller::Lovebirds, 1);
        while world.far() < 6.0 {
            world.frame(0.05);
        }
        world
    };
    let gone_in = |world: &mut Watched| {
        let from = world.secs;
        while world.there().is_some() {
            world.frame(0.05);
        }
        world.secs - from
    };
    // Left alone they sit.
    let mut world = land();
    world.pointer = Some((2000.0, 900.0));
    assert!(gone_in(&mut world) > 8.0);
    // The pointer comes near: they fly, and are gone in two seconds.
    let mut world = land();
    let green = world
        .callers
        .call()
        .unwrap()
        .scene(&world.stage)
        .unwrap()
        .figures[0];
    world.pointer = Some((green.at.0 + 40.0, green.at.1 + 90.0));
    world.frame(0.05);
    world.frame(0.05);
    let flies = |figure: &Figure| matches!(figure.shape, Shape::Flying(_));
    let scene = world.callers.call().unwrap().scene(&world.stage).unwrap();
    assert!(scene.figures.iter().any(flies));
    assert!(gone_in(&mut world) < 2.0);
    // So they do when the window they sit on is gone, or something is
    // where they sit.
    for edges in [
        vec![],
        vec![Edge {
            y: 116.0,
            clear: vec![(440.0, 700.0)],
        }],
    ] {
        let mut world = land();
        world.stage.edges = edges;
        assert!(gone_in(&mut world) < 2.0);
    }
}

#[test]
fn the_balloon_bursts_where_it_is_and_only_once() {
    let mut world = Watched::new(false);
    assert!(!world.callers.burst());
    world.callers.have_due(Caller::Balloon, 1);
    while world.far() < 9.0 {
        world.frame(0.05);
    }
    let at = |world: &Watched| {
        let scene = world.callers.call()?.scene(&world.stage)?;
        Some((scene.figures[0].shape, scene.figures[0].at))
    };
    let (_, was) = at(&world).unwrap();
    assert!(world.callers.burst() && !world.callers.burst());
    world.frame(0.02);
    let (shape, now) = at(&world).unwrap();
    assert_eq!(shape, Shape::Burst);
    assert!((was.1 - now.1).abs() < 12.0 && (was.0 - now.0).abs() < 12.0);
    for _ in 0..6 {
        world.frame(0.05);
    }
    assert_eq!(world.there(), None);
}

#[test]
fn a_visit_the_app_stood_still_in_is_over_and_does_not_carry_on() {
    let mut world = Watched::new(false);
    world.callers.have_due(Caller::Hedgehogs, 1);
    while world.far() < 5.0 {
        world.frame(0.05);
    }
    world.frame(1.0);
    assert!(world.far() > 5.9);
    world.frame(f64::from(STALL) + 0.1);
    assert_eq!(world.there(), None);
}

#[test]
fn kept_for_a_picture_it_stays_as_it_is() {
    let stage = stage();
    for who in Caller::ALL {
        let mut callers = Callers::new(SEED, false);
        assert!(callers.send(who, 2, &stage), "{who:?}");
        callers.pin(0.4, &stage);
        let was = callers.call().unwrap().scene(&stage);
        assert!(was.as_ref().is_some_and(|scene| !scene.figures.is_empty()));
        let mut world = Watched::new(false);
        world.callers = callers;
        for _ in 0..30 {
            world.frame(0.5);
        }
        assert_eq!(world.callers.call().unwrap().scene(&stage), was, "{who:?}");
    }
}

/// The window on another day, with another pet, or none.
fn on(day: u32, skin: Option<Skin>) -> Stage {
    Stage {
        day,
        skin,
        ..stage()
    }
}

/// A flight of Cupid's.
fn flight(seed: u64, stage: &Stage) -> Call {
    Call::new(Caller::Cupid, seed, false, stage).unwrap()
}

/// The visits with that one under way.
fn with(call: Call) -> Callers {
    Callers {
        call: Some(call),
        ..Callers::new(SEED, false)
    }
}

fn form(call: &Call) -> Form {
    match call.plan {
        Plan::Cross { form, .. } => form,
        plan => panic!("{plan:?}"),
    }
}

#[test]
fn the_pet_flies_two_times_in_five_and_on_the_day_one_in_four_and_never_put_away() {
    const FLIGHTS: u64 = 6_000;
    let share = |stage: &Stage, of: Form| {
        let flown = (0..FLIGHTS).filter(|seed| form(&flight(*seed, stage)) == of);
        flown.count() as f64 / FLIGHTS as f64
    };
    for skin in [Skin::Pixel, Skin::Shepherd] {
        for day in [1, 9, 13, 15] {
            let stage = on(day, Some(skin));
            assert!((0.37..0.43).contains(&share(&stage, Form::Pet(skin))));
            assert!((0.57..0.63).contains(&share(&stage, Form::Classic)));
        }
        let the_day = on(14, Some(skin));
        assert!((0.22..0.28).contains(&share(&the_day, Form::Pet(skin))));
        assert!((0.72..0.78).contains(&share(&the_day, Form::Post)));
    }
    assert_eq!(share(&on(9, None), Form::Classic), 1.0);
    assert_eq!(share(&on(14, None), Form::Post), 1.0);
}

#[test]
fn he_crosses_the_window_from_left_to_right_wholly_in_it_up_and_down_and_is_gone() {
    for stage in stages() {
        for (day, seed) in [(9, 1), (9, 2), (9, 5), (14, 1), (14, 3), (14, 8)] {
            let stage = Stage {
                day,
                ..stage.clone()
            };
            let scenes = visit(Caller::Cupid, seed, &stage);
            let long = scenes.len() as f32 * FRAME;
            assert!((10.0..=cupid::LONGEST).contains(&long), "{long}");
            let mut last = f32::MIN;
            for scene in &scenes {
                assert!(scene.moving && scene.figures.len() == 1);
                let ((x, top), (to, foot)) = scene.figures[0].bounds(stage.pixel());
                assert!(x >= last && top >= 0.0 && foot <= stage.viewport.1);
                assert!(to >= 0.0 && x <= stage.viewport.0);
                last = x;
            }
        }
        // His wings beat, and his bow is drawn until he has let his arrow go.
        let mut call = flight(1, &stage);
        let frame = |call: &Call| call.scene(&stage).unwrap().figures[0].frame;
        let mut beats = Vec::new();
        for _ in 0..30 {
            call.into += FRAME;
            beats.push(frame(&call));
        }
        for beat in 0..3 {
            assert!(beats.contains(&beat));
        }
        assert!(beats.iter().all(|frame| *frame < 3));
        let brings = call.brings.unwrap();
        for (parcel, gone) in [(Parcel::Arrow, true), (Parcel::Box, false)] {
            call.brings = Some(Brings { parcel, ..brings });
            call.gave = true;
            assert_eq!(frame(&call) >= 3, gone, "{parcel:?}");
        }
    }
    // In a window too small for him he does not come.
    let small = Stage {
        viewport: (500.0, 400.0),
        ..stage()
    };
    assert_eq!(Call::new(Caller::Cupid, 1, false, &small), None);
}

/// A flight from its start to its end: what is let go by itself, and where.
fn flown(call: Call, stage: &Stage) -> Vec<Given> {
    let mut callers = with(call);
    let mut given = Vec::new();
    while callers.call.is_some_and(|call| call.scene(stage).is_some()) {
        if let Some(one) = callers.lets_go(stage) {
            given.push(one);
            callers.gave(stage.day);
        }
        callers.call.as_mut().unwrap().into += FRAME;
    }
    given
}

#[test]
fn he_lets_something_go_on_every_second_flight_and_on_the_day_on_every_one() {
    let stage = stage();
    let (mut let_go, mut boxes, mut floats) = (0, 0, 0);
    for seed in 0..1_000 {
        let given = flown(flight(seed, &stage), &stage);
        assert!(given.len() <= 1, "{seed}");
        let Some(one) = given.first() else { continue };
        let_go += 1;
        boxes += usize::from(one.parcel == Parcel::Box);
        floats += usize::from(one.aim.floats);
        assert!(matches!(one.parcel, Parcel::Box | Parcel::Arrow));
        // Well inside the window, from where he is, whose pixels are larger
        // than the others'.
        let (width, height) = stage.viewport;
        assert!((width * 0.25..width * 0.85).contains(&one.from.0));
        assert!((0.0..height * 0.6).contains(&one.from.1));
        assert_eq!((one.pixel, one.sure, one.put_down), (6, false, false));
    }
    assert!((440..560).contains(&let_go), "{let_go}");
    let share = |some: usize| some as f64 / f64::from(let_go);
    assert!((0.4..0.6).contains(&share(boxes)), "{boxes}");
    assert!((0.57..0.77).contains(&share(floats)), "{floats}");
    let the_day = on(14, Some(Skin::Shepherd));
    for seed in 0..300 {
        assert_eq!(flown(flight(seed, &the_day), &the_day).len(), 1, "{seed}");
        // And one that is promised, on any day.
        let sure = Call::new(Caller::Cupid, seed, true, &stage).unwrap();
        assert_eq!(flown(sure, &stage).len(), 1, "{seed}");
    }
}

#[test]
fn clicked_he_lets_something_go_whether_or_not_he_would_have_and_only_once_a_flight() {
    let stage = stage();
    for seed in 0..200 {
        let mut call = flight(seed, &stage);
        call.into = 3.0;
        let mut callers = with(call);
        assert!(callers.gives());
        let caught = callers.caught(&stage).unwrap();
        assert!(caught.sure && caught.parcel != Parcel::Bag);
        callers.gave(9);
        assert!(!callers.gives());
        assert_eq!(callers.caught(&stage), None, "{seed}: twice");
        // Nor does he by himself after that.
        for _ in 0..300 {
            callers.call.as_mut().unwrap().into += FRAME;
            assert_eq!(callers.lets_go(&stage), None, "{seed}: a second");
        }
    }
    // Nobody else is caught.
    for who in Caller::ALL {
        if who != Caller::Cupid
            && let Some(call) = Call::new(who, 1, false, &stage)
        {
            assert_eq!(with(call).caught(&stage), None, "{who:?}");
        }
    }
}

#[test]
fn a_flight_of_the_pets_is_over_when_it_is_put_away() {
    let there = on(9, Some(Skin::Pixel));
    let seed = (0..50).find(|seed| flight(*seed, &there).by_the_pet());
    let mut callers = with(flight(seed.unwrap(), &there));
    let now = Instant::now();
    callers.go_on(now, false, None, Some(&there));
    callers.go_on(now + Duration::from_millis(30), false, None, Some(&there));
    assert!(callers.call.is_some());
    let away = on(9, None);
    callers.go_on(now + Duration::from_millis(60), false, None, Some(&away));
    assert_eq!(callers.call, None);
}

#[test]
fn the_pigeon_puts_its_letter_down_on_every_second_visit_and_goes_without_it() {
    let stage = stage();
    let mut put_down = 0;
    for seed in 0..600 {
        let call = Call::new(Caller::Pigeon, seed, false, &stage).unwrap();
        let given = flown(call, &stage);
        assert!(given.len() <= 1);
        let Some(one) = given.first() else { continue };
        put_down += 1;
        assert!(one.put_down && one.parcel == Parcel::Letter);
        assert!(one.from.1 > stage.viewport.1 * 0.9, "{:?}", one.from);
    }
    assert!((240..360).contains(&put_down), "{put_down}");
    let mut call = Call::new(Caller::Pigeon, 1, true, &stage).unwrap();
    let carries = |call: &Call| {
        let scene = call.scene(&stage).unwrap();
        scene.figures.iter().any(|f| f.shape == Shape::Letter)
    };
    call.into = 2.0;
    assert!(carries(&call));
    call.gave = true;
    assert!(!carries(&call));
}

#[test]
fn the_balloons_bag_comes_down_when_it_is_burst_and_only_then() {
    let stage = stage();
    for seed in 0..100 {
        let call = Call::new(Caller::Balloon, seed, false, &stage).unwrap();
        assert_eq!(flown(call, &stage), [], "{seed}: by itself");
        let mut callers = with(Call { into: 9.0, ..call });
        assert_eq!(callers.bag(&stage), None, "{seed}: whole");
        let whole = call_bounds(&callers, &stage);
        assert!(callers.burst() && !callers.burst());
        let bag = callers.bag(&stage).unwrap();
        assert_eq!((bag.parcel, bag.sure), (Parcel::Bag, true));
        // From where it hung.
        let ((_, y), (_, foot)) = whole;
        assert!((y..=foot).contains(&bag.from.1));
        callers.gave(9);
        assert_eq!(callers.bag(&stage), None, "{seed}: a second");
    }
}

#[test]
fn the_bag_comes_down_from_its_own_middle_whichever_way_it_had_swung() {
    let stage = stage();
    let pixel = stage.pixel();
    let mut swung = std::collections::BTreeSet::new();
    for tenths in 60..160 {
        let call = Call::new(Caller::Balloon, 1, false, &stage).unwrap();
        let into = tenths as f32 / 10.0;
        let mut callers = with(Call { into, ..call });
        let balloon = callers.call.unwrap().scene(&stage).unwrap().figures[0];
        assert!(callers.burst());
        let bag = callers.bag(&stage).unwrap();
        // The columns it has in that picture, in the last of its rows.
        let rows = art::BALLOON[balloon.frame];
        let last = rows
            .iter()
            .rfind(|row| row.bytes().any(|cell| cell != b'.'));
        let on = |cell: u8| cell != b'.';
        let (first, last) = last
            .and_then(|row| Some((row.bytes().position(on)?, row.bytes().rposition(on)?)))
            .unwrap();
        let middle = balloon.at.0 + (first + last + 1) as f32 / 2.0 * pixel;
        assert_eq!(bag.from.0, middle, "{into}: frame {}", balloon.frame);
        swung.insert(balloon.frame);
    }
    assert_eq!(swung.len(), art::BALLOON.len());
}

fn call_bounds(callers: &Callers, stage: &Stage) -> Part {
    let scene = callers.call.unwrap().scene(stage).unwrap();
    scene.figures[0].bounds(stage.pixel())
}

#[test]
fn on_the_day_he_comes_every_ten_minutes() {
    let mut at = 1_802_563_200.0;
    let last = at + 86_400.0;
    let (first, _) = Caller::Cupid.next(SEED, 14, at);
    at = first;
    let mut flights = 0;
    while at < last {
        let (next, _) = Caller::Cupid.next(SEED, 14, at);
        assert!((539.0..661.0).contains(&(next - at)), "{}", next - at);
        (at, flights) = (next, flights + 1);
    }
    assert!((140..148).contains(&flights), "{flights}");
    // Nobody else has another timetable on that day.
    for who in Caller::ALL {
        let same = who.next(SEED, 14, first) == who.next(SEED, 3, first);
        assert_eq!(same, who != Caller::Cupid, "{who:?}");
    }
}

/// How long after the window is first seen the first parcel is let go, on a
/// day, within the first so many seconds.
fn first_parcel(day: u32, wall: f64, within: f64) -> Option<f64> {
    let mut world = Watched::new(true);
    world.wall = wall;
    world.stage = on(day, Some(Skin::Shepherd));
    world.frame(0.0);
    while world.secs < within {
        let wait = world.wait().expect("they come by the clock");
        world.frame(wait);
        let stage = world.stage.clone();
        if world.callers.lets_go(&stage).is_some() {
            return Some(world.secs);
        }
    }
    None
}

#[test]
fn on_the_day_after_the_first_parcel_is_there_within_ten_minutes_of_the_window_being_seen() {
    let midnight = 1_802_649_600.0;
    let mut without = 0;
    for start in 0..40 {
        let wall = midnight + 1_937.0 * f64::from(start);
        let there = first_parcel(15, wall, 600.0);
        assert!(there.is_some(), "{start}");
        without += usize::from(first_parcel(12, wall, 600.0).is_none());
    }
    // On another day it may well take longer.
    assert!(without > 20, "{without}");
    // Once one has been let go no more are promised, that day.
    let mut callers = Callers::new(SEED, true);
    callers.keep_the_promise(Some(midnight), 15);
    assert!(callers.promised.is_some());
    callers.gave(15);
    callers.keep_the_promise(Some(midnight + 900.0), 15);
    assert_eq!((callers.promised, callers.due.len()), (None, 0));
    // Hidden and seen again, the promise is what it was.
    let mut callers = Callers::new(SEED, true);
    callers.keep_the_promise(Some(midnight), 15);
    let promised = callers.promised;
    callers.clear();
    callers.keep_the_promise(Some(midnight + 30.0), 15);
    assert_eq!(callers.promised, promised);
}

/// How somebody goes about it: how much of what lies there they open, and how
/// many of the flights and the balloons that pass they click on.
#[derive(Clone, Copy)]
struct Habit {
    opens: f64,
    clicks: f64,
}

/// How many of the thirty somebody has at the end of a season who has the app
/// open eight hours on each working day of it, by the visits' own timetables.
fn collected(year: u64, habit: Habit) -> usize {
    use crate::valentine::sweets::{self, SWEETS};
    let seed = SEED ^ year << 20;
    // The first of February 2027, a Monday, at nine; and on to the fifteenth,
    // a Monday as well. (Another year's chances on the same days.)
    let first = 1_801_472_400.0;
    let stage = |day| on(day, Some(Skin::Pixel));
    let (mut had, mut lately) = (vec![false; SWEETS.len()], Vec::new());
    let mut dice = 0;
    let mut roll = |of: f64| {
        dice += 1;
        chance(seed, dice, 0xd1ce) < of
    };
    let mut halved = false;
    for day in (1..=15).filter(|day| ![6, 7, 13, 14].contains(day)) {
        let from = first + f64::from(day - 1) * 86_400.0;
        for who in [Caller::Cupid, Caller::Pigeon, Caller::Balloon] {
            let mut at = from;
            loop {
                let (next, count) = who.next(seed, day, at);
                if next > from + 8.0 * 3_600.0 {
                    break;
                }
                at = next;
                let own = seed ^ (count as u64) << 8 ^ who.place() as u64;
                let call = Call::new(who, own, false, &stage(day));
                let Some(brings) = call.and_then(|call| call.brings) else {
                    continue;
                };
                let clicked = who != Caller::Pigeon && roll(habit.clicks);
                // (Whoever clicks for one opens it.)
                if clicked || brings.after.is_some() && roll(habit.opens) {
                    let had_it = |index: usize| had[index];
                    let day = Some(day);
                    let things = sweets::contents(own, brings.parcel, day, halved, &lately, had_it);
                    halved |= things.contains(&sweets::half_price());
                    things.iter().for_each(|index| had[*index] = true);
                    lately.extend(things);
                }
            }
        }
    }
    // The pet's valentine waits for them on the fifteenth.
    had[sweets::card()] = true;
    had.iter().filter(|had| **had).count()
}

#[test]
fn most_of_the_thirty_can_be_had_in_a_season_and_all_of_them_only_with_luck() {
    let season = |habit: Habit| {
        let mut had: Vec<usize> = (0..400).map(|year| collected(year, habit)).collect();
        had.sort_unstable();
        let mean = had.iter().sum::<usize>() as f64 / 400.0;
        let all = had.iter().filter(|had| **had == 30).count() as f64 / 400.0;
        (mean, had[40], had[360], all)
    };
    let busy = Habit {
        opens: 0.5,
        clicks: 0.2,
    };
    let keen = Habit {
        opens: 0.9,
        clicks: 0.6,
    };
    let (busy, keen) = (season(busy), season(keen));
    println!("busy {busy:?} keen {keen:?}");
    assert!((24.0..27.0).contains(&busy.0), "{busy:?}");
    assert!((27.0..29.0).contains(&keen.0), "{keen:?}");
    assert!(busy.3 < 0.02 && (0.02..0.2).contains(&keen.3), "{keen:?}");
}

#[test]
fn of_those_put_off_only_the_newest_waits_and_not_for_hours() {
    // Ten hours in front of a question that is open, by the clock.
    let mut world = Watched::new(true);
    world.asking = true;
    world.frame(0.0);
    let mut most = 0;
    while world.secs < 36_000.0 {
        let wait = world.wait().expect("they come by the clock");
        world.frame(wait.min(60.0));
        assert_eq!(world.there(), None);
        most = most.max(world.callers.due.len());
        let since = world.callers.due.first().and_then(|due| due.since);
        let waited = since.map_or(0.0, |since| {
            let now = world.at(world.secs);
            now.saturating_duration_since(since).as_secs_f64()
        });
        assert!(waited <= turns::WAITS, "{waited}");
    }
    assert_eq!(most, 1);
    // The question answered, there is one at the most in the next minutes for
    // having waited; the others come when they are due.
    let waiting = world.callers.due.len();
    let (from, mut came, mut due) = (world.secs, 0, 0);
    world.asking = false;
    let mut last = None;
    while world.secs < from + 600.0 {
        let wait = world.wait().expect("they come by the clock");
        let before = world.wall + world.secs;
        world.frame(wait);
        let after = world.wall + world.secs;
        due += Caller::ALL
            .iter()
            .filter(|who| who.next(SEED, 3, before).0 <= after)
            .count();
        came += usize::from(last.is_none() && world.there().is_some());
        last = world.there();
    }
    assert!(
        came <= waiting + due,
        "{came} came: {waiting} waited, {due} due"
    );
    // One put off for a few minutes is not lost: it is the newest that comes.
    let mut world = Watched::new(false);
    world.asking = true;
    world.callers.have_due(Caller::Balloon, 1);
    world.frame(1.0);
    world.callers.have_due(Caller::Bee, 1);
    for _ in 0..50 {
        world.frame(5.0);
    }
    world.asking = false;
    for _ in 0..4 {
        world.frame(0.02);
    }
    assert_eq!(world.there(), Some(Caller::Bee));
    assert!(world.callers.due.is_empty());
}
