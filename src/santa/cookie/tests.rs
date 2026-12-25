use super::super::same::span_of;
use super::super::{CROSSING, Load, SEED, Santa, gift, present::Look};
use super::*;
use std::time::{Duration, Instant};

/// Each flight of twenty thousand hours: what it goes by, what it lets go by
/// itself, and whether it is one of the Eve's or the Day's.
fn flights() -> Vec<((i64, usize), Option<Load>, bool)> {
    let mut santa = Santa::new(SEED, true);
    let mut all = Vec::new();
    for count in 0..20_000 {
        let hour = 1_793_491_200 + count * 3600;
        let span = span_of(hour);
        santa.set_span(span);
        let best = span.is_some_and(|span| span.best());
        for (which, _) in santa.flights(hour) {
            let load = santa.load_of(hour, which);
            // The same whenever it is asked, and never a present as well.
            assert_eq!(load, santa.load_of(hour, which));
            if let Some(Load::Cookie(_)) = load {
                assert_eq!(santa.drop_of(hour, which), None);
            }
            all.push((santa.flight_of(hour, which), load, best));
        }
    }
    all
}

#[test]
fn each_flight_has_a_present_or_a_cookie_as_often_as_there_are_of_each() {
    // Forty-three gifts and twenty-four cookies: a cookie on about five flights in
    // fourteen, on any day.
    let (gifts, cookies) = (gift::GIFTS.len() as f64, COOKIES.len() as f64);
    let share = cookies / (gifts + cookies);
    assert!((0.35..0.37).contains(&share), "{share}");
    for of_the_best in [false, true] {
        let (mut all, mut has, mut goes, mut baked, mut floats) = (0, 0, 0, 0, 0);
        for (flight, load, _) in (flights().into_iter()).filter(|(.., best)| *best == of_the_best) {
            all += 1;
            has += u32::from(instead(SEED, flight));
            goes += u32::from(load.is_some());
            if let Some(Load::Cookie(cookie)) = load {
                assert!(instead(SEED, flight));
                baked += 1;
                floats += u32::from(cookie.aim.floats);
            }
        }
        let part = |of: u32, all: u32| f64::from(of) / f64::from(all);
        // (Three Christmases: some seventeen hundred flights.)
        let off = if of_the_best { 0.035 } else { 0.01 };
        assert!((part(has, all) - share).abs() < off, "{has} of {all}");
        assert!((part(baked, goes) - share).abs() < off, "{baked} of {goes}");
        // One flight in two lets go what it has by itself, whichever that is, and
        // on the Eve and the Day every one.
        let lets = if of_the_best { 1.0 } else { 0.5 };
        assert!((part(goes, all) - lets).abs() < 0.01, "{goes} of {all}");
        // Two in three float, as presents do.
        assert!((0.62..=0.71).contains(&part(floats, baked)), "{floats}");
    }
}

#[test]
fn a_cookie_leaves_the_sleigh_when_the_flights_present_would() {
    for (flight, ..) in flights().into_iter().step_by(7) {
        let cookie = Drop::sure(SEED, flight);
        let present = present::Drop::sure(SEED, flight.0, flight.1);
        assert_eq!(cookie.along, present.along);
        // (Where it goes is its own.)
        assert_ne!(cookie.aim, present.aim);
    }
}

#[test]
fn a_flight_gives_its_cookie_once_by_itself_or_caught_and_no_present_with_it() {
    const WINDOW: (u32, u32) = (2600, 1600);
    let start = Instant::now();
    let at = |along: f32| start + CROSSING.mul_f32(along);
    let cookie = Drop {
        along: 0.6,
        ..Drop::sure(SEED, (0, 0))
    };
    let is_it = |leaving: &present::Leaving| {
        assert_eq!(
            (leaving.aim, leaving.baked),
            (cookie.aim, Some(cookie.seed))
        );
        assert_eq!(present::Kind::of(leaving.design), present::Kind::Cookie);
    };
    for caught in [false, true] {
        let mut santa = Santa::new(SEED, false);
        santa.fly(start, 1, None);
        santa.carry_cookie(cookie);
        assert!(santa.gives() && santa.carries());
        if caught {
            let leaving = santa.caught(at(0.5), WINDOW, 2.0).unwrap();
            is_it(&leaving);
            assert!(leaving.sure);
            santa.gave();
        } else {
            assert!(santa.lets_go(at(0.59), WINDOW, 2.0).is_none());
            let leaving = santa.lets_go(at(0.61), WINDOW, 2.0).unwrap();
            is_it(&leaving);
            assert_eq!((leaving.at, leaving.sure), (at(0.6), false));
            // Not taken, for want of a place, it can still be caught.
            assert!(santa.gives() && !santa.carries());
            is_it(&santa.caught(at(0.7), WINDOW, 2.0).unwrap());
            santa.gave();
        }
        // Then it has nothing more, of either kind.
        assert!(!santa.gives() && !santa.carries());
        assert!(santa.lets_go(at(0.75), WINDOW, 2.0).is_none());
        assert!(santa.caught(at(0.75), WINDOW, 2.0).is_none());
    }
    // A flight over before then lets none go.
    let mut santa = Santa::new(SEED, false);
    santa.fly(start, 1, None);
    santa.carry_cookie(cookie);
    santa.land();
    assert!(santa.lets_go(at(0.61), WINDOW, 2.0).is_none());
}

/// What is at a place in a picture.
fn at(rows: &[&str], x: i32, y: i32) -> Option<[u8; 3]> {
    let row = rows.get(usize::try_from(y).ok()?)?;
    let key = *row.as_bytes().get(usize::try_from(x).ok()?)?;
    gift::colour(char::from(key))
}

fn size(rows: &[&str]) -> (i32, i32) {
    (rows[0].len() as i32, rows.len() as i32)
}

#[test]
fn there_are_twenty_four_each_drawn_whole_with_its_outline_and_smaller_than_a_present() {
    assert_eq!(COOKIES.len(), 24);
    for (index, cookie) in COOKIES.iter().enumerate() {
        let (wide, high) = size(cookie.rows);
        assert!((14..=WIDEST as i32).contains(&wide), "{}", cookie.name);
        assert!((10..=TALLEST as i32).contains(&high), "{}", cookie.name);
        for row in cookie.rows {
            assert_eq!(row.len() as i32, wide, "{}: {row}", cookie.name);
            let known = |key: char| key == '.' || gift::colour(key).is_some();
            assert!(row.chars().all(known), "{}: {row}", cookie.name);
        }
        for (x, y) in (0..high).flat_map(|y| (0..wide).map(move |x| (x, y))) {
            let Some(rgb) = at(cookie.rows, x, y) else {
                continue;
            };
            let beside = [(1, 0), (-1, 0), (0, 1), (0, -1)];
            let mut beside = beside.iter();
            if beside.any(|(dx, dy)| at(cookie.rows, x + dx, y + dy).is_none()) {
                assert_eq!(rgb, gift::OUTLINE, "{} at {x},{y}", cookie.name);
            }
        }
        // No row or column at its edge is empty: it stands on its last row.
        let solid = |row: &str| row.chars().any(|key| key != '.');
        assert!(solid(cookie.rows[0]) && solid(cookie.rows[high as usize - 1]));
        assert!((0..high).any(|y| at(cookie.rows, 0, y).is_some()));
        assert!((0..high).any(|y| at(cookie.rows, wide - 1, y).is_some()));
        // It can be asked for by its name, and has letters for it on its tag.
        assert_eq!(named(cookie.name), Some(index));
        assert_eq!(named(&step_name(index)), Some(index));
        assert_eq!(named(&(index + 1).to_string()), Some(index));
        let (tag, _) = gift::opening::name_tag_size(cookie.name);
        assert!(tag <= 51, "{}: {tag}", cookie.name);
        assert!(
            cookie
                .name
                .chars()
                .all(|c| c == '-' || c == ' ' || c.is_ascii_alphabetic())
        );
    }
    assert_eq!(
        (named("0"), named("25"), named("toast")),
        (None, None, None)
    );
}

#[test]
fn no_two_cookies_look_alike() {
    // How different two pictures are, the middles of both in one place: of all
    // the pixels either has, those that only one has or that are of plainly
    // different colours.
    let apart = |a: &Cookie, b: &Cookie| {
        let ((aw, ah), (bw, bh)) = (size(a.rows), size(b.rows));
        let (mut all, mut other) = (0, 0);
        for (x, y) in (-12..=12).flat_map(|y| (-12..=12).map(move |x| (x, y))) {
            let one = at(a.rows, x + aw / 2, y + ah / 2);
            let two = at(b.rows, x + bw / 2, y + bh / 2);
            all += i32::from(one.is_some() || two.is_some());
            other += i32::from(match (one, two) {
                (Some(one), Some(two)) => {
                    let off = (0..3).map(|part| one[part].abs_diff(two[part]));
                    off.max().unwrap_or(0) > 60
                }
                (None, None) => false,
                _ => true,
            });
        }
        f64::from(other) / f64::from(all)
    };
    for (index, a) in COOKIES.iter().enumerate() {
        for b in &COOKIES[..index] {
            let apart = apart(a, b);
            assert!(apart > 0.3, "{} and {}: {apart:.2}", a.name, b.name);
        }
    }
}

#[test]
fn every_cookie_keeps_its_number_and_its_place_and_new_ones_go_at_the_end() {
    // The settings file says by these what has been had: see the same of the
    // gifts. This list only ever grows.
    const KEPT: [&str; 24] = [
        "gingerbread man",
        "gingerbread house",
        "iced star",
        "Christmas tree",
        "candy cane",
        "snowflake",
        "bell",
        "stocking",
        "mitten",
        "reindeer",
        "snowman",
        "holly leaf",
        "Linzer star",
        "jam thumbprint",
        "chocolate crinkle",
        "peppermint pinwheel",
        "chocolate chip cookie",
        "stained glass",
        "shortbread finger",
        "cinnamon star",
        "spritz wreath",
        "Santa hat",
        "bauble",
        "checkerboard",
    ];
    assert!(COOKIES.len() >= KEPT.len());
    for (index, name) in KEPT.iter().enumerate() {
        let cookie = &COOKIES[index];
        assert_eq!(
            (usize::from(cookie.number), cookie.name),
            (index + 1, *name)
        );
    }
    for (index, cookie) in COOKIES.iter().enumerate() {
        let mut before = COOKIES[..index].iter();
        assert!(before.all(|other| other.number != cookie.number && other.name != cookie.name));
    }
}

#[test]
fn one_let_go_lately_does_not_come_again_and_one_not_had_comes_rather_more_often() {
    let mut lately: Vec<usize> = Vec::new();
    for seed in 0..600u64 {
        let next = pick(seed, &lately, |index| index % 2 == 0);
        let shut = &lately[lately.len().saturating_sub(NOT_AGAIN)..];
        assert!(!shut.contains(&next), "{seed}");
        lately.push(next);
    }
    assert_eq!(pick(77, &[], |_| false), pick(77, &[], |_| false));
    // With half of them had, each of the others comes about three times as
    // often; with all of them had or none, each as often as another.
    let draws = 48_000u64;
    let count = |had: &dyn Fn(usize) -> bool| {
        let mut counts = vec![0f64; COOKIES.len()];
        for seed in 0..draws {
            counts[pick(seed.wrapping_mul(0x9e37_79b9), &[], had)] += 1.0;
        }
        counts
    };
    let half = count(&|index| index < 12);
    let (had, new) = half.split_at(12);
    let ratio = new.iter().sum::<f64>() / had.iter().sum::<f64>();
    assert!((2.8..=3.2).contains(&ratio), "{ratio}");
    for all in [count(&|_| true), count(&|_| false)] {
        let even = draws as f64 / COOKIES.len() as f64;
        assert!(
            all.iter().all(|one| (one / even - 1.0).abs() < 0.15),
            "{all:?}"
        );
    }
}

#[test]
fn the_pet_has_a_line_for_each_now_and_then_and_the_dog_leaves_chocolate_alone() {
    // (Of the pet's own lines, which may have up to 44 letters, the most that
    // fit its bubble in any window.)
    let longest = 30;
    let mut lines = Vec::new();
    for (index, cookie) in COOKIES.iter().enumerate() {
        for dog in [false, true] {
            let said: Vec<&str> = (0..500)
                .filter_map(|seed| remark(index, seed, dog))
                .collect();
            let share = said.len() as f64 / 500.0;
            if dog && cookie.chocolate {
                assert_eq!(share, 1.0, "{}", cookie.name);
            } else {
                assert!((0.3..=0.5).contains(&share), "{}: {share}", cookie.name);
            }
            let line = said[0];
            assert!(said.iter().all(|said| *said == line));
            assert!(line.chars().count() <= longest, "{line}");
            assert!(!lines.contains(&line), "{line} twice");
            lines.push(line);
        }
    }
    let of = |name: &str| COOKIES[named(name).unwrap()].chocolate;
    let chocolate = COOKIES.iter().filter(|cookie| cookie.chocolate).count();
    assert_eq!(chocolate, 3);
    assert!(of("chocolate crinkle") && of("chocolate chip cookie") && of("checkerboard"));
}

/// How it is drawn as it lies there: with a glow, a warm and fainter one.
#[test]
fn a_cookie_stands_in_the_middle_of_a_presents_room_with_a_fainter_warm_glow() {
    let lies = |design: usize| Look {
        x: 0.0,
        y: 0.0,
        pixel: 4,
        grown: 1.0,
        design,
        shown: present::Shown::Whole,
        opacity: 1.0,
        over: false,
        of: 1,
        home: present::Home::Air(0, 0),
        pose: present::Pose {
            floats: true,
            ..present::Pose::STILL
        },
        shadow: None,
    };
    let strongest = |rgba: &[u8]| {
        let glow = rgba.as_chunks::<4>().0.iter().filter(|px| px[3] < 255);
        glow.map(|px| px[0].max(px[1]).max(px[2])).max().unwrap()
    };
    let present = strongest(&lies(0).picture());
    for (index, cookie) in COOKIES.iter().enumerate() {
        let look = lies(present::of_cookie(index));
        assert_eq!(present::cookie_of(look.design), Some(index));
        let rgba = look.picture();
        let glow = strongest(&rgba);
        assert!(
            glow > 15 && glow < present,
            "{}: {glow} {present}",
            cookie.name
        );
        for px in rgba.as_chunks::<4>().0.iter().filter(|px| px[3] < 255) {
            assert!(px[0] >= px[1] && px[1] >= px[2], "{}: {px:?}", cookie.name);
        }
        // Its own pixels, each where it is, in the middle and on the foot.
        let (x0, y0) = present::cookie_inset(index);
        let (wide, high) = size(cookie.rows);
        for (x, y) in (0..high).flat_map(|y| (0..wide).map(move |x| (x, y))) {
            if let Some([r, g, b]) = at(cookie.rows, x, y) {
                let place = (y0 + y as usize) * present::WIDTH + x0 + x as usize;
                assert_eq!(rgba[place * 4..][..4], [r, g, b, 0xff], "{}", cookie.name);
            }
        }
        assert_eq!(y0 + high as usize, present::HEIGHT);
        let bounds = look.bounds();
        let across = (bounds.to.0 - bounds.from.0) / 4.0;
        assert_eq!(across as i32, wide);
        let off = (bounds.from.0 + bounds.to.0) / 8.0 - present::WIDTH as f32 / 2.0;
        assert!(off.abs() <= 0.5, "{}: {off}", cookie.name);
    }
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// Where there is anything in a picture of one being eaten, but the crumbs: in
/// the place the cookie had, or a pixel to the side.
fn left(plan: &eating::Plan, frame: &gift::opening::Frame) -> usize {
    let (x0, y0) = present::cookie_inset(plan.cookie);
    let (x0, y0) = (
        eating::COOKIE_AT.0 as usize + x0,
        eating::COOKIE_AT.1 as usize + y0,
    );
    let (wide, high) = size(COOKIES[plan.cookie].rows);
    let within = |x: usize, y: usize| {
        (x0 - 1..x0 + wide as usize + 1).contains(&x) && (y0..y0 + high as usize).contains(&y)
    };
    let all = frame.rgba.as_chunks::<4>().0.iter().enumerate();
    all.filter(|(at, px)| px[3] != 0 && within(at % eating::WIDTH, at / eating::WIDTH))
        .count()
}

#[test]
fn it_takes_three_bites_a_third_of_a_second_or_so_apart_and_then_its_name_comes_up() {
    for (cookie, own) in COOKIES.iter().enumerate() {
        for seed in 0..6 {
            let plan = eating::Plan::new(seed, cookie);
            let name = own.name;
            let whole = own.rows.concat().replace('.', "").len();
            // Just before each bite, when the crumbs of the last are few:
            // what is left of it is a good deal less each time, and nothing
            // after the third.
            let shows = |t: u64| left(&plan, &eating::frame(&plan, ms(t)).unwrap());
            let (one, two) = (shows(350), shows(710));
            assert!(
                one * 100 < whole * 85 && one * 100 > whole * 50,
                "{name}: {one}"
            );
            assert!(
                two * 100 < one * 80 && two * 100 > whole * 15,
                "{name}: {two}"
            );
            assert_eq!(shows(1500), 0, "{name}");
            // The moments at which it changes are three, a third of a second
            // or so apart.
            let mut bites = vec![0];
            for t in 1..1400 {
                if eating::part(ms(t)) != eating::part(ms(t - 1)) {
                    bites.push(t);
                }
            }
            assert_eq!(bites.len(), 3, "{bites:?}");
            assert!(
                bites
                    .windows(2)
                    .all(|two| (300..=400).contains(&(two[1] - two[0])))
            );
            // The name comes up once all of it is gone, and it is all over in
            // some four seconds, before a present would have opened.
            let tag = |t: u64| eating::frame(&plan, ms(t)).and_then(|frame| frame.tag);
            assert!(tag(bites[2]).is_none() && tag(1000).is_some() && tag(3900).is_some());
            assert_eq!(tag(2000), Some(0.0));
        }
    }
    assert!(eating::EATEN < gift::opening::OPENING);
    assert!((ms(3500)..=ms(4300)).contains(&eating::EATEN));
    let plan = eating::Plan::new(1, 1);
    assert!(eating::frame(&plan, eating::EATEN).is_none());
    assert_eq!(eating::wants(eating::EATEN), gift::opening::Wants::Nothing);
}

#[test]
fn a_bite_leaves_the_marks_of_teeth_and_one_piece_with_its_outline() {
    use gift::OUTLINE;
    for (cookie, own) in COOKIES.iter().enumerate() {
        for seed in 0..6 {
            let plan = eating::Plan::new(seed, cookie);
            let name = own.name;
            for bites in 1..=2 {
                let pixels = plan.left_after(bites);
                let has = |x: i32, y: i32| pixels.iter().find(|(at, _)| *at == (x, y));
                // Whatever is at its edge is outline, there too.
                for ((x, y), rgb) in &pixels {
                    let beside = [(1, 0), (-1, 0), (0, 1), (0, -1)];
                    if beside.iter().any(|(dx, dy)| has(x + dx, y + dy).is_none()) {
                        assert_eq!(*rgb, OUTLINE, "{name} {bites}: {x},{y}");
                    }
                }
                // It is all one piece: nothing hangs in the air by itself.
                let mut piece = vec![pixels[0].0];
                let mut next = 0;
                while let Some((x, y)) = piece.get(next).copied() {
                    next += 1;
                    for (dx, dy) in (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (dx, dy))) {
                        let at = (x + dx, y + dy);
                        if has(at.0, at.1).is_some() && !piece.contains(&at) {
                            piece.push(at);
                        }
                    }
                }
                assert_eq!(piece.len(), pixels.len(), "{name} {bites}");
            }
        }
        // Its edge is no smooth curve: each tooth has gone in a little further
        // than what is between two. (Of a smooth bite nothing that it took off
        // was further from the mouth than anything it left.)
        let marks = (0..6).map(|seed| eating::Plan::new(seed, cookie).marks());
        let marks = marks.fold(0.0, f64::max);
        assert!(marks > 0.05, "{}: {marks}", own.name);
    }
}

#[test]
fn a_few_crumbs_fall_with_each_bite_and_are_gone() {
    for cookie in 0..COOKIES.len() {
        let plan = eating::Plan::new(3, cookie);
        for (nth, bite) in [0, 360, 720].into_iter().enumerate() {
            // (Those of this bite, and not of the one before it.)
            let crumbs = |after: u64| -> Vec<(usize, i32)> {
                let all = plan.crumbs(bite + after).into_iter();
                all.filter(|(of, _)| of / 7 == nth).collect()
            };
            let first = crumbs(0);
            assert!((4..=9).contains(&first.len()), "{first:?}");
            // They go up a little, if at all, and then down, all of them.
            let (then, later) = (crumbs(120), crumbs(380));
            let lowest = |all: &[(usize, i32)]| all.iter().map(|(_, y)| *y).max().unwrap();
            assert!(lowest(&later) > lowest(&first) + 4, "{first:?} {later:?}");
            for (nth, y) in &later {
                let before = then.iter().find(|(other, _)| other == nth).unwrap().1;
                assert!(*y >= before, "{cookie} {bite}");
                // And none leaves the picture.
                assert!(*y < eating::HEIGHT as i32);
            }
            assert!(crumbs(700).is_empty());
        }
    }
}

#[test]
fn it_asks_for_frames_only_while_something_moves() {
    use gift::opening::Wants;
    let mut wakes = 0;
    let mut t = 0;
    while let Some(moment) = eating::moment(ms(t)) {
        wakes += 1;
        let next = match eating::wants(ms(t)) {
            Wants::Frames => t + 16,
            Wants::At(at) => at.as_millis() as u64,
            Wants::Nothing => break,
        };
        // Whatever is passed over looks the same all the while.
        if next > t + 16 {
            assert!((t..next).all(|at| eating::moment(ms(at)) == Some(moment)));
        }
        t = next;
    }
    // Of four seconds, a second and three quarters or so at sixty a second; a
    // present's opening has frames all through its first three.
    assert!((80..=115).contains(&wakes), "{wakes}");
    // The picture itself is drawn at half that.
    let moments: Vec<Option<u64>> = (0..4000).map(|t| eating::moment(ms(t))).collect();
    let changes = moments.windows(2).filter(|two| two[0] != two[1]).count();
    assert!(changes < 50, "{changes}");
}

#[test]
fn eaten_in_mid_air_its_shadow_grows_less_with_each_bite_and_goes_with_the_last() {
    let was = gift::opening::Shade {
        middle: 0.0,
        top: 5.0,
        wide: 18.0,
        strong: 0.95,
    };
    assert_eq!(eating::shadow(was, ms(0)), was);
    let mut before = was;
    for t in (0..eating::EATEN.as_millis() as u64).step_by(16) {
        let is = eating::shadow(was, ms(t));
        assert_eq!((is.middle, is.top), (was.middle, was.top));
        assert!(
            is.strong <= before.strong && is.wide <= before.wide,
            "{t}: {is:?}"
        );
        assert!(before.strong - is.strong < 0.2, "{t}: {before:?} {is:?}");
        before = is;
    }
    assert!(eating::shadow(was, ms(700)).strong < 0.6);
    assert!(eating::shadow(was, ms(900)).strong < 0.01);
}

/// For looking at them: with HEXCODE_COOKIE_PICTURES set to a folder, a sheet of
/// them all, enlarged and at the size they are drawn on dark and on light, and one
/// of each being eaten.
#[test]
fn the_cookies_can_be_looked_at() {
    use gift::opening::pictures::Image;
    const DARK: [u8; 3] = [0x16, 0x18, 0x1e];
    const LIGHT: [u8; 3] = [0xfa, 0xfa, 0xfa];
    let mut sheet = Image::new(6 * 220, 4 * 214 + 4 * 60, [11, 12, 15]);
    sheet.fill((0, 4 * 214), (6 * 220, 120), DARK);
    sheet.fill((0, 4 * 214 + 120), (6 * 220, 120), LIGHT);
    let mut eaten = Image::new(9 * 120, 24 * 100, [11, 12, 15]);
    for (index, cookie) in COOKIES.iter().enumerate() {
        let (wide, high) = size(cookie.rows);
        let rgba: Vec<u8> = (0..high)
            .flat_map(|y| (0..wide).map(move |x| (x, y)))
            .flat_map(|(x, y)| at(cookie.rows, x, y).map_or([0; 4], |[r, g, b]| [r, g, b, 255]))
            .collect();
        let (wide, high) = (i64::from(wide), i64::from(high));
        let (column, row) = (index as i64 % 6, index as i64 / 6);
        let place = (
            column * 220 + 110 - wide * 9 / 2,
            row * 214 + 188 - high * 9,
        );
        sheet.blit(&rgba, wide as usize, place, 9);
        let name = (column * 220 + 110, row * 214 + 196);
        sheet.text(cookie.name, name, 2, [0xc8, 0xcc, 0xd4]);
        for shade in 0..2 {
            let (column, row) = (index as i64 % 12, index as i64 / 12);
            let y = 4 * 214 + 120 * shade + 60 * row + 50 - high * 2;
            sheet.blit(&rgba, wide as usize, (column * 110 + 55 - wide, y), 2);
        }
        let plan = eating::Plan::new(index as u64, index);
        for (nth, t) in [0, 60, 200, 360, 480, 700, 760, 900, 1100]
            .iter()
            .enumerate()
        {
            let frame = eating::frame(&plan, ms(*t)).unwrap();
            let place = (nth as i64 * 120, index as i64 * 100 - 14);
            eaten.blit(&frame.rgba, eating::WIDTH, place, 2);
        }
    }
    let Some(folder) = std::env::var_os("HEXCODE_COOKIE_PICTURES") else {
        return;
    };
    let folder = std::path::PathBuf::from(folder);
    sheet.ppm(&folder.join("cookies.ppm"));
    eaten.ppm(&folder.join("eaten.ppm"));
}
