//! What is let go at Valentine's with something in it: the letter on Cupid's
//! arrow and the pigeon's own, with a candy heart in either; the heart-shaped
//! box, with a chocolate; the bag that comes down when the balloon is burst,
//! with something from the baker's; and the pet's letter, with its valentine
//! (see `sweets`).
//!
//! They are presents. How one floats or lands, where it comes to rest and
//! what it keeps off, how it wiggles and glows, how long it waits and how it
//! opens is all the presents' own code (see `santa::present` and
//! `santa::gift::opening`), to which a parcel is one more design. What is here
//! is only what one looks like, shut and open.

mod art;

use super::colour;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parcel {
    /// A letter on Cupid's arrow.
    Arrow,
    /// The letter the pigeon brings.
    Letter,
    /// A heart-shaped box.
    Box,
    /// The balloon's bag.
    Bag,
    /// The letter the pet's valentine is in.
    Card,
}

/// How many there are.
pub const PARCELS: usize = 5;

/// The room one is drawn in at the most, in its pixels, which are as large
/// as a present's: it stands in the middle of the last row.
pub const WIDEST: usize = 32;
pub const TALLEST: usize = 30;

impl Parcel {
    pub const ALL: [Parcel; PARCELS] = [
        Parcel::Arrow,
        Parcel::Letter,
        Parcel::Box,
        Parcel::Bag,
        Parcel::Card,
    ];

    pub fn place(self) -> usize {
        Parcel::ALL.iter().position(|it| *it == self).unwrap_or(0)
    }

    pub fn name(self) -> &'static str {
        match self {
            Parcel::Arrow => "arrow",
            Parcel::Letter => "letter",
            Parcel::Box => "box",
            Parcel::Bag => "bag",
            Parcel::Card => "card",
        }
    }

    pub fn named(name: &str) -> Option<Parcel> {
        Parcel::ALL.into_iter().find(|it| it.name() == name)
    }

    /// Its picture as it lies there.
    pub fn rows(self) -> &'static [&'static str] {
        match self {
            Parcel::Arrow => art::ARROW,
            Parcel::Letter => art::LETTER,
            Parcel::Box => art::BOX,
            Parcel::Bag => art::BAG,
            Parcel::Card => art::CARD,
        }
    }

    /// As it is once it has been opened, standing where it stood: that may be
    /// taller than it was, a letter having its flap up.
    pub fn open(self) -> &'static [&'static str] {
        match self {
            Parcel::Arrow => art::ARROW_OPEN,
            Parcel::Letter => art::LETTER_OPEN,
            Parcel::Box => art::BOX_OPEN,
            Parcel::Bag => art::BAG,
            Parcel::Card => art::CARD_OPEN,
        }
    }

    /// What comes off it as it opens, and flies away.
    pub fn off(self) -> Option<&'static [&'static str]> {
        match self {
            Parcel::Arrow => Some(art::ARROW_OFF),
            Parcel::Box => Some(art::BOX_OFF),
            Parcel::Letter | Parcel::Bag | Parcel::Card => None,
        }
    }

    /// How far over its foot the edge is that what is in it comes out over,
    /// and how wide it is there; and how far to the right of its middle that
    /// is.
    pub fn mouth(self) -> (i32, i32, i32) {
        match self {
            Parcel::Arrow => (10, 11, 6),
            Parcel::Letter | Parcel::Card => (20, 18, 0),
            Parcel::Box => (15, 20, 0),
            Parcel::Bag => (19, 16, 0),
        }
    }

    /// Whether it lies on its back, so that what is in it comes out of it
    /// towards whoever looks, not up over an edge.
    pub fn flat(self) -> bool {
        self == Parcel::Box
    }

    /// The colour of the light it gives.
    pub fn glow(self) -> [u8; 3] {
        let key = match self {
            Parcel::Arrow | Parcel::Letter => b'R',
            Parcel::Box => b'H',
            Parcel::Bag => b'P',
            Parcel::Card => b'r',
        };
        colour(key).unwrap_or([0xff; 3])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::santa::present;

    #[test]
    fn each_is_drawn_in_the_palette_and_stands_on_its_last_row_in_its_room() {
        for parcel in Parcel::ALL {
            assert_eq!(Parcel::ALL[parcel.place()], parcel);
            assert_eq!(Parcel::named(parcel.name()), Some(parcel));
            let wide = parcel.rows()[0].len();
            let all = [Some(parcel.rows()), Some(parcel.open()), parcel.off()];
            for rows in all.into_iter().flatten() {
                assert!(rows.iter().all(|row| row.len() == wide), "{parcel:?}");
                let keys = rows.iter().flat_map(|row| row.bytes());
                for key in keys.filter(|key| *key != b'.') {
                    assert!(colour(key).is_some(), "{parcel:?} {key}");
                }
            }
            assert!(wide <= WIDEST && parcel.rows().len() <= TALLEST);
            for rows in [parcel.rows(), parcel.open()] {
                let foot = rows.last().unwrap();
                assert!(foot.bytes().any(|key| key != b'.'), "{parcel:?}");
            }
            // As a present draws it, it is all there: taller than a present, on
            // the last row of its picture, in the middle.
            let design = present::of_parcel(parcel);
            assert_eq!(present::parcel_of(design), Some(parcel));
            let (rgba, high) = (
                present::picture(design, present::Shown::Whole),
                present::height(design),
            );
            assert_eq!(rgba.len(), present::WIDTH * high * 4);
            let (across, down) = (
                (WIDEST - wide) / 2 + (present::WIDTH - WIDEST) / 2,
                high - parcel.rows().len(),
            );
            let mut drawn = 0;
            for (y, row) in parcel.rows().iter().enumerate() {
                for (x, key) in row.bytes().enumerate() {
                    let at = ((y + down) * present::WIDTH + x + across) * 4;
                    let px = [rgba[at], rgba[at + 1], rgba[at + 2]];
                    assert_eq!(colour(key), (rgba[at + 3] != 0).then_some(px));
                    drawn += usize::from(key != b'.');
                }
            }
            let solid = rgba.as_chunks::<4>().0.iter().filter(|px| px[3] != 0);
            assert_eq!(solid.count(), drawn, "{parcel:?}");
            // The edge what is in it comes out over is the open one's.
            let (up, wide, _) = parcel.mouth();
            assert!((up as usize) < parcel.open().len() && wide <= WIDEST as i32);
        }
    }

    #[test]
    fn what_comes_out_of_a_letter_is_cut_where_its_pocket_begins() {
        // Its last row that shows has the dark inside of the letter about it, and
        // the pocket's front is right under that: it comes out of the
        // letter, not from behind it.
        for parcel in [Parcel::Arrow, Parcel::Letter, Parcel::Card] {
            let (up, _, aside) = parcel.mouth();
            let rows = parcel.open();
            let last = rows.len() - up as usize;
            let middle = (rows[0].len() as i32 / 2 + aside) as usize;
            let cell = |row: usize| rows[row].as_bytes()[middle];
            assert_eq!(cell(last), b'p', "{parcel:?}");
            assert!(
                (last + 1..=last + 2).any(|row| cell(row) == b'w'),
                "{parcel:?}"
            );
        }
    }
}
