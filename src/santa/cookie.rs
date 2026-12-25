//! Christmas cookies. On about one flight in four the sleigh lets a cookie
//! go, on Christmas Eve and Christmas Day on about one in three, besides the
//! present it lets go or does not: the two are settled apart, and nothing
//! about the presents is any different for there being cookies.
//!
//! A cookie does all that a present does until it is clicked, by the same
//! means (see `present`): it floats or lands, keeps off the same things, stays
//! where it stopped, and is gone after thirty-two minutes. It is smaller, its glow
//! is fainter and warm, and it gives way: a present comes to rest where it
//! would if there were no cookies, and a cookie there moves over. Clicked, it
//! is eaten in three bites, and then its name comes up (see `eating`).
//!
//! It leaves the sleigh at another moment than the present of the same flight
//! would, a second before or after it at the least (`Drop`). Which cookie it
//! is, is settled as it leaves (`pick`): not one of the last few, and one not
//! had yet rather than one had.

mod art;
pub mod eating;

use super::{CROSSING, chance, present};

/// One cookie.
pub struct Cookie {
    /// Its number among the cookies, by which the settings file keeps that
    /// it has been had (see `config::achievements`): given once, and never
    /// changed nor given to another.
    pub number: u16,
    /// What it is called, in small letters but for a name of its own.
    pub name: &'static str,
    /// Whether there is chocolate in it, which is not for dogs.
    pub chocolate: bool,
    /// What the pet says of it: as itself, and as the shepherd.
    says: &'static str,
    barks: &'static str,
    /// Its picture, as a gift's is (see `gift::Gift::rows`), in the gifts'
    /// colours, at most `WIDEST` across and `TALLEST` high.
    pub rows: &'static [&'static str],
}

/// How large a cookie's picture may be, in its pixels, which are as large as
/// a present's.
pub const WIDEST: usize = 22;
pub const TALLEST: usize = 20;

const fn cookie(
    number: u16,
    name: &'static str,
    (says, barks): (&'static str, &'static str),
    rows: &'static [&'static str],
) -> Cookie {
    Cookie {
        number,
        name,
        chocolate: false,
        says,
        barks,
        rows,
    }
}

/// The same, with chocolate in it.
const fn chocolate(cookie: Cookie) -> Cookie {
    Cookie {
        chocolate: true,
        ..cookie
    }
}

/// Every cookie there is, in the order they are shown in the settings: a new
/// one goes at the end with the next number, and none is moved or taken out.
pub const COOKIES: &[Cookie] = &[
    cookie(
        1,
        "gingerbread man",
        ("Head first or feet first?", "He didn’t run far!"),
        art::GINGERBREAD_MAN,
    ),
    cookie(
        2,
        "gingerbread house",
        ("There goes the roof.", "*sniffs the chimney*"),
        art::GINGERBREAD_HOUSE,
    ),
    cookie(
        3,
        "iced star",
        ("A star! Make a wish.", "I’d fetch that one."),
        art::ICED_STAR,
    ),
    cookie(
        4,
        "Christmas tree",
        ("Down comes the tree.", "A tree! *behaves*"),
        art::TREE,
    ),
    cookie(
        5,
        "candy cane",
        ("By hook or by crook.", "That stick is bent."),
        art::CANDY_CANE,
    ),
    cookie(
        6,
        "snowflake",
        ("No two taste alike.", "Snow! With crumbs!"),
        art::SNOWFLAKE,
    ),
    cookie(
        7,
        "bell",
        ("More crunch than ding.", "*head tilt* The door?"),
        art::BELL,
    ),
    cookie(
        8,
        "stocking",
        ("Stuffed. Now you are too.", "A sock! For eating!"),
        art::STOCKING,
    ),
    cookie(
        9,
        "mitten",
        ("One hand is cold now.", "I steal those, you know."),
        art::MITTEN,
    ),
    cookie(
        10,
        "reindeer",
        ("Don’t tell the sleigh.", "He smelled friendly."),
        art::REINDEER,
    ),
    cookie(
        11,
        "snowman",
        ("At least he didn’t melt.", "I barked at him first."),
        art::SNOWMAN,
    ),
    cookie(
        12,
        "holly leaf",
        ("The one holly to eat.", "Not prickly! *sniff*"),
        art::HOLLY,
    ),
    cookie(
        13,
        "Linzer star",
        ("A window full of jam.", "*licks up the sugar*"),
        art::LINZER,
    ),
    cookie(
        14,
        "jam thumbprint",
        ("Whose thumb was it?", "Paw prints work too."),
        art::THUMBPRINT,
    ),
    chocolate(cookie(
        15,
        "chocolate crinkle",
        ("Sugar on the keys now.", "Chocolate. Not for dogs."),
        art::CRINKLE,
    )),
    cookie(
        16,
        "peppermint pinwheel",
        ("Round and round, gone.", "*dizzy* Minty!"),
        art::PINWHEEL,
    ),
    chocolate(cookie(
        17,
        "chocolate chip cookie",
        ("A classic. No notes.", "Chocolate? All yours."),
        art::CHOCOLATE_CHIP,
    )),
    cookie(
        18,
        "stained glass",
        ("You ate the view.", "I saw you through it!"),
        art::STAINED_GLASS,
    ),
    cookie(
        19,
        "shortbread finger",
        ("Goes well with tea.", "A very good stick."),
        art::SHORTBREAD,
    ),
    cookie(
        20,
        "cinnamon star",
        ("Smells like December.", "*sneezes* Cinnamon!"),
        art::CINNAMON_STAR,
    ),
    cookie(
        21,
        "spritz wreath",
        ("Off the door it came.", "A ring! Throw it!"),
        art::WREATH,
    ),
    cookie(
        22,
        "Santa hat",
        ("He has a spare, I’m sure.", "I’d look good in that."),
        art::SANTA_HAT,
    ),
    cookie(
        23,
        "bauble",
        ("One fewer for the tree.", "A ball! A crunchy ball!"),
        art::BAUBLE,
    ),
    chocolate(cookie(
        24,
        "checkerboard",
        ("Checkmate.", "The dark bits aren’t for me."),
        art::CHECKERBOARD,
    )),
];

/// How many flights in each one let a cookie go, and how many on Christmas
/// Eve and Christmas Day.
const SHARE: f64 = 1.0 / 4.0;
const SHARE_AT_BEST: f64 = 1.0 / 3.0;
/// How far from the moment the flight's present would leave the cookie does,
/// in seconds: a little more than the second they are to be apart.
const APART: f32 = 1.1;

/// A cookie a flight lets go: when, and where to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drop {
    /// How far along its way the sleigh is then, from 0 to 1.
    pub along: f32,
    /// Whether it floats or lands, and where it aims.
    pub aim: present::Aim,
    /// What which cookie it is, is drawn from (see `pick`).
    pub seed: u64,
}

impl Drop {
    /// The cookie a flight lets go, if it lets one go: by the hour it goes by
    /// and which of the hour's it is (see `Santa::flight_of`), and whether it
    /// is one of the Eve's or the Day's.
    pub fn of(seed: u64, flight: (i64, usize), best: bool) -> Option<Drop> {
        let share = if best { SHARE_AT_BEST } else { SHARE };
        (drawn(seed, flight, 0) < share).then(|| Self::sure(seed, flight))
    }

    /// The cookie it would let go, whether or not it does.
    pub fn sure(seed: u64, (hour, which): (i64, usize)) -> Drop {
        let draw = |of: u64| drawn(seed, (hour, which), of);
        // Anywhere a present may leave, but for the moments about the one
        // this flight's own does (or would, if it were caught or not).
        let (from, to) = present::LETS_GO;
        let own = present::Drop::sure(seed, hour, which).along;
        let gap = APART / CROSSING.as_secs_f32();
        let before = (own - gap - from).max(0.0);
        let after = (to - own - gap).max(0.0);
        let at = draw(1) as f32 * (before + after);
        Drop {
            along: if at < before {
                from + at
            } else {
                own + gap + at - before
            },
            aim: present::Aim {
                floats: draw(2) >= present::LANDS,
                on: draw(3) as f32,
                down: draw(4) as f32,
            },
            seed: draw(5).to_bits(),
        }
    }
}

/// A number from 0 to 1 for one thing about a flight's cookie: none that
/// anything about its present is worked out from.
fn drawn(seed: u64, (hour, which): (i64, usize), of: u64) -> f64 {
    chance(seed, hour, 0xc0_0000 + 8 * which as u64 + of)
}

/// How many of the cookies let go last do not come again yet.
pub const NOT_AGAIN: usize = 6;
/// How many times as likely one not had yet is as one had.
const NOT_HAD: f64 = 3.0;

/// Which cookie comes, from a seed: any that is not among `lately` (those let
/// go last, the newest last; only the last `NOT_AGAIN` count), one not `had`
/// yet `NOT_HAD` times as likely as one had.
pub fn pick(seed: u64, lately: &[usize], had: impl Fn(usize) -> bool) -> usize {
    let shut = &lately[lately.len().saturating_sub(NOT_AGAIN)..];
    let weight = |index: usize| match (shut.contains(&index), had(index)) {
        (true, _) => 0.0,
        (false, true) => 1.0,
        (false, false) => NOT_HAD,
    };
    super::gift::weighed(COOKIES.len(), chance(seed, 0, 0xc00c), weight)
}

/// How often the pet has something to say of a cookie.
const REMARKS: f64 = 0.4;

/// What the pet says of a cookie that was eaten, if it says anything: now and
/// then its line for it. The shepherd (`dog`) leaves one with chocolate in it
/// alone, and always says so.
pub fn remark(cookie: usize, seed: u64, dog: bool) -> Option<&'static str> {
    let cookie = &COOKIES[cookie % COOKIES.len()];
    let speaks = dog && cookie.chocolate || chance(seed, 0, 0x5a1e) < REMARKS;
    speaks.then_some(if dog { cookie.barks } else { cookie.says })
}

/// A cookie by its place in `COOKIES` counted from one, or its name (with
/// dashes for spaces, in any case), for tests.
pub fn named(text: &str) -> Option<usize> {
    if let Ok(number) = text.parse::<usize>() {
        return (1..=COOKIES.len()).contains(&number).then(|| number - 1);
    }
    let plain = |text: &str| text.replace(['-', '_'], " ").to_lowercase();
    let same = |cookie: &Cookie| plain(cookie.name) == plain(text);
    COOKIES.iter().position(same)
}

/// Its name as a test's step has it, and `dump`: "gingerbread-man".
pub fn step_name(cookie: usize) -> String {
    let name = COOKIES[cookie % COOKIES.len()].name;
    name.replace(' ', "-").to_lowercase()
}

#[cfg(test)]
mod tests;
