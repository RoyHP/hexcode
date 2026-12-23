//! Valentine's, from the first of February to the fifteenth (see
//! `season`): what the window is dressed up with, and who comes by.
//!
//! There are two looks to choose from in the settings. With the one, paper
//! hearts hang on a string along the top of the window (`strand`) and a
//! flower box stands under the sessions' windows (`planter`); with the
//! other a rose climbs along the top and down both sides (`vine`), and
//! some of its petals lie along the bottom (`petals`). In both a few
//! petals drift down behind everything now and then (`petals`), and the
//! pet wears something of the look's (`pet::costume`).
//!
//! What grows does so by the day: a rose more in the box each day, the
//! vine a little longer, until all of it is in flower on the fourteenth;
//! and on the fifteenth the petals are on the ground. So all of it is
//! worked out from the look, the day and the size of the window and from
//! nothing else, and each picture is made once a day at the most.
//!
//! None of it is ever over a session's window, nor over anything that is
//! read or clicked: what hangs keeps clear of all there is along the top,
//! as the winter's lights do, and what stands has the strip under the
//! windows, where there is room for it, or is not there.

pub mod art;
pub mod callers;
mod canvas;
pub mod parcels;
pub mod petals;
pub mod planter;
pub mod strand;
pub mod sweets;
pub mod vine;

pub use canvas::{Canvas, colour};

/// The day itself, and the day after it, the last: which days of the
/// season they are.
pub const THE_DAY: u32 = 14;
pub const THE_DAY_AFTER: u32 = 15;

/// How the window is dressed up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    /// Paper hearts on a string, and a flower box.
    #[default]
    Hearts,
    /// A climbing rose.
    Roses,
}

impl Look {
    pub const ALL: [Look; 2] = [Look::Hearts, Look::Roses];

    /// What it is called in the settings file.
    pub fn key(self) -> &'static str {
        match self {
            Look::Hearts => "hearts",
            Look::Roses => "roses",
        }
    }

    /// And in the settings.
    pub fn title(self) -> &'static str {
        match self {
            Look::Hearts => "paper hearts",
            Look::Roses => "climbing roses",
        }
    }

    pub fn named(key: &str) -> Option<Look> {
        Look::ALL.into_iter().find(|look| look.key() == key)
    }

    /// The next one, or the one before (there are two).
    pub fn other(self) -> Look {
        match self {
            Look::Hearts => Look::Roses,
            Look::Roses => Look::Hearts,
        }
    }
}

/// How many of the fourteen that come one a day are there on a day of the
/// season, and whether they have dropped their petals.
fn grown(day: u32) -> (u32, bool) {
    (day.min(THE_DAY), day >= THE_DAY_AFTER)
}

/// A number from 0 to 1 that looks like chance but is always the same for
/// a seed, a count and what it is for.
pub fn chance(seed: u64, count: u64, salt: u64) -> f64 {
    let mut n = count.wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ seed.rotate_left(31)
        ^ salt.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ (n >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ (n >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((n ^ (n >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_look_has_a_name_of_its_own_in_the_file_and_in_the_settings() {
        for look in Look::ALL {
            assert_eq!(Look::named(look.key()), Some(look));
            assert_ne!(look.other(), look);
            assert_eq!(look.other().other(), look);
            assert_ne!(look.title(), look.other().title());
        }
        assert_eq!(Look::named("lace"), None);
        assert_eq!(Look::default(), Look::Hearts);
    }

    #[test]
    fn there_is_one_more_each_day_until_the_day_itself() {
        let there: Vec<u32> = (1..=14).map(|day| grown(day).0).collect();
        assert_eq!(there, (1..=14).collect::<Vec<_>>());
        assert!((1..=14).all(|day| !grown(day).1));
        assert_eq!(grown(THE_DAY_AFTER), (14, true));
    }
}
