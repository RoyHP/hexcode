use super::super::presents::ITS_OWN;
use super::super::presents::tests::{Wintry, asks};
use super::*;
use crate::config::achievements::{Achievements, Group};

/// The year whose collection is being filled.
fn this_year() -> u64 {
    achievements::year_of(crate::season::Season::Winter, achievements::now())
}
use crate::santa::{
    cookie::{COOKIES, eating},
    gift::{self, GIFTS, opening},
    present::Kind,
};

const VIEW: Vec2 = Vec2::new(2600.0, 1600.0);
const SCALE: f32 = 2.0;
/// How large the gifts' card is there, near enough.
const SIZE: Vec2 = Vec2::new(752.0, 188.0);

/// Numbers from 0 to 1, the same each run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }

    fn at(&mut self, from: Vec2, to: Vec2) -> Vec2 {
        (from + (to - from) * Vec2::new(self.roll(), self.roll())).round()
    }
}

fn meet(a: &Stretch, b: &Stretch) -> bool {
    a.0.cmplt(b.1).all() && b.0.cmplt(a.1).all()
}

/// A gift opened at `at`, whose name comes up as a gift's does.
fn gift_filler(of: u64, within: usize, at: Instant) -> Filler {
    Filler::new(of, (Group::Gifts, within), false, opening::NAMED_AT).since_then(at, None)
}

/// The same place in the window with the edges a card keeps from it.
fn view() -> Stretch {
    (Vec2::new(16.0, 72.0), VIEW - 16.0)
}

#[test]
fn a_gift_sets_out_soon_after_its_name_lands_within_four_seconds_and_stays() {
    let one = gift_filler(1, 3, Instant::now());
    assert_eq!(one.step(ms(0)), Step::Waits);
    assert_eq!(one.step(opening::NAMED_AT + ms(UP)), Step::Waits);
    // (The card is up a little before anything flies.)
    let up = opening::NAMED_AT + ms(UP);
    assert_eq!(up, ms(2600));
    assert!(one.sets_out >= up + ms(COMES));
    let mut before = -1.0;
    for t in (0..12_000).step_by(20) {
        let since = ms(t);
        let landed = one.sets_out + ms(FLIES);
        match one.step(since) {
            Step::Waits => assert!(since < one.sets_out),
            Step::Flies(part) => {
                assert!(since >= one.sets_out && since < landed);
                assert!(part > before && (0.0..1.0).contains(&part));
                before = part;
            }
            Step::Lands(down) => assert_eq!(since, landed + ms(down)),
            Step::There => assert!(since >= landed + ms(LANDS)),
        }
    }
    assert!(before > 0.9);
    assert!(one.sets_out + ms(FLIES) <= ms(4000));
    // Clicked away before its copy sets out, it is there at once; after that,
    // it goes on.
    let mut away = gift_filler(1, 3, Instant::now());
    away.follows(Some(ms(2000)), true);
    assert_eq!(away.step(ms(2000)), Step::There);
    away.follows(Some(ms(3200)), true);
    assert!(matches!(away.step(ms(3300)), Step::Flies(_)));
}

#[test]
fn opened_close_together_each_lands_in_its_turn_while_the_gifts_are_there() {
    let now = Instant::now();
    let mut all: Vec<Filler> = (0..5u64)
        .map(|nth| gift_filler(nth, nth as usize, now + ms(120 * nth)))
        .collect();
    // (A cookie among them has turns of its own group's.)
    let cookie = Filler::new(9, (Group::Cookies, 2), true, eating::NAMED_AT);
    all.insert(2, cookie.since_then(now, None));
    in_turn(&mut all, Group::Gifts);
    in_turn(&mut all, Group::Cookies);
    let of = |kept: Group| {
        let own = all.iter().filter(move |one| one.kept == kept);
        own.collect::<Vec<_>>()
    };
    let gifts = of(Group::Gifts);
    assert_eq!(gifts[0].sets_out, opening::NAMED_AT + ms(SETS_OUT));
    for two in gifts.windows(2) {
        // One is wholly down before the next is.
        let apart = two[1].out_at() - two[0].out_at();
        assert!(
            apart >= ms(TURN) && apart >= ms(FLIES + SQUASH),
            "{apart:?}"
        );
    }
    // The last of as many as there may be is there to be looked at for a good
    // while before its gift goes.
    let last = gifts[4];
    assert!(last.sets_out + ms(FLIES + LANDS + 1000) < opening::SHOWN);
    let cookie = of(Group::Cookies)[0];
    assert_eq!(cookie.sets_out, eating::NAMED_AT + ms(SETS_OUT));
    // One that was clicked away before its copy set out holds no turn.
    let mut two = vec![gift_filler(1, 1, now), gift_filler(2, 2, now)];
    two[0].follows(Some(ms(1800)), true);
    in_turn(&mut two, Group::Gifts);
    assert_eq!(two[1].sets_out, opening::NAMED_AT + ms(SETS_OUT));
}

#[test]
fn a_cookies_card_has_a_time_of_its_own_after_the_cookie_is_gone() {
    let one = Filler::new(1, (Group::Cookies, 4), true, eating::NAMED_AT);
    let landed = one.sets_out + ms(FLIES);
    assert!(landed < eating::EATEN);
    assert_eq!(one.looked_at() - landed, ms(3000));
    assert!(one.looked_at() > eating::EATEN);
}

#[test]
fn a_card_is_near_its_gift_in_sight_and_over_nothing_it_is_not_to_be_over() {
    let mut dice = Dice(1224);
    let (mut there, mut empty, mut over_words) = (0, 0, 0);
    for round in 0..400 {
        let corner = dice.at(Vec2::new(40.0, 90.0), VIEW - 260.0);
        let gift = (corner, corner + Vec2::new(200.0, 190.0));
        let never: Vec<Stretch> = (0..12)
            .map(|_| {
                let from = dice.at(Vec2::ZERO, VIEW);
                (
                    from,
                    from + dice.at(Vec2::splat(30.0), Vec2::new(500.0, 120.0)),
                )
            })
            .collect();
        // Rows of words, of one length or another, or none at all.
        let written = round % 3;
        let words: Vec<Stretch> = (0..40 * written.min(1))
            .map(|row| {
                let long = if written == 2 { 1.0 } else { dice.roll() };
                let from = Vec2::new(430.0, 130.0 + 34.0 * row as f32);
                (from, from + Vec2::new(20.0 + 2080.0 * long, 34.0))
            })
            .collect();
        let Some(at) = placed(SIZE, gift, view(), &never, &words, SCALE) else {
            continue;
        };
        there += 1;
        assert_eq!(at.fract(), Vec2::ZERO);
        let card = (at, at + SIZE);
        assert!(at.cmpge(view().0).all() && card.1.cmple(view().1).all());
        // Off all of it, and by as much as it is to keep.
        let kept = (at - APART * SCALE + 0.5, card.1 + APART * SCALE - 0.5);
        assert!(!never.iter().chain([&gift]).any(|other| meet(&kept, other)));
        let gap = (gift.0 - card.1).max(at - gift.1).max(Vec2::ZERO).length();
        assert!(gap <= NEAR * SCALE, "{gap}");
        let over = words.iter().any(|words| meet(&kept, words));
        over_words += usize::from(over);
        empty += usize::from(!over && written > 0);
        // It is over words only where there is no place without, near.
        if over {
            for x in (0..95).map(|step| view().0.x + 20.0 * step as f32) {
                for y in (0..66).map(|step| view().0.y + 20.0 * step as f32) {
                    let own = (Vec2::new(x, y), Vec2::new(x, y) + SIZE);
                    let gap = (gift.0 - own.1).max(own.0 - gift.1).max(Vec2::ZERO);
                    let kept = (own.0 - APART * SCALE, own.1 + APART * SCALE);
                    let clear = own.1.cmple(view().1).all()
                        && gap.length() <= NEAR * SCALE
                        && !(never.iter().chain(&words).chain([&gift]))
                            .any(|other| meet(&kept, other));
                    assert!(!clear, "{round}: {own:?} is empty, and not {card:?}");
                }
            }
        }
    }
    assert!(
        there > 250 && empty > 15 && over_words > 40,
        "{there} {empty} {over_words}"
    );
}

#[test]
fn where_there_is_no_place_near_there_is_none() {
    let gift = (Vec2::new(1200.0, 700.0), Vec2::new(1400.0, 900.0));
    let place = |never: &[Stretch], view| placed(SIZE, gift, view, never, &[], SCALE);
    // With nothing about it, it is right by the gift.
    let at = place(&[], view()).unwrap();
    let gap = (gift.0 - at - SIZE)
        .max(at - gift.1)
        .max(Vec2::ZERO)
        .length();
    assert_eq!(gap, APART * SCALE);
    // A question that fills the window, or a window too small for it.
    let all = (Vec2::ZERO, VIEW);
    assert_eq!(place(&[all], view()), None);
    let small = (Vec2::ZERO, Vec2::new(740.0, 1600.0));
    assert_eq!(place(&[], small), None);
    // Room only far from it is none.
    let near = (gift.0 - 700.0, gift.1 + 700.0);
    let far = (Vec2::new(0.0, 0.0), Vec2::new(6000.0, 4000.0));
    assert_eq!(place(&[near], far), None);
    // Among things on every side but one, it is there.
    let but_above = [
        (Vec2::new(0.0, 690.0), Vec2::new(1190.0, 1600.0)),
        (Vec2::new(1410.0, 690.0), Vec2::new(2600.0, 1600.0)),
        (Vec2::new(0.0, 910.0), Vec2::new(2600.0, 1600.0)),
    ];
    assert!(place(&but_above, view()).unwrap().y + SIZE.y <= gift.0.y);
}

#[test]
fn a_copy_goes_in_an_arc_growing_small_and_lands_with_a_squash_the_count_with_a_hop() {
    let (from, to) = (Vec2::new(900.0, 800.0), Vec2::new(300.0, 640.0));
    assert_eq!(arc(from, to, 0.0, SCALE), from);
    assert!(arc(from, to, 1.0, SCALE).distance(to) < 0.01);
    let highest = (0..=50).map(|step| arc(from, to, step as f32 / 50.0, SCALE).y);
    assert!(highest.fold(f32::MAX, f32::min) < 600.0);
    for step in 1..=50 {
        let (before, now) = (eased((step - 1) as f32 / 50.0), eased(step as f32 / 50.0));
        assert!(now > before);
    }
    assert_eq!(squashed(0), Vec2::ONE);
    assert!(squashed(SQUASH).distance(Vec2::ONE) < 0.001);
    let pressed = squashed(SQUASH / 2);
    assert!(pressed.x > 1.2 && pressed.y < 0.75);
    assert_eq!((hop(0), hop(400)), (0.0, 0.0));
    assert!((3.0..=5.0).contains(&hop(150)));
}

#[test]
fn a_glint_crosses_what_it_is_over_once_and_leaves_nothing() {
    let (size, lit) = ((80, 84), (20, 28, 40, 28));
    let shown = |part: f32| glinting(size, lit, 2, part, (0.75, 8));
    let lights = |rgba: &[u8]| -> Vec<(i64, i64)> {
        let all = rgba.as_chunks::<4>().0.iter().enumerate();
        let lit = all.filter(|(_, px)| px[3] > 90);
        lit.map(|(at, _)| (at as i64 % 80, at as i64 / 80))
            .collect()
    };
    // Every pixel of the place is lit by it at one time or another.
    let mut seen = vec![false; 80 * 84];
    for step in 0..=40 {
        for (x, y) in lights(&shown(step as f32 / 40.0)) {
            seen[(y * 80 + x) as usize] = true;
        }
    }
    for (x, y) in (28..56).flat_map(|y| (20..60).map(move |x| (x, y))) {
        assert!(seen[(y * 80 + x) as usize], "{x},{y}");
    }
    // There are sparkles outside of it on the way, and nothing at the end.
    let outside = |(x, y): &(i64, i64)| !((20..60).contains(x) && (28..56).contains(y));
    assert!(lights(&shown(0.5)).iter().any(outside));
    assert!(shown(1.0).iter().all(|part| *part == 0));
    // (No colour is stronger than what it covers, as every picture here is.)
    for px in shown(0.4).as_chunks::<4>().0 {
        assert!(px[..3].iter().all(|part| *part <= px[3]));
    }
}

/// A window with a record of those had, and one that is to come out next.
fn window(had: impl Iterator<Item = (Group, usize)>) -> Option<Wintry> {
    let mut t = Wintry::new()?;
    t.w.options.config.achievements = records(had);
    Some(t)
}

fn records(had: impl Iterator<Item = (Group, usize)>) -> Achievements {
    let mut all = Achievements::default();
    for (group, within) in had {
        let number = match group {
            Group::Gifts => GIFTS[within].number,
            Group::Cookies => COOKIES[within].number,
            Group::Valentines => unreachable!("they have no card"),
        };
        all.had(group, u64::from(number), achievements::now());
    }
    all
}

fn gifts_but(missing: &'static str) -> impl Iterator<Item = (Group, usize)> {
    let missing = gift::named(missing).unwrap();
    let all = (0..GIFTS.len()).filter(move |index| *index != missing);
    all.map(|index| (Group::Gifts, index))
}

impl Wintry {
    /// A present there with that gift in it, opened and kept so far in.
    fn opened(&mut self, gift: &str, place: &str, held: u64) {
        let gift = format!("gift:{gift}");
        self.w.present_command(Kind::Present, &gift).unwrap();
        self.present(place);
        let open = format!("open:{held}");
        self.w.present_command(Kind::Present, &open).unwrap();
        self.frame();
        // (The words are drawn once it is known what they are.)
        self.frame();
    }

    /// Nothing opened or lying there any more, and that had.
    fn afresh(&mut self, had: Achievements) {
        for kind in [Kind::Present, Kind::Cookie] {
            self.w.present_command(kind, "off").unwrap();
        }
        // (One kept for a picture is there until the winter things go.)
        for snow in [false, true] {
            self.w.options.config.snow = snow;
            self.frame();
        }
        assert_eq!(self.w.describe_unwrapping(), "opened: none");
        self.w.options.config.achievements = had;
    }

    fn cards(&self) -> &[Card] {
        &self.w.gift.unwrapping.cards
    }

    /// What a card says: how many have been had, and of how many.
    fn count(&self) -> (usize, usize) {
        let (_, had, all) = self.cards()[0].shelf.as_ref().unwrap().heading();
        (had, all)
    }

    /// Frames until something is so.
    fn until(&mut self, so: impl Fn(&Wintry) -> bool) {
        let began = Instant::now();
        while !so(self) {
            assert!(
                began.elapsed() < Duration::from_secs(60),
                "{}",
                self.w.describe_cards()
            );
            thread::sleep(ms(4));
            self.frame();
        }
    }

    fn goes_by(&mut self, long: u64) {
        self.w.unwrapping_goes_by(ms(long));
        self.frame();
    }
}

#[test]
fn a_gift_not_had_before_is_filled_in_on_a_card_and_one_had_has_none() {
    let had = [(Group::Gifts, 0), (Group::Gifts, 4), (Group::Cookies, 2)];
    let Some(mut t) = window(had.into_iter()) else {
        return;
    };
    let kite = gift::named("kite").unwrap();
    let mut seen = Vec::new();
    for held in [0, 2300, 2550, 2750, 3200, 3650, 3900, 4600, 9000] {
        // (New each time: the record is put back as it was.)
        t.afresh(records(had.into_iter()));
        t.opened("kite", "rest:air:400,300:1", held);
        let card = t.cards().first();
        assert_eq!(card.is_some(), held >= 2600, "{held}");
        let Some(card) = card else { continue };
        let shelf = card.shelf.as_ref().unwrap();
        // All of the gifts and nothing else, with those had among them.
        assert_eq!(shelf.had.len(), GIFTS.len());
        assert!(shelf.had[0] && shelf.had[4] && !shelf.had[2]);
        let on = (
            shelf.had[kite],
            shelf.lit,
            card.copied.is_some(),
            t.count().0,
        );
        let is = match held {
            2750 => (false, Some((kite, Lit::Missing)), false, 2),
            3200 => (false, Some((kite, Lit::Missing)), true, 2),
            3650 => (true, Some((kite, Lit::Empty)), true, 3),
            3900 => (true, Some((kite, Lit::Filled)), false, 3),
            _ => (true, None, false, 3),
        };
        assert_eq!(on, is, "{held}");
        assert_eq!(
            card.glints.is_some(),
            [3650, 3900].contains(&held),
            "{held}"
        );
        assert!(!card.all_glint);
        let title = format!("Christmas gifts {}", this_year());
        assert_eq!(card.words.as_ref().unwrap().said.0, title);
        // The gift itself is where it was, with its name.
        assert_eq!(t.w.gifts_rest().len(), 1);
        seen.push(held);
    }
    assert_eq!(seen.len(), 6);
    // Had before, by what the record says as it is clicked: none.
    for held in [2750, 4600] {
        t.afresh(records(had.into_iter().chain([(Group::Gifts, kite)])));
        t.opened("kite", "rest:air:400,300:1", held);
        assert_eq!(t.w.gift_is_new(), Some(false));
        assert!(t.cards().is_empty() && !t.w.filling_in(), "{held}");
        assert_eq!(t.w.describe_cards(), "collected: no card");
    }
}

#[test]
fn with_the_last_there_is_all_of_them_glint() {
    let Some(mut t) = window(gifts_but("bone")) else {
        return;
    };
    for (held, glint) in [
        (3300, false),
        (3700, false),
        (3850, true),
        (4700, true),
        (5400, false),
    ] {
        t.afresh(records(gifts_but("bone")));
        t.opened("bone", "rest:air:400,300:1", held);
        assert_eq!(t.cards()[0].all_glint, glint, "{held}");
        let had = GIFTS.len() - usize::from(held < 3600);
        assert_eq!(t.count(), (had, GIFTS.len()));
    }
    // And of the cookies the twenty-fourth.
    let but_one = (0..COOKIES.len() - 1).map(|index| (Group::Cookies, index));
    t.afresh(records(but_one));
    t.cookie("rest:air:400,300:24");
    t.w.present_command(Kind::Cookie, "eat:2700").unwrap();
    t.frame();
    t.frame();
    assert!(t.cards()[0].all_glint);
    assert_eq!(t.count(), (24, 24));
}

#[test]
fn it_stays_as_long_as_the_gift_and_goes_at_once_when_that_is_clicked_away() {
    let Some(mut t) = window([].into_iter()) else {
        return;
    };
    let open = |t: &mut Wintry, gift: &str| {
        let gift = format!("gift:{gift}");
        t.w.present_command(Kind::Present, &gift).unwrap();
        t.present("rest:air:400,300:1");
        t.stood(ITS_OWN);
        t.click();
        t.frame();
    };
    // (No test here goes by how long a frame takes: it is moved on to a moment,
    // and that is looked at with the time that has gone by since.)
    let since = |t: &Wintry| t.w.gift.unwrapping_since();
    open(&mut t, "kite");
    t.goes_by(2700);
    assert!(t.cards().len() == 1 || since(&t) > ms(9000));
    t.until(|t| t.count().0 == 1);
    if since(&t) < ms(8000) {
        assert!(t.cards()[0].leaves.is_none());
        // Moved on to where the gift goes by itself.
        let left = opening::SHOWN + ms(20) - since(&t);
        t.goes_by(left.as_millis() as u64);
    }
    t.until(|t| t.cards().is_empty());
    assert!(!t.w.filling_in());
    // Clicked away, the card goes at once and not after the gift.
    t.emptied();
    open(&mut t, "robot");
    t.goes_by(4800);
    t.until(|t| !t.cards().is_empty());
    assert!(t.cards()[0].leaves.is_none());
    t.w.present_command(Kind::Present, "send").unwrap();
    t.frame();
    assert!(t.cards().first().is_none_or(|card| card.leaves.is_some()));
    t.until(|t| t.cards().is_empty());
}

#[test]
fn several_presents_opened_have_one_card_which_stays_for_the_last() {
    let Some(mut t) = window([].into_iter()) else {
        return;
    };
    t.w.present_command(Kind::Present, "gift:kite").unwrap();
    t.present("rest:air:250,300:1");
    t.w.present_command(Kind::Present, "add:air:420,300:2")
        .unwrap();
    t.w.present_command(Kind::Present, "add:air:590,300:3")
        .unwrap();
    t.frame();
    for gift in ["kite", "robot", "sled"] {
        let gift = format!("gift:{gift}");
        t.w.present_command(Kind::Present, &gift).unwrap();
        t.w.present_command(Kind::Present, "open").unwrap();
        t.frame();
    }
    let out = |t: &Wintry| -> Vec<Instant> {
        t.w.gift
            .unwrapping
            .fillers
            .iter()
            .map(Filler::out_at)
            .collect()
    };
    assert_eq!(out(&t).len(), 3);
    assert!(out(&t).windows(2).all(|two| two[1] - two[0] >= ms(TURN)));
    // Its count goes up as each lands, one after another, on the same card.
    t.goes_by(2650);
    t.until(|t| !t.cards().is_empty());
    let at = t.cards()[0].at;
    let mut counts = vec![t.count().0];
    let began = Instant::now();
    while t.count().0 < 3 {
        assert!(began.elapsed() < Duration::from_secs(60));
        t.goes_by(40);
        assert_eq!(t.cards().len(), 1, "{}", t.w.describe_cards());
        assert_eq!(t.cards()[0].at, at);
        if counts.last() != Some(&t.count().0) {
            counts.push(t.count().0);
        }
    }
    assert!(counts.windows(2).all(|two| two[0] < two[1]), "{counts:?}");
    assert_eq!(counts.last(), Some(&3));
    // Two of them clicked away, it is there for the one that is left.
    for left in [2, 1, 0] {
        t.w.present_command(Kind::Present, "send").unwrap();
        t.frame();
        let goes = t.cards().first().is_none_or(|card| card.leaves.is_some());
        let slow = t.w.gift.unwrapping_since() > ms(8500);
        assert!(goes == (left == 0) || slow, "{left}");
    }
}

#[test]
fn a_cookie_has_its_own_card_which_stays_when_the_cookie_is_gone() {
    let had = [(Group::Cookies, 0), (Group::Gifts, 7)];
    let Some(mut t) = window(had.into_iter()) else {
        return;
    };
    t.cookie("rest:air:400,300:bell");
    t.w.present_command(Kind::Cookie, "eat:1700").unwrap();
    t.frame();
    t.frame();
    let card = &t.cards()[0];
    assert_eq!(
        card.words.as_ref().unwrap().said,
        (format!("Christmas cookies {}", this_year()), 1, 24)
    );
    // By its last bite nothing was left of it: a whole one rises, first faint
    // and small.
    let copied = card.copied.unwrap();
    assert!(copied.there < 1.0 && copied.size.x < 21.0 * 2.0 * t.w.scale);
    // One that is eaten and gone: the card is there still, and goes in its time.
    t.afresh(records(had.into_iter()));
    t.cookie("rest:air:400,300:bell");
    t.w.present_command(Kind::Cookie, "eat:4600").unwrap();
    t.frame();
    t.frame();
    assert_eq!(t.w.describe_unwrapping(), "opened: none");
    assert_eq!(t.count(), (2, 24));
    assert!(t.cards()[0].leaves.is_none());
    t.afresh(records(had.into_iter()));
    t.cookie("rest:air:400,300:bell");
    t.w.present_command(Kind::Cookie, "eat:5400").unwrap();
    t.frame();
    t.until(|t| t.cards().is_empty());
    assert!(!t.w.filling_in());
}

#[test]
fn it_is_as_large_as_on_the_page_where_there_is_room_and_half_that_where_there_is_not() {
    let Some(mut t) = window([].into_iter()) else {
        return;
    };
    let large = |t: &mut Wintry, view: (u32, u32), at: &str| {
        t.w.set_viewport(view, 1.0, 28.0).unwrap();
        t.resize();
        t.afresh(Achievements::default());
        t.opened("kite", &format!("rest:air:{at}:1"), 4500);
        let card = &t.cards()[0];
        let shelf = card.shelf.as_ref().unwrap();
        (card.cell, card.size.x, shelf.place_in(0, card.cell).1)
    };
    // Each pixel of a gift is a whole one, and not some of one.
    let (cell, wide, pixel) = large(&mut t, (1300, 800), "760,480");
    assert_eq!((cell, pixel), ((8, 14), 1.0));
    let (cell, small, pixel) = large(&mut t, (780, 520), "480,330");
    assert!(cell == (4, 7) && pixel < 1.0);
    assert!(small < 0.6 * wide, "{small} {wide}");
}

#[test]
fn a_gift_and_a_cookie_have_a_card_each_never_one_over_the_other() {
    let Some(mut t) = window([].into_iter()) else {
        return;
    };
    // Both opened at about the same moment: which of the two had a card on which
    // it landed, and how many cards were up at once at the most.
    let both = |t: &mut Wintry, gift: &str, cookie: &str| {
        t.afresh(Achievements::default());
        t.w.present_command(Kind::Present, "gift:kite").unwrap();
        t.present(&format!("rest:air:{gift}:1"));
        let cookie = format!("add:air:{cookie}:bell");
        t.w.present_command(Kind::Cookie, &cookie).unwrap();
        t.frame();
        t.w.present_command(Kind::Cookie, "eat").unwrap();
        t.w.present_command(Kind::Present, "open").unwrap();
        let (mut had, mut most) = ([false; 2], 0);
        let began = Instant::now();
        while t.w.filling_in() && began.elapsed() < Duration::from_secs(60) {
            // (A card fades by the time that really goes by.)
            if t.cards().iter().any(|card| card.leaves.is_some()) {
                thread::sleep(ms(4));
                t.frame();
            } else {
                t.goes_by(60);
            }
            most = most.max(t.cards().len());
            if let [one, other] = t.cards() {
                assert!(!meet(&one.stretch(), &other.stretch()));
            }
            for card in t.cards() {
                let (_, count, _) = card.shelf.as_ref().unwrap().heading();
                had[card.kept as usize] |= count == 1;
            }
        }
        (had, most)
    };
    assert_eq!(both(&mut t, "420,330", "640,330"), ([true, true], 2));
    // In some smaller window there is room for one of them at a time: then one
    // comes after the other.
    let mut in_turn = 0;
    let mut all = Vec::new();
    for high in (330..=450).step_by(15) {
        t.w.set_viewport((780, high), 1.0, 28.0).unwrap();
        t.resize();
        t.frame();
        let (had, most) = both(&mut t, "400,190", "640,190");
        in_turn += usize::from(had == [true, true] && most == 1);
        all.push((high, had, most));
    }
    assert!(in_turn > 0, "{all:?}");
}

#[test]
fn a_cookie_eaten_while_a_gifts_card_is_in_its_way_has_its_own_after_that() {
    let Some(mut t) = window([].into_iter()) else {
        return;
    };
    let mut after = 0;
    for high in (330..=450).step_by(15) {
        t.w.set_viewport((780, high), 1.0, 28.0).unwrap();
        t.resize();
        t.afresh(Achievements::default());
        t.w.present_command(Kind::Present, "gift:kite").unwrap();
        t.present("rest:air:400,190:1");
        t.w.present_command(Kind::Cookie, "add:air:640,190:bell")
            .unwrap();
        t.frame();
        t.w.present_command(Kind::Present, "open").unwrap();
        t.goes_by(2650);
        t.until(|t| !t.cards().is_empty() || !t.w.filling_in());
        if t.cards().is_empty() {
            continue;
        }
        // The gift's is up when the cookie is eaten, and stays as long as that.
        t.w.present_command(Kind::Cookie, "eat").unwrap();
        let (mut had, mut most) = ([false; 2], 0);
        let began = Instant::now();
        while t.w.filling_in() && began.elapsed() < Duration::from_secs(60) {
            if t.cards().iter().any(|card| card.leaves.is_some()) {
                thread::sleep(ms(4));
                t.frame();
            } else {
                t.goes_by(60);
            }
            most = most.max(t.cards().len());
            for card in t.cards() {
                let (_, count, _) = card.shelf.as_ref().unwrap().heading();
                had[card.kept as usize] |= count == 1;
            }
        }
        assert!(!t.w.filling_in(), "{high}: {}", t.w.describe_cards());
        assert_eq!(had, [true, true], "{high}");
        after += usize::from(most == 1);
    }
    assert!(after > 0);
}

#[test]
fn it_is_never_over_the_gift_the_line_typed_at_a_button_or_another_present() {
    let Some(mut t) = window([].into_iter()) else {
        return;
    };
    let mut cards = 0;
    for (nth, at) in [
        "150,200", "400,120", "780,300", "400,300", "760,560", "300,560",
    ]
    .into_iter()
    .enumerate()
    {
        t.afresh(Achievements::default());
        t.w.present_command(Kind::Present, "gift:kite").unwrap();
        t.present(&format!("rest:air:{at}:{}", nth + 1));
        for other in ["add:air:560,420:2", "add:bottom:3"] {
            let _ = t.w.present_command(Kind::Present, other);
        }
        let _ = t.w.present_command(Kind::Cookie, "rest:air:640,250:3");
        t.frame();
        t.w.present_command(Kind::Present, "open:2700").unwrap();
        t.frame();
        t.frame();
        let Some(card) = t.cards().first() else {
            continue;
        };
        cards += 1;
        let card = card.stretch();
        let ground = &t.w.gift.ground;
        let blocks = (ground.taken.iter().chain(&ground.passing)).chain(&ground.lain_on);
        let mut blocks: Vec<Stretch> = blocks.map(|one| (one.from.into(), one.to.into())).collect();
        assert!(!ground.passing.is_empty() && !ground.lain_on.is_empty());
        let looks = t.w.gift.look.iter().map(|look| look.bounds());
        blocks.extend(looks.map(|one| (one.from.into(), one.to.into())));
        blocks.extend(t.w.gifts_rest().into_iter().flatten());
        for block in &blocks {
            assert!(!meet(&card, block), "{at}: {card:?} {block:?}");
        }
        // And what is let go while it is there keeps off it.
        let landing = t.w.about_to_land(Kind::Present, Instant::now()).passing;
        let own = landing.iter().map(|one| (one.from.into(), one.to.into()));
        assert!(own.into_iter().any(|one: Stretch| one == card));
    }
    assert!(cards >= 4, "{cards}");
}

#[test]
fn a_question_leaves_it_no_place_and_one_that_comes_up_under_it_sends_it_away() {
    let Some(mut t) = window([].into_iter()) else {
        return;
    };
    let id = t.w.active.unwrap();
    // Up, and then a question is asked in the window it is over.
    t.opened("kite", "rest:air:420,300:1", 4500);
    assert!(t.cards()[0].leaves.is_none());
    asks(&mut t, id, true);
    t.until(|t| t.cards().is_empty());
    // Asked before, there is no card over it.
    t.afresh(Achievements::default());
    t.opened("kite", "rest:air:420,300:1", 2700);
    let asked = t.w.gift.ground.passing.clone();
    for card in t.cards() {
        let on =
            |one: &santa::present::Block| meet(&card.stretch(), &(one.from.into(), one.to.into()));
        assert!(!asked.iter().any(on));
    }
    assert!(!asked.is_empty());
}

#[test]
fn it_is_not_over_a_bar_that_is_open_and_goes_when_one_opens_over_it() {
    let Some(mut t) = window([].into_iter()) else {
        return;
    };
    let bar = |t: &Wintry| {
        let (_, bar) = t.w.find_params().unwrap();
        let middle = bar.center.truncate();
        (middle - bar.size / 2.0, middle + bar.size / 2.0)
    };
    // (Just by where the bar opens, at the window's upper right.)
    t.w.find_open();
    t.frame();
    let own = bar(&t);
    t.w.find_close();
    t.frame();
    let near = (own.0 + own.1) / 2.0 / t.w.scale;
    let place = format!("rest:air:{:.0},{:.0}:1", near.x, near.y + 230.0);
    t.opened("kite", &place, 4500);
    let up = t.cards()[0].stretch();
    t.w.find_open();
    t.frame();
    t.frame();
    let goes = t.cards().first().is_none_or(|card| card.leaves.is_some());
    assert_eq!(goes, meet(&up, &own), "{up:?} {own:?}");
    // Opened with the bar there, it is off that.
    t.until(|t| t.cards().is_empty() || !meet(&up, &own));
    t.w.present_command(Kind::Present, "off").unwrap();
    t.afresh(Achievements::default());
    t.opened("kite", &place, 2700);
    for card in t.cards() {
        assert!(!meet(&card.stretch(), &bar(&t)));
    }
    assert!(t.w.find.is_some());
}

#[test]
fn a_click_on_it_opens_the_page_and_one_beside_it_goes_where_it_would() {
    let Some(mut t) = window([].into_iter()) else {
        return;
    };
    t.opened("kite", "rest:air:420,300:1", 4500);
    let (from, to) = t.cards()[0].stretch();
    let middle = (from + to) / 2.0;
    let on = |t: &mut Wintry, at: Vec2| {
        t.w.mouse_move(at.x, at.y);
        t.w.over_present()
    };
    // Just outside it on each side it is not there.
    for beside in [
        Vec2::new(from.x - 2.0, middle.y),
        Vec2::new(to.x + 1.0, middle.y),
        Vec2::new(middle.x, from.y - 2.0),
        Vec2::new(middle.x, to.y + 1.0),
    ] {
        on(&mut t, beside);
        assert!(!t.w.over_card() && !t.w.press_on_card(MouseButton::Left));
    }
    assert!(t.w.settings.is_none());
    // Just up, it is not yet what a click is meant for.
    t.w.gift.unwrapping.cards[0].came = Instant::now();
    on(&mut t, middle);
    assert!(!t.w.over_card() && !t.w.press_on_card(MouseButton::Left));
    assert!(t.w.settings.is_none());
    t.w.gift.unwrapping.cards[0].came -= super::super::presents::ITS_OWN;
    assert!(on(&mut t, middle) && t.w.over_card());
    assert_eq!(t.w.hover, Hover::None);
    // Another button does nothing there, and nothing under it is pressed.
    t.w.mouse_button(MouseButton::Right, true);
    t.w.mouse_button(MouseButton::Right, false);
    assert!(t.w.settings.is_none() && !t.w.mouse_captured && !t.w.selecting);
    // A key is not its own: it is there after it as before.
    t.w.key(&KeyInput {
        key: Key::Escape,
        mods: Mods::empty(),
        action: KeyAction::Press,
        text: None,
        unshifted: None,
        consumed_mods: Mods::empty(),
    });
    t.frame();
    assert!(t.cards()[0].leaves.is_none() && t.w.settings.is_none());
    t.click();
    let page = t.w.settings.as_ref().unwrap();
    assert!(page.shelf().is_some(), "the page of things had");
    // Under the open panel it is there still, and takes no click.
    t.frame();
    assert_eq!(t.cards().len(), 1);
    assert!(!t.w.over_card());
}

#[test]
fn it_is_gone_with_the_season_the_snow_and_the_window_it_was_in() {
    let Some(mut t) = window([].into_iter()) else {
        return;
    };
    for how in 0..3 {
        t.afresh(Achievements::default());
        t.opened("kite", "rest:air:420,300:1", 4500);
        assert_eq!(t.cards().len(), 1, "{how}");
        match how {
            0 => t.w.options.config.snow = false,
            1 => t.w.set_window_visible(false),
            _ => {
                t.w.set_viewport((900, 640), 1.0, 28.0).unwrap();
                t.resize();
            }
        }
        t.frame();
        assert!(t.cards().is_empty() && !t.w.filling_in(), "{how}");
        t.w.options.config.snow = true;
        t.w.set_window_visible(true);
        t.frame();
        assert!(t.cards().is_empty(), "{how}");
    }
}

#[test]
fn with_a_file_that_is_not_to_be_written_it_shows_what_this_run_has_had() {
    let Some(mut t) = window([].into_iter()) else {
        return;
    };
    let name = format!("hexcode-card-{}.json", std::process::id());
    let path = std::env::temp_dir().join(name);
    std::fs::write(&path, "{ \"pet\": true }\n").unwrap();
    let locked = |locked: bool| {
        let mut may = std::fs::metadata(&path).unwrap().permissions();
        may.set_readonly(locked);
        std::fs::set_permissions(&path, may).unwrap();
    };
    locked(true);
    t.w.options.config_path = Some(path.clone());
    let mut counts = Vec::new();
    for gift in ["kite", "robot", "sled"] {
        let had = t.w.options.config.achievements.clone();
        t.afresh(had);
        t.opened(gift, "rest:air:420,300:1", 4600);
        counts.push(t.count().0);
    }
    locked(false);
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(text, "{ \"pet\": true }\n");
    assert_eq!(counts, [1, 2, 3]);
}

#[test]
fn it_asks_for_frames_only_while_something_on_it_moves() {
    let Some(mut t) = window([].into_iter()) else {
        return;
    };
    // (Of the card alone, whatever the opening itself asks for. What is held
    // asks for none, so these go on, and are asked at once.)
    let asks = |t: &mut Wintry, at: u64| {
        let now = Instant::now();
        for one in &mut t.w.gift.unwrapping.fillers {
            one.opened = now.checked_sub(ms(at)).unwrap();
        }
        (t.w.tend_cards(now), now)
    };
    let one = gift_filler(7, 3, Instant::now());
    let gift = (Vec2::new(500.0, 300.0), Vec2::new(560.0, 360.0));
    t.w.survey_for_present();
    t.frame();
    t.w.fill_in(one.at((gift, gift), 2));
    let wakes = |next: santa::Next, now: Instant| match next {
        santa::Next::At(at) => (at - now).as_millis() as u64,
        other => panic!("{other:?}"),
    };
    // Before it comes up: a frame when it does.
    let (next, now) = asks(&mut t, 1000);
    assert!((1590..=1600).contains(&wakes(next, now)));
    // Up and waiting (once it is wholly there): when its copy sets out.
    asks(&mut t, 2610);
    assert_eq!(t.cards().len(), 1);
    t.w.gift.unwrapping.cards[0].there = 1.0;
    let (next, now) = asks(&mut t, 2850);
    assert!((40..=70).contains(&wakes(next, now)), "{next:?}");
    // In the air, every frame; as it glints, thirty a second.
    assert_eq!(asks(&mut t, 3100).0, santa::Next::Flying);
    let (next, now) = asks(&mut t, 3900);
    assert!(wakes(next, now) <= STEP);
    // Landed, none at all, for a gift: it goes with that.
    assert_eq!(asks(&mut t, 4400).0, santa::Next::Nothing);
    assert_eq!(asks(&mut t, 8000).0, santa::Next::Nothing);
    assert!(t.cards()[0].shelf.is_some());
}
