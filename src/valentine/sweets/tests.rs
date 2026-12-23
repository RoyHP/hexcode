use super::*;
use crate::{
    santa::gift::{OUTLINE, TALLEST, WIDEST},
    valentine::{THE_DAY, colour},
};

fn of(sort: Sort) -> Vec<usize> {
    let each = 0..SWEETS.len();
    each.filter(|index| SWEETS[*index].sort == sort).collect()
}

const KINDS: [(Sort, usize); 5] = [
    (Sort::Candy, 10),
    (Sort::Chocolate, 8),
    (Sort::Baker, 10),
    (Sort::Card, 1),
    (Sort::HalfPrice, 1),
];

#[test]
fn there_are_thirty_each_with_a_number_of_its_own_that_is_its_place() {
    assert_eq!(SWEETS.len(), 30);
    for (index, sweet) in SWEETS.iter().enumerate() {
        assert_eq!(usize::from(sweet.number), index + 1, "{}", sweet.name);
        assert_eq!(named(&step_name(sweet)), Some(index), "{}", sweet.name);
        assert_eq!(named(&(index + 1).to_string()), Some(index));
        let same = SWEETS.iter().filter(|other| other.name == sweet.name);
        assert_eq!(same.count(), 1, "{}", sweet.name);
    }
    assert_eq!(
        (named("0"), named("31"), named("gingerbread")),
        (None, None, None)
    );
    for (sort, count) in KINDS {
        assert_eq!(of(sort).len(), count, "{sort:?}");
    }
    // Two of each kind that comes on any day come seldom, and no other.
    for (sort, count) in KINDS {
        let rare = of(sort).iter().filter(|i| SWEETS[**i].rare).count();
        assert_eq!(rare, if count > 1 { 2 } else { 0 }, "{sort:?}");
    }
    // What each parcel has in it.
    let from = |sort: Sort| Parcel::ALL.iter().filter(|p| holds(**p) == sort).count();
    assert_eq!(KINDS.map(|(sort, _)| from(sort)), [2, 1, 1, 1, 0]);
}

#[test]
fn each_is_drawn_whole_in_the_palette_with_its_outline_and_no_larger_than_a_gift() {
    for sweet in SWEETS {
        for rows in [sweet.rows(false), sweet.rows(true)] {
            let (wide, high) = (rows[0].len() as i32, rows.len() as i32);
            assert!(wide <= WIDEST as i32 && high <= TALLEST as i32);
            let at = |x: i32, y: i32| {
                let row = rows.get(usize::try_from(y).ok()?)?;
                let key = *row.as_bytes().get(usize::try_from(x).ok()?)?;
                (key != b'.').then(|| colour(key).unwrap_or_else(|| panic!("{key}")))
            };
            let (mut outline, mut open) = (0, 0);
            for (x, y) in (0..high).flat_map(|y| (0..wide).map(move |x| (x, y))) {
                assert_eq!(rows[y as usize].len() as i32, wide, "{}", sweet.name);
                let Some(rgb) = at(x, y) else { continue };
                let beside = [(1, 0), (-1, 0), (0, 1), (0, -1)];
                if beside.iter().any(|(dx, dy)| at(x + dx, y + dy).is_none()) {
                    outline += 1;
                    open += i32::from(rgb != OUTLINE);
                }
            }
            // (Some small thing on one has none of its own: the bow on the
            // lollipop's stick, the heart on the cupcake.)
            assert!(outline > 40 && open <= 8, "{}: {open}", sweet.name);
        }
    }
    // Only the card is another with another pet.
    let differ = SWEETS.iter().filter(|s| s.rows(false) != s.rows(true));
    assert_eq!(differ.map(|s| s.sort).collect::<Vec<_>>(), [Sort::Card]);
}

#[test]
fn which_comes_is_of_the_parcels_kind_none_of_the_last_few_and_rather_one_not_had() {
    for (sort, count) in &KINDS[..3] {
        let own = of(*sort);
        // None had: the ordinary ones alike, the rare ones seldom.
        let mut came = vec![0; SWEETS.len()];
        for seed in 0..40_000 {
            came[pick(seed, *sort, &[], |_| false)] += 1;
        }
        let all: i32 = own.iter().map(|index| came[*index]).sum();
        assert_eq!(all, 40_000, "{sort:?}: of another kind");
        let ordinary = f64::from(all) / (*count as f64 - 2.0 + 2.0 * SELDOM);
        for index in &own {
            let expected = ordinary * if SWEETS[*index].rare { SELDOM } else { 1.0 };
            let share = f64::from(came[*index]) / expected;
            assert!(
                (0.7..1.3).contains(&share),
                "{} {share}",
                SWEETS[*index].name
            );
        }
        // One of them not had yet comes three times as often as each other.
        let new = own[1];
        let mut came = vec![0; SWEETS.len()];
        for seed in 0..40_000 {
            came[pick(seed, *sort, &[], |index| index != new)] += 1;
        }
        let share = f64::from(came[new]) / f64::from(came[own[0]]);
        assert!((2.7..3.3).contains(&share), "{sort:?} {share}");
        // None of the last three of its kind, whatever of others came since.
        let others: Vec<usize> = (0..SWEETS.len()).filter(|i| !own.contains(i)).collect();
        let mut lately: Vec<usize> = own[..5].to_vec();
        lately.extend(&others);
        for seed in 0..2_000 {
            let picked = pick(seed, *sort, &lately, |_| true);
            assert!(!own[2..5].contains(&picked), "{sort:?}");
        }
        let again = (0..2_000).any(|seed| pick(seed, *sort, &lately, |_| true) == own[0]);
        assert!(again, "{sort:?}: the last three, and no more");
    }
}

#[test]
fn a_parcel_has_one_thing_in_it_and_two_at_half_price_the_first_with_its_cookie() {
    let had = |_: usize| false;
    for parcel in Parcel::ALL {
        let sort = holds(parcel);
        let whole = |things: &[usize]| things.iter().all(|index| SWEETS[*index].sort == sort);
        for seed in 0..300 {
            for day in [None, Some(1), Some(9), Some(THE_DAY)] {
                let things = contents(seed, parcel, day, false, &[], had);
                assert!(things.len() == 1 && whole(&things), "{parcel:?} {day:?}");
            }
            let after = Some(THE_DAY_AFTER);
            let first = contents(seed, parcel, after, false, &[], had);
            let later = contents(seed, parcel, after, true, &[], had);
            if parcel == Parcel::Card {
                // (The pet has made one.)
                assert_eq!((first, later), (vec![card()], vec![card()]));
                continue;
            }
            assert_eq!(first.len(), 2);
            assert_eq!(first[0], half_price(), "{parcel:?}");
            assert!(whole(&first[1..]) && whole(&later) && later.len() == 2);
            assert_ne!(later[0], later[1], "{parcel:?}: the same twice");
        }
    }
}

#[test]
fn the_pet_has_a_line_for_each_that_fits_its_bubble_and_the_dog_leaves_chocolate_alone() {
    let mut lines = Vec::new();
    for (index, sweet) in SWEETS.iter().enumerate() {
        for dog in [false, true] {
            let said: Vec<&str> = (0..500)
                .filter_map(|seed| remark(index, seed, dog))
                .collect();
            let share = said.len() as f64 / 500.0;
            if sweet.sort == Sort::Card || dog && sweet.sort == Sort::Chocolate {
                assert_eq!(share, 1.0, "{}", sweet.name);
            } else {
                assert!((0.4..=0.6).contains(&share), "{}: {share}", sweet.name);
            }
            let line = said[0];
            // (As a cookie's: the most that fits its bubble in any window.)
            assert!(line.chars().count() <= 30, "{line}");
            assert!(!line.contains('\''), "{line}");
            assert!(!lines.contains(&line), "{line} twice");
            lines.push(line);
        }
    }
}
