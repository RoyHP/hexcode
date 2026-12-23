//! What is in a present. A click on one that lies there opens it (see
//! `opening`), and out comes one of these: a toy, something to wear, a
//! treat or a thing to have, for anyone of any age, and now and then a
//! toy for a dog. Each is a small picture of its own and has a plain name,
//! which is shown under it and which the pet says.
//!
//! Which it is, is chance from the present's own seed, every one as likely
//! as another, but for two things: one given lately is not given again
//! (so presents opened one after another on the Eve are all different),
//! and with the shepherd for a pet a dog toy is three times as likely as
//! any other gift, as it is with the pet as itself. So with the pet as
//! itself about one present in five holds a dog toy, and with the shepherd
//! about two in five.

mod art;
pub mod opening;

use super::chance;

/// What kind of thing a gift is, which is what the pet says about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Toy,
    /// Something to wear.
    Wear,
    /// Something to eat or drink.
    Treat,
    /// Something to have: to read, play, listen or look with.
    Thing,
    /// A toy for a dog.
    Dog,
}

/// One thing a present can hold.
pub struct Gift {
    /// Its number among the things that can be had (see
    /// `config::achievements`): the gifts have 1 to 255. Given once and
    /// never changed, nor given to another, whatever is renamed, moved
    /// or taken out later: the settings file keeps what has been had by
    /// these.
    pub number: u16,
    /// What it is called, as the pet says it after "a" or "an", or alone
    /// for a pair: in small letters, as in the middle of a sentence, but
    /// for a name of its own, which keeps its capital (a Frisbee).
    pub name: &'static str,
    /// What goes before it: "a", "an", or nothing.
    pub article: &'static str,
    pub kind: Kind,
    /// Whether it is one to hug: a heart or two may come out with it.
    pub cuddly: bool,
    /// Its picture: rows of characters, all as long as each other, at
    /// most `WIDEST` across and `TALLEST` high, standing on the last. Its
    /// pixels are as large as the presents' (two points), and it has the
    /// size it needs: a bone is not as tall as a guitar.
    pub rows: &'static [&'static str],
}

/// How large a gift's picture may be, in its pixels: a little larger than
/// the widest of the presents and half as tall again. The opening's canvas
/// has room for that (see `opening`).
pub const WIDEST: usize = 32;
pub const TALLEST: usize = 30;

const fn gift(
    number: u16,
    name: &'static str,
    article: &'static str,
    kind: Kind,
    cuddly: bool,
    rows: &'static [&'static str],
) -> Gift {
    Gift {
        number,
        name,
        article,
        kind,
        cuddly,
        rows,
    }
}

use Kind::{Dog, Thing, Toy, Treat, Wear};

/// Everything there is, the dog toys last, each with its number (which
/// never changes). Also the order they are shown in the settings, where
/// each has a place of its own: a new one goes at the end with the next
/// number, and none is moved or taken out.
pub const GIFTS: &[Gift] = &[
    gift(1, "bicycle", "a", Toy, false, art::BICYCLE),
    gift(2, "teddy bear", "a", Toy, true, art::TEDDY),
    gift(3, "toy train", "a", Toy, false, art::TRAIN),
    gift(4, "rocket", "a", Toy, false, art::ROCKET),
    gift(5, "robot", "a", Toy, false, art::ROBOT),
    gift(6, "kite", "a", Toy, false, art::KITE),
    gift(7, "beach ball", "a", Toy, false, art::BALL),
    gift(8, "skateboard", "a", Toy, false, art::SKATEBOARD),
    gift(9, "yo-yo", "a", Toy, false, art::YOYO),
    gift(10, "rubber duck", "a", Toy, true, art::DUCK),
    gift(11, "toy car", "a", Toy, false, art::CAR),
    gift(12, "wooden soldier", "a", Toy, false, art::SOLDIER),
    gift(13, "sled", "a", Toy, false, art::SLED),
    gift(14, "spinning top", "a", Toy, false, art::TOP),
    gift(15, "rocking horse", "a", Toy, true, art::HORSE),
    gift(16, "toy dinosaur", "a", Toy, true, art::DINOSAUR),
    gift(17, "jigsaw puzzle", "a", Toy, false, art::JIGSAW),
    gift(18, "guitar", "a", Thing, false, art::GUITAR),
    gift(19, "book", "a", Thing, false, art::BOOK),
    gift(20, "headphones", "", Thing, false, art::HEADPHONES),
    gift(21, "game controller", "a", Thing, false, art::CONTROLLER),
    gift(22, "camera", "a", Thing, false, art::CAMERA),
    gift(23, "telescope", "a", Thing, false, art::TELESCOPE),
    gift(24, "drum", "a", Thing, false, art::DRUM),
    gift(25, "paint set", "a", Thing, false, art::PAINTS),
    gift(26, "watch", "a", Thing, false, art::WATCH),
    gift(27, "snow globe", "a", Thing, false, art::SNOW_GLOBE),
    gift(28, "jumper", "a", Wear, false, art::JUMPER),
    gift(29, "socks", "", Wear, false, art::SOCKS),
    gift(30, "scarf", "a", Wear, false, art::SCARF),
    gift(31, "woolly hat", "a", Wear, false, art::HAT),
    gift(32, "mittens", "", Wear, false, art::MITTENS),
    gift(33, "ice skate", "an", Wear, false, art::SKATES),
    gift(34, "mug of cocoa", "a", Treat, false, art::MUG),
    gift(35, "box of chocolates", "a", Treat, false, art::CHOCOLATES),
    gift(36, "bone", "a", Dog, true, art::BONE),
    gift(37, "tennis ball", "a", Dog, true, art::TENNIS_BALL),
    gift(38, "rope tug", "a", Dog, true, art::ROPE),
    gift(39, "squeaky chicken", "a", Dog, true, art::CHICKEN),
    gift(40, "Frisbee", "a", Dog, true, art::DISC),
    gift(41, "chew ring", "a", Dog, true, art::CHEW_RING),
    gift(42, "toy squirrel", "a", Dog, true, art::SQUIRREL),
    gift(43, "squeaky pizza", "a", Dog, true, art::PIZZA),
];

/// How many of the gifts given last are not given again.
pub const NOT_AGAIN: usize = 8;
/// How many times as likely a dog toy is as another gift with the
/// shepherd for a pet.
const DOGGED: f64 = 3.0;
/// How many times as likely a gift not had yet is as one had: presents and
/// cookies alike.
pub(super) const NOT_HAD: f64 = 3.0;

impl Gift {
    /// Its name as the pet says it: "A bicycle", "Socks".
    pub fn said(&self) -> String {
        let whole = if self.article.is_empty() {
            self.name.to_owned()
        } else {
            format!("{} {}", self.article, self.name)
        };
        let mut letters = whole.chars();
        letters.next().map_or_else(String::new, |first| {
            first.to_uppercase().chain(letters).collect()
        })
    }

    /// How large its picture is, in its pixels.
    #[cfg(test)]
    pub fn size(&self) -> (usize, usize) {
        (
            self.rows.first().map_or(0, |row| row.len()),
            self.rows.len(),
        )
    }

    /// Its picture as RGBA, see-through around it, for looking at.
    #[cfg(test)]
    pub fn picture(&self) -> Vec<u8> {
        let (wide, _) = self.size();
        let mut rgba = vec![0u8; wide * self.rows.len() * 4];
        for (y, row) in self.rows.iter().enumerate() {
            for (x, key) in row.chars().enumerate() {
                if let Some(rgb) = colour(key) {
                    rgba[(y * wide + x) * 4..][..4]
                        .copy_from_slice(&[rgb[0], rgb[1], rgb[2], 0xff]);
                }
            }
        }
        rgba
    }
}

/// The colour a character of a gift's picture stands for.
pub fn colour(key: char) -> Option<[u8; 3]> {
    art::PALETTE
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, rgb)| *rgb)
}

/// The colour of a gift's outline: it is not lit by a glint.
pub const OUTLINE: [u8; 3] = [0x3a, 0x2c, 0x3c];

/// Which gift a present holds whose seed is `seed`: chance from that, of
/// all that are not among `lately` (the gifts given last, newest last;
/// only the last `NOT_AGAIN` count), a dog toy `DOGGED` times as likely as
/// another with the shepherd for a pet (`dog`), and one not `had` yet
/// `NOT_HAD` times as likely as it is once it was.
pub fn pick(seed: u64, lately: &[usize], dog: bool, had: impl Fn(usize) -> bool) -> usize {
    let shut = &lately[lately.len().saturating_sub(NOT_AGAIN)..];
    let weight = |index: usize| {
        let base = if dog && GIFTS[index].kind == Kind::Dog {
            DOGGED
        } else {
            1.0
        };
        match (shut.contains(&index), had(index)) {
            (true, _) => 0.0,
            (false, true) => base,
            (false, false) => base * NOT_HAD,
        }
    };
    weighed(GIFTS.len(), chance(seed, 0, 0x91f7), weight)
}

/// Which of so many things a number from 0 to 1 falls on, each as likely as
/// its weight has it.
pub(crate) fn weighed(count: usize, drawn: f64, weight: impl Fn(usize) -> f64) -> usize {
    let total: f64 = (0..count).map(&weight).sum();
    let mut left = drawn * total;
    for index in 0..count {
        let each = weight(index);
        if left < each {
            return index;
        }
        left -= each;
    }
    // (Only if every one were shut out, which `NOT_AGAIN` is too few
    // for, or for the last sliver of a rounding.)
    (0..count)
        .rev()
        .find(|index| weight(*index) > 0.0)
        .unwrap_or(0)
}

/// A gift by its place in `GIFTS` counted from one, or its name, for
/// tests.
pub fn named(text: &str) -> Option<usize> {
    if let Ok(number) = text.parse::<usize>() {
        return (1..=GIFTS.len()).contains(&number).then(|| number - 1);
    }
    let wanted = text.replace(['-', '_'], " ").to_lowercase();
    // (A name with a capital is asked for in any case: frisbee.)
    GIFTS
        .iter()
        .position(|gift| gift.name.replace('-', " ").to_lowercase() == wanted)
}

/// A gift by its number, as the settings file keeps what has been had.
#[cfg(test)]
pub fn numbered(number: u16) -> Option<usize> {
    GIFTS.iter().position(|gift| gift.number == number)
}

/// What the pet may say when a gift is out, `{}` standing for its name as
/// said ("A bicycle"): for the pet as itself and as the shepherd, by kind.
fn lines(kind: Kind, dog: bool) -> &'static [&'static str] {
    match (dog, kind) {
        (false, Toy) => &[
            "{}! Can I have a go?",
            "{}! Best present ever.",
            "{}! Oh, I hoped it would be.",
            "{}! Play with me later?",
        ],
        (false, Wear) => &[
            "{}! Very cosy.",
            "{}! Just right for the snow.",
            "{}! You’ll look so smart.",
        ],
        (false, Treat) => &["{}! Save me some?", "{}! Oh, that’s a good one."],
        (false, Thing) => &[
            "{}! Ooh. Fancy.",
            "{}! Just what you wanted.",
            "{}! Somebody knows you well.",
        ],
        (false, Dog) => &[
            "{}? That’s for a dog, I think.",
            "{}? Somebody has a dog in mind.",
            "{}! I’ll find it a good home.",
        ],
        (true, Toy) => &["Arf! {}!", "{}! Can I chew it? No?", "*sniff sniff* {}!"],
        (true, Wear) => &["{}! I’ll keep it warm for you.", "Woof! {}!"],
        (true, Treat) => &["{}! Is it for dogs? No? Oh.", "*nose twitches* {}!"],
        (true, Thing) => &["{}! I’ll guard it.", "Woof! {}!"],
        (true, Dog) => &[
            "{}! FOR ME?!",
            "*tail goes wild* {}!",
            "{}! Mine! Mine mine mine.",
            "Awoo! {}!",
            "{}! Throw it! Throw it!",
        ],
    }
}

/// What the pet says when a gift is out, in the order to try them: one
/// of its lines for the kind of gift, chosen by the seed, then any other
/// of them, then only the name. (It says the first that fits its bubble
/// and that it has not said lately.)
pub fn remarks(gift: usize, seed: u64, dog: bool) -> Vec<String> {
    let gift = &GIFTS[gift % GIFTS.len()];
    let said = gift.said();
    let each = lines(gift.kind, dog);
    let first = (chance(seed, 0, 0x5a1d) * each.len() as f64) as usize % each.len();
    let mut remarks: Vec<String> = (0..each.len())
        .map(|step| each[(first + step) % each.len()].replace("{}", &said))
        .collect();
    remarks.push(format!("{said}!"));
    remarks
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether a gift's picture has something at a place.
    fn at(gift: &Gift, x: i32, y: i32) -> Option<char> {
        let row = gift.rows.get(usize::try_from(y).ok()?)?;
        let key = *row.as_bytes().get(usize::try_from(x).ok()?)?;
        (key != b'.').then_some(char::from(key))
    }

    #[test]
    fn every_gift_has_the_dark_outline_all_round_it_and_is_lit_from_the_upper_left() {
        let mut lit = 0;
        for gift in GIFTS {
            let (wide, high) = gift.size();
            let (wide, high) = (wide as i32, high as i32);
            for (x, y) in (0..high).flat_map(|y| (0..wide).map(move |x| (x, y))) {
                let Some(key) = at(gift, x, y) else { continue };
                let beside = [(1, 0), (-1, 0), (0, 1), (0, -1)];
                let edge = beside
                    .iter()
                    .any(|(dx, dy)| at(gift, x + dx, y + dy).is_none());
                // What is none of a thing itself has no outline: the steam
                // from the cocoa, and the air the Frisbee flies through.
                let air = match gift.name {
                    "mug of cocoa" => y < 8,
                    "Frisbee" => x < 7,
                    _ => false,
                };
                if edge && !(air && (key == 'w' || key == 'c')) {
                    assert_eq!(colour(key), Some(OUTLINE), "{} at {x},{y}", gift.name);
                }
            }
            // Its upper left half is the lighter.
            let light = |upper: bool| {
                let (mut sum, mut count) = (0u64, 0u64);
                for (x, y) in (0..high).flat_map(|y| (0..wide).map(move |x| (x, y))) {
                    let Some(rgb) = at(gift, x, y).and_then(colour) else {
                        continue;
                    };
                    if rgb != OUTLINE && (x * high + y * wide < wide * high) == upper {
                        sum += rgb.iter().map(|part| u64::from(*part)).sum::<u64>();
                        count += 1;
                    }
                }
                sum as f64 / count.max(1) as f64
            };
            lit += usize::from(light(true) > light(false));
        }
        // (Not all: a robot's feet are red, whatever the light.)
        assert!(lit * 10 >= GIFTS.len() * 8, "{lit} of {}", GIFTS.len());
    }

    #[test]
    fn no_two_gifts_have_the_same_shape() {
        // The pixels two pictures do not share, standing on the same place,
        // against those they have between them.
        let apart = |a: &Gift, b: &Gift| {
            let (mut both, mut one) = (0, 0);
            for y in 0..TALLEST as i32 {
                for x in -(WIDEST as i32)..WIDEST as i32 {
                    let solid = |gift: &Gift| {
                        let (wide, high) = gift.size();
                        at(gift, x + wide as i32 / 2, high as i32 - 1 - y).is_some()
                    };
                    match (solid(a), solid(b)) {
                        (true, true) => both += 1,
                        (false, false) => {}
                        _ => one += 1,
                    }
                }
            }
            f64::from(one) / f64::from(both + one)
        };
        for (index, a) in GIFTS.iter().enumerate() {
            for b in &GIFTS[..index] {
                let apart = apart(a, b);
                assert!(apart > 0.12, "{} and {}: {apart:.2}", a.name, b.name);
            }
        }
    }

    #[test]
    fn there_are_thirty_odd_gifts_and_eight_dog_toys_each_drawn_whole_and_within_bounds() {
        assert!(GIFTS.len() >= 30 + 7);
        let dogs = GIFTS.iter().filter(|gift| gift.kind == Kind::Dog).count();
        assert!(dogs >= 7);
        for (index, gift) in GIFTS.iter().enumerate() {
            let (wide, high) = gift.size();
            assert!((6..=WIDEST).contains(&wide), "{}", gift.name);
            assert!((6..=TALLEST).contains(&high), "{}", gift.name);
            for row in gift.rows {
                assert_eq!(row.len(), wide, "{}: {row}", gift.name);
                assert!(
                    row.chars().all(|c| c == '.' || colour(c).is_some()),
                    "{row}"
                );
            }
            // It stands on its last row, and its first is not empty.
            let solid = |row: &str| row.chars().any(|c| c != '.');
            assert!(
                solid(gift.rows[high - 1]) && solid(gift.rows[0]),
                "{}",
                gift.name
            );
            // No two have the same name, and every one can be asked for
            // by it.
            assert_eq!(named(gift.name), Some(index));
            assert_eq!(named(&(index + 1).to_string()), Some(index));
            assert!(GIFTS[..index].iter().all(|other| other.name != gift.name));
        }
        assert_eq!(GIFTS[0].said(), "A bicycle");
        assert_eq!(
            named("socks").map(|at| GIFTS[at].said()),
            Some("Socks".into())
        );
        assert_eq!(
            named("ice-skate").map(|at| GIFTS[at].said()),
            Some("An ice skate".into())
        );
        assert_eq!(named("nothing"), None);
        assert_eq!(named("0"), None);
    }

    #[test]
    fn every_gift_keeps_its_number_and_its_place_and_new_ones_go_at_the_end() {
        // What the settings file says has been had goes by these numbers,
        // and where each is shown by this order: a gift may be renamed
        // (the jigsaw was), but its number stays, and none is moved,
        // taken out or numbered again. This list only ever grows.
        const KEPT: [(u16, &str); 43] = [
            (1, "bicycle"),
            (2, "teddy bear"),
            (3, "toy train"),
            (4, "rocket"),
            (5, "robot"),
            (6, "kite"),
            (7, "beach ball"),
            (8, "skateboard"),
            (9, "yo-yo"),
            (10, "rubber duck"),
            (11, "toy car"),
            (12, "wooden soldier"),
            (13, "sled"),
            (14, "spinning top"),
            (15, "rocking horse"),
            (16, "toy dinosaur"),
            (17, "jigsaw puzzle"),
            (18, "guitar"),
            (19, "book"),
            (20, "headphones"),
            (21, "game controller"),
            (22, "camera"),
            (23, "telescope"),
            (24, "drum"),
            (25, "paint set"),
            (26, "watch"),
            (27, "snow globe"),
            (28, "jumper"),
            (29, "socks"),
            (30, "scarf"),
            (31, "woolly hat"),
            (32, "mittens"),
            (33, "ice skate"),
            (34, "mug of cocoa"),
            (35, "box of chocolates"),
            (36, "bone"),
            (37, "tennis ball"),
            (38, "rope tug"),
            (39, "squeaky chicken"),
            (40, "Frisbee"),
            (41, "chew ring"),
            (42, "toy squirrel"),
            (43, "squeaky pizza"),
        ];
        assert!(GIFTS.len() >= KEPT.len());
        // (By name too, so that no two can change places: a gift renamed
        // is renamed here as well, its number as it was.)
        for (index, (number, name)) in KEPT.iter().enumerate() {
            assert_eq!((GIFTS[index].number, GIFTS[index].name), (*number, *name));
        }
        for (index, gift) in GIFTS.iter().enumerate() {
            // The gifts have 1 to 255, and no two the same.
            assert!((1..=255).contains(&gift.number), "{}", gift.name);
            assert_eq!(numbered(gift.number), Some(index), "{}", gift.name);
        }
        assert_eq!(
            numbered(17).map(|at| GIFTS[at].said()),
            Some("A jigsaw puzzle".into())
        );
    }

    #[test]
    fn the_flying_disc_is_a_frisbee_now_with_its_capital_and_its_number_as_it_was() {
        let frisbee = named("frisbee").unwrap();
        assert_eq!(named("Frisbee"), Some(frisbee));
        assert_eq!(named("flying disc"), None);
        let gift = &GIFTS[frisbee];
        // (What has been had is kept by number: one had as a flying disc
        // is had as a Frisbee.)
        assert_eq!((gift.number, gift.name, gift.article), (40, "Frisbee", "a"));
        assert_eq!(numbered(40), Some(frisbee));
        assert_eq!(gift.said(), "A Frisbee");
        for dog in [false, true] {
            for line in remarks(frisbee, 3, dog) {
                assert!(line.contains("A Frisbee"), "{line}");
                assert!(!line.to_lowercase().contains("disc"), "{line}");
            }
        }
        // Every other name is in small letters, as in a sentence.
        for other in GIFTS.iter().filter(|other| other.number != 40) {
            assert_eq!(other.name, other.name.to_lowercase());
        }
    }

    #[test]
    fn every_gift_comes_about_as_often_and_a_dog_toy_more_often_with_the_shepherd() {
        let draws = 40_000u64;
        for dog in [false, true] {
            let mut counts = vec![0usize; GIFTS.len()];
            for seed in 0..draws {
                counts[pick(seed.wrapping_mul(0x9e37_79b9), &[], dog, |_| true)] += 1;
            }
            let dogs: usize = (0..GIFTS.len())
                .filter(|at| GIFTS[*at].kind == Kind::Dog)
                .map(|at| counts[at])
                .sum();
            let share = dogs as f64 / draws as f64;
            let toys = GIFTS.iter().filter(|gift| gift.kind == Kind::Dog).count() as f64;
            let others = GIFTS.len() as f64 - toys;
            let weight = if dog { DOGGED } else { 1.0 };
            let expected = toys * weight / (toys * weight + others);
            assert!((share - expected).abs() < 0.02, "{dog}: {share} {expected}");
            for (at, count) in counts.iter().enumerate() {
                let weight = if dog && GIFTS[at].kind == Kind::Dog {
                    DOGGED
                } else {
                    1.0
                };
                let one = draws as f64 * weight / (toys * if dog { DOGGED } else { 1.0 } + others);
                assert!(
                    (*count as f64 - one).abs() < one * 0.25,
                    "{}: {count}",
                    GIFTS[at].name
                );
            }
        }
        // With the pet as itself, about one present in five holds a dog
        // toy; with the shepherd, about two in five.
    }

    #[test]
    fn a_gift_given_lately_is_not_given_again() {
        let mut lately: Vec<usize> = Vec::new();
        for seed in 0..500u64 {
            let next = pick(seed, &lately, seed % 2 == 0, |index| index % 3 == 0);
            let recent = &lately[lately.len().saturating_sub(NOT_AGAIN)..];
            assert!(!recent.contains(&next));
            lately.push(next);
        }
        // The same seed, the same gift.
        let again = || pick(77, &[], false, |_| false);
        assert_eq!(again(), again());
    }

    #[test]
    fn a_gift_not_had_yet_is_three_times_as_likely_as_once_it_was() {
        let draws = 60_000u64;
        for dog in [false, true] {
            let shares = |had: &dyn Fn(usize) -> bool| {
                let mut counts = vec![0f64; GIFTS.len()];
                for seed in 0..draws {
                    counts[pick(seed.wrapping_mul(0x9e37_79b9), &[], dog, had)] += 1.0;
                }
                counts
            };
            // Of every kind of gift some are had and some are not: each is
            // had in one half of it, and not in the other.
            let (even, odd) = (shares(&|at| at % 2 == 0), shares(&|at| at % 2 == 1));
            let sum = |of: &[f64], which: usize| -> f64 {
                (0..GIFTS.len())
                    .filter(|at| at % 2 == which)
                    .map(|at| of[at])
                    .sum()
            };
            let new = sum(&even, 1) * sum(&odd, 0);
            let old = sum(&even, 0) * sum(&odd, 1);
            let ratio = (new / old).sqrt();
            assert!((2.8..=3.2).contains(&ratio), "{dog}: {ratio}");
            // With all of them had it is as with none.
            let (all, none) = (shares(&|_| true), shares(&|_| false));
            assert_eq!(all, none, "{dog}");
        }
    }

    #[test]
    fn the_pet_has_a_line_for_every_kind_with_the_gift_named_in_it() {
        for (at, gift) in GIFTS.iter().enumerate() {
            for dog in [false, true] {
                let said = remarks(at, 5, dog);
                assert!(said.len() >= 3);
                assert!(
                    said.iter().all(|line| line.contains(&gift.said())),
                    "{said:?}"
                );
                assert_eq!(said.last(), Some(&format!("{}!", gift.said())));
            }
        }
        // A dog toy delights the shepherd.
        let bone = named("bone").unwrap();
        assert!(lines(Kind::Dog, true).len() >= 4);
        assert_ne!(remarks(bone, 1, true), remarks(bone, 1, false));
    }
}
