//! What is had at Valentine's: ten candy hearts, eight chocolates, ten
//! things from the baker's, and two that there are only for a day: the pet's
//! valentine and the half-price cookie. Which kind a parcel has in it goes by
//! the parcel (`holds`); which of that kind it is, is settled by chance as it
//! is opened (`pick`): none of the last few, one not had yet rather than one
//! had, and a few of them only seldom.
//!
//! How much of it is had in a season was worked out with the visits' own
//! timetables (see the tests of `callers`): with the app open eight hours on
//! each working day, by somebody who opens every second one they are let go,
//! some twenty-six of the thirty, and by somebody who opens nearly all of it
//! and also clicks on whoever flies by, some twenty-eight. All thirty is luck,
//! about one season in fourteen even then; what is wanting comes more often the
//! next year.

mod art;

use super::{THE_DAY_AFTER, chance, parcels::Parcel};

/// Which kind of thing it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    /// A heart of sugar with a word on it.
    Candy,
    Chocolate,
    Baker,
    /// The pet's valentine, and the half-price cookie: each only on its day.
    Card,
    HalfPrice,
}

/// One of them.
pub struct Sweet {
    /// Its number, by which the settings file keeps that it has been had (see
    /// `config::achievements`): given once, and never changed nor given to
    /// another.
    pub number: u16,
    /// What it is called: a candy heart by what it says, and the pet's
    /// valentine after Pixel (see `called`).
    pub name: &'static str,
    pub sort: Sort,
    /// Whether it comes only seldom.
    pub rare: bool,
    /// What the pet says of it: as itself, and as the shepherd.
    says: &'static str,
    barks: &'static str,
    /// Its picture, as a gift's is and no larger (see `gift::Gift::rows`), in
    /// the colours of `valentine::art`.
    rows: &'static [&'static str],
}

const fn sweet(
    number: u16,
    name: &'static str,
    sort: Sort,
    (says, barks): (&'static str, &'static str),
    rows: &'static [&'static str],
) -> Sweet {
    Sweet {
        number,
        name,
        sort,
        rare: false,
        says,
        barks,
        rows,
    }
}

/// The same, that comes only seldom.
const fn rare(sweet: Sweet) -> Sweet {
    Sweet {
        rare: true,
        ..sweet
    }
}

/// Every one there is, in the order they are shown in the settings: a new
/// one goes at the end with the next number, and none is moved or taken out.
pub const SWEETS: &[Sweet] = &[
    sweet(
        1,
        "LGTM",
        Sort::Candy,
        ("Reviewed with the heart.", "*approves with a paw*"),
        art::LGTM,
    ),
    sweet(
        2,
        "MERGE ME",
        Sort::Candy,
        ("No conflicts, I hope.", "I’d merge with the sofa."),
        art::MERGE_ME,
    ),
    rare(sweet(
        3,
        "0 BUGS",
        Sort::Candy,
        ("Famous last words.", "I ate them. *burp*"),
        art::NO_BUGS,
    )),
    sweet(
        4,
        "SHIP IT",
        Sort::Candy,
        ("It’s Friday somewhere.", "A ship! Can I come?"),
        art::SHIP_IT,
    ),
    sweet(
        5,
        "+1",
        Sort::Candy,
        ("Make that two of us.", "+1 for walks!"),
        art::PLUS_ONE,
    ),
    sweet(
        6,
        "NO NITS",
        Sort::Candy,
        ("Not even that comma?", "True. I had a bath."),
        art::NO_NITS,
    ),
    sweet(
        7,
        "HUG ME",
        Sort::Candy,
        ("My arms are short. Come here.", "*leans on you*"),
        art::HUG_ME,
    ),
    sweet(
        8,
        "BE MINE",
        Sort::Candy,
        ("It says so to everyone.", "The ball? Yes please."),
        art::BE_MINE,
    ),
    sweet(
        9,
        "YOU ROCK",
        Sort::Candy,
        ("You do. It’s in writing.", "You throw well, too."),
        art::YOU_ROCK,
    ),
    rare(sweet(
        10,
        "XOXO",
        Sort::Candy,
        ("Two hugs, two kisses.", "Lick, lick. Same thing."),
        art::XOXO,
    )),
    sweet(
        11,
        "truffle",
        Sort::Chocolate,
        ("Gone in one, as intended.", "Chocolate. I only look."),
        art::TRUFFLE,
    ),
    sweet(
        12,
        "caramel",
        Sort::Chocolate,
        ("The keys will stick now.", "Chocolate? All yours."),
        art::CARAMEL,
    ),
    sweet(
        13,
        "hazelnut praline",
        Sort::Chocolate,
        ("A nut in a nice coat.", "Not for dogs. Or squirrels."),
        art::HAZELNUT_PRALINE,
    ),
    rare(sweet(
        14,
        "white chocolate shell",
        Sort::Chocolate,
        ("Hold it to your ear.", "The sea! No? Chocolate. Oh."),
        art::WHITE_CHOCOLATE_SHELL,
    )),
    sweet(
        15,
        "cherry cordial",
        Sort::Chocolate,
        ("Careful, it runs.", "It runs? I don’t chase that."),
        art::CHERRY_CORDIAL,
    ),
    sweet(
        16,
        "coffee cream",
        Sort::Chocolate,
        (
            "That one counts as a break.",
            "Coffee and chocolate? No, no.",
        ),
        art::COFFEE_CREAM,
    ),
    sweet(
        17,
        "chocolate heart",
        Sort::Chocolate,
        ("It melts. Hurry.", "A heart. You have this one."),
        art::CHOCOLATE_HEART,
    ),
    rare(sweet(
        18,
        "dipped strawberry",
        Sort::Chocolate,
        ("Fruit. So it’s healthy.", "Only the red half for me."),
        art::DIPPED_STRAWBERRY,
    )),
    sweet(
        19,
        "iced heart cookie",
        Sort::Baker,
        ("All icing, no regrets.", "*licks the icing first*"),
        art::ICED_HEART_COOKIE,
    ),
    sweet(
        20,
        "jam window cookie",
        Sort::Baker,
        ("A window full of jam.", "I saw you through the jam."),
        art::JAM_WINDOW_COOKIE,
    ),
    sweet(
        21,
        "macaron",
        Sort::Baker,
        ("Crisp, soft, gone.", "A ball that sat down."),
        art::MACARON,
    ),
    sweet(
        22,
        "striped lollipop",
        Sort::Baker,
        ("You keep the stick.", "A stick! You keep the rest."),
        art::STRIPED_LOLLIPOP,
    ),
    sweet(
        23,
        "cupcake",
        Sort::Baker,
        ("A muffin in its best suit.", "*icing on the nose*"),
        art::CUPCAKE,
    ),
    sweet(
        24,
        "sprinkled doughnut",
        Sort::Baker,
        ("A zero, with sprinkles.", "A ring! That you can eat!"),
        art::SPRINKLED_DOUGHNUT,
    ),
    rare(sweet(
        25,
        "fortune cookie",
        Sort::Baker,
        ("It says: commit often.", "It says: walk, and soon."),
        art::FORTUNE_COOKIE,
    )),
    sweet(
        26,
        "jam tart",
        Sort::Baker,
        ("Woven, and it doesn’t leak.", "*jam on the whiskers*"),
        art::JAM_TART,
    ),
    sweet(
        27,
        "gummy hearts",
        Sort::Baker,
        ("Three. I counted for you.", "*chews* *still chews*"),
        art::GUMMY_HEARTS,
    ),
    rare(sweet(
        28,
        "heart waffle",
        Sort::Baker,
        ("Syrup in every square.", "Second breakfast!"),
        art::HEART_WAFFLE,
    )),
    sweet(
        29,
        "Pixel’s valentine",
        Sort::Card,
        ("I made it myself. For you.", "I drew it. With my paw."),
        art::CARD,
    ),
    sweet(
        30,
        "half-price cookie",
        Sort::HalfPrice,
        ("Half price, whole cookie.", "Half off? It wasn’t me."),
        art::HALF_PRICE_COOKIE,
    ),
];

/// How many of those had last of a kind do not come again yet.
pub const NOT_AGAIN: usize = 3;
/// How many times as likely one not had yet is as one had; and one that comes
/// only seldom, as one that does not.
const NOT_HAD: f64 = 3.0;
const SELDOM: f64 = 0.025;
/// How often the pet has something to say of one.
const REMARKS: f64 = 0.5;

impl Sweet {
    /// What it is called, by who the pet is that it came from: only its own
    /// valentine is called after it.
    pub fn called(&self, dog: bool) -> &'static str {
        if dog && self.sort == Sort::Card {
            "Cosmo’s valentine"
        } else {
            self.name
        }
    }

    /// Its picture, by the same: it is on its own valentine.
    pub fn rows(&self, dog: bool) -> &'static [&'static str] {
        if dog && self.sort == Sort::Card {
            art::CARD_BY_THE_SHEPHERD
        } else {
            self.rows
        }
    }
}

/// Which kind of thing a parcel has in it.
pub fn holds(parcel: Parcel) -> Sort {
    match parcel {
        Parcel::Arrow | Parcel::Letter => Sort::Candy,
        Parcel::Box => Sort::Chocolate,
        Parcel::Bag => Sort::Baker,
        Parcel::Card => Sort::Card,
    }
}

/// The place in `SWEETS` of the one there is of a kind.
fn only(sort: Sort) -> usize {
    let mut each = SWEETS.iter();
    each.position(|sweet| sweet.sort == sort).unwrap_or(0)
}

/// Where the pet's valentine and the half-price cookie are in `SWEETS`.
pub fn card() -> usize {
    only(Sort::Card)
}

pub fn half_price() -> usize {
    only(Sort::HalfPrice)
}

/// Which of a kind comes, from a seed: any that is not among `lately` (those
/// had last, the newest last; only the last `NOT_AGAIN` of that kind count),
/// one not `had` yet `NOT_HAD` times as likely as one had.
pub fn pick(seed: u64, sort: Sort, lately: &[usize], had: impl Fn(usize) -> bool) -> usize {
    let own = lately.iter().filter(|index| SWEETS[**index].sort == sort);
    let shut: Vec<usize> = own.rev().take(NOT_AGAIN).copied().collect();
    let weight = |index: usize| {
        let sweet = &SWEETS[index];
        if sweet.sort != sort || shut.contains(&index) {
            return 0.0;
        }
        let new = if had(index) { 1.0 } else { NOT_HAD };
        new * if sweet.rare { SELDOM } else { 1.0 }
    };
    if sort == Sort::Card || sort == Sort::HalfPrice {
        return only(sort);
    }
    crate::santa::gift::weighed(SWEETS.len(), chance(seed, 0, 0x5eef), weight)
}

/// What a parcel has in it that is opened on that day of the season, if it is
/// one. That is one thing; on the day after the day itself, when all of it is
/// at half price, it is two, not the same twice, and one of them the
/// half-price cookie in the first of them (`halved`: it has been, today).
pub fn contents(
    seed: u64,
    parcel: Parcel,
    day: Option<u32>,
    halved: bool,
    lately: &[usize],
    had: impl Fn(usize) -> bool,
) -> Vec<usize> {
    let sort = holds(parcel);
    let first = pick(seed, sort, lately, &had);
    if day != Some(THE_DAY_AFTER) || sort == Sort::Card {
        return vec![first];
    }
    if !halved {
        return vec![half_price(), first];
    }
    let mut after = lately.to_vec();
    after.push(first);
    vec![first, pick(!seed, sort, &after, had)]
}

/// What the pet says of one that was opened, if it says anything: now and
/// then its line for it. Of its own valentine it always does, and the
/// shepherd (`dog`) of a chocolate, which he leaves alone.
pub fn remark(index: usize, seed: u64, dog: bool) -> Option<&'static str> {
    let sweet = &SWEETS[index % SWEETS.len()];
    let always = sweet.sort == Sort::Card || dog && sweet.sort == Sort::Chocolate;
    let speaks = always || chance(seed, 0, 0x5a1e) < REMARKS;
    speaks.then_some(if dog { sweet.barks } else { sweet.says })
}

/// One by its place in `SWEETS` counted from one, or its name (with dashes for
/// spaces, in any case), for tests.
pub fn named(text: &str) -> Option<usize> {
    if let Ok(number) = text.parse::<usize>()
        && !text.starts_with('+')
    {
        return (1..=SWEETS.len()).contains(&number).then(|| number - 1);
    }
    let mut each = SWEETS.iter();
    each.position(|sweet| step_name(sweet) == text.to_lowercase())
}

/// Its name as a test's step has it, and `dump`: "jam-tart".
pub fn step_name(sweet: &Sweet) -> String {
    sweet.name.replace(' ', "-").replace('’', "").to_lowercase()
}

#[cfg(test)]
mod tests;
