//! What the pet wears for Valentine's: with the paper hearts a red band with
//! two hearts on springs, with the climbing roses a crown of them, and on
//! the day itself a pair of wings as well. As with the winter's hat, none
//! of it is part of any frame: it is put on each, wherever the head is in
//! that one. On the head it is in front; above and beside it, it is behind
//! whatever the frame has there (a heart, a "!", an arm thrown up); and the
//! wings are behind all of the pet.
//!
//! In the frames in which it leaps there is not the room above its head for
//! the springs at their full length, and they are squeezed: some of their
//! rows are left out, and the hearts are there all the same.

use super::{HEIGHT, Skin, WIDTH, head};
use crate::valentine::{self, Look, art};

/// What it wears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Costume {
    /// How the window is dressed up, and which day of the season it is.
    pub look: Look,
    pub day: u32,
}

impl Costume {
    /// Whether it has its wings: on the day itself.
    fn wings(&self) -> bool {
        self.day == valentine::THE_DAY
    }
}

/// How a thing is worn: its rows, how far above the row the head is found
/// by its first row is, and which of its rows are springs (from the first
/// that may be left out).
struct Worn {
    rows: &'static [&'static str],
    above: i32,
    springs: std::ops::Range<usize>,
}

/// The head of Pixel is found by its top row, the shepherd's by his ear
/// tips (see `head`).
fn on_the_head(skin: Skin, look: Look) -> Worn {
    let (rows, above, springs) = match (skin, look) {
        (Skin::Pixel, Look::Hearts) => (art::SPRINGS, 6, 5..6),
        (Skin::Pixel, Look::Roses) => (art::CROWN, 5, 0..0),
        (Skin::Shepherd, Look::Hearts) => (art::DOG_SPRINGS, 6, 5..10),
        (Skin::Shepherd, Look::Roses) => (art::DOG_CROWN, -1, 0..0),
    };
    Worn {
        rows,
        above,
        springs,
    }
}

/// How far below the row the head is found by the wings begin.
fn wings_below(skin: Skin) -> i32 {
    match skin {
        Skin::Pixel => 2,
        Skin::Shepherd => 9,
    }
}

/// The character of a thing at a column and row of its own.
fn at(rows: &[&str], x: isize, y: i32) -> u8 {
    let row = usize::try_from(y).ok().and_then(|y| rows.get(y));
    row.zip(usize::try_from(x).ok())
        .and_then(|(row, x)| row.as_bytes().get(x).copied())
        .unwrap_or(b'.')
}

/// What there is at an art pixel of a frame facing right that has `drawn`
/// there: the colour of what is worn, if that is what shows; none if it is
/// the frame's own, or nothing.
pub(super) fn colour(
    skin: Skin,
    frame: usize,
    costume: Costume,
    drawn: u8,
    (x, y): (usize, usize),
) -> Option<[u8; 3]> {
    if x >= WIDTH || y >= HEIGHT {
        return None;
    }
    let head = head(skin, frame)?;
    let across = x as isize - head.shift;
    let worn = on_the_head(skin, costume.look);
    // (As many of the springs' rows as there is no room for are left out.)
    let down = y as i32 - head.top as i32 + worn.above;
    let wanting = (worn.above - head.top as i32).max(0);
    let left_out = wanting.min(worn.springs.len() as i32);
    let down = if down - left_out < worn.springs.start as i32 {
        down - left_out
    } else {
        down
    };
    let thing = at(worn.rows, across, down);
    let on_head = y >= head.top && (head.first.saturating_sub(1)..=head.last + 1).contains(&x);
    if thing != b'.' && (on_head || drawn == b'.') {
        return valentine::colour(thing);
    }
    if drawn != b'.' || !costume.wings() {
        return None;
    }
    let down = y as i32 - head.top as i32 - wings_below(skin);
    valentine::colour(at(art::WINGS, across, down))
}

#[cfg(test)]
mod tests {
    use super::super::{Worn as Dress, picture};
    use super::*;

    fn frames(skin: Skin) -> usize {
        skin.art().frames.len()
    }

    /// The colours of a frame in a costume where they are not the frame's
    /// own.
    fn worn(skin: Skin, frame: usize, costume: Costume) -> Vec<(usize, usize, [u8; 3])> {
        let bare = picture(skin, frame, false, false);
        let dressed = picture(skin, frame, false, Dress::Costume(costume));
        let pixels = bare
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dressed.as_chunks::<4>().0);
        pixels
            .enumerate()
            .filter(|(_, (bare, dressed))| bare != dressed)
            .map(|(at, (_, &[r, g, b, a]))| {
                assert_eq!(a, 0xff, "something of the frame is gone");
                (at % WIDTH, at / WIDTH, [r, g, b])
            })
            .collect()
    }

    /// How many pixels of a thing there are of each of its colours, all but
    /// those of its springs.
    fn whole(rows: &[&str]) -> usize {
        let cells = rows.iter().flat_map(|row| row.bytes());
        cells.filter(|cell| !b".S".contains(cell)).count()
    }

    #[test]
    fn all_of_what_it_wears_is_on_it_in_every_frame_of_either_pet() {
        for skin in Skin::ALL {
            for look in Look::ALL {
                let costume = Costume { look, day: 3 };
                let rows = on_the_head(skin, look).rows;
                assert!(rows.iter().all(|row| row.len() == WIDTH));
                for frame in 0..frames(skin) {
                    let at = format!("{skin:?} {look:?} frame {frame}");
                    let on = worn(skin, frame, costume);
                    // The hearts at the top are all there, and nothing
                    // starts above the picture.
                    let first = on.iter().map(|(_, y, _)| *y).min().unwrap();
                    let head = head(skin, frame).unwrap();
                    assert!(first <= head.top + 1, "{at}: {first}");
                    // Most of it shows (what is behind a heart or a
                    // "!" of the frame's does not, and a pixel that happens to
                    // be the frame's own colour is not counted).
                    let shown = on
                        .iter()
                        .filter(|(.., colour)| *colour != valentine::colour(b'S').unwrap());
                    let (shown, all) = (shown.count(), whole(rows));
                    assert!(shown * 4 >= all * 3, "{at}: {shown} of {all}");
                }
            }
        }
    }

    #[test]
    fn the_springs_are_squeezed_where_it_leaps_and_the_hearts_are_whole() {
        let red_tops = |skin: Skin, frame: usize| {
            let costume = Costume {
                look: Look::Hearts,
                day: 3,
            };
            let pink = valentine::colour(b'r').unwrap();
            let on = worn(skin, frame, costume);
            on.iter().filter(|(.., colour)| *colour == pink).count()
        };
        for skin in Skin::ALL {
            let mut squeezed = 0;
            for frame in 0..frames(skin) {
                let Some(head) = head(skin, frame) else {
                    continue;
                };
                let above = on_the_head(skin, Look::Hearts).above;
                if (head.top as i32) < above {
                    squeezed += 1;
                    assert!(red_tops(skin, frame) >= 16, "{skin:?} {frame}");
                }
            }
            assert!(squeezed > 0, "{skin:?} never leaps so high");
        }
    }

    #[test]
    fn it_has_wings_on_the_day_and_on_no_other_and_they_hide_nothing_of_it() {
        for day in 1..=15 {
            let look = Look::Roses;
            assert_eq!(Costume { look, day }.wings(), day == 14, "{day}");
        }
        for skin in Skin::ALL {
            for frame in 0..frames(skin) {
                let on = |day| {
                    let look = Look::Hearts;
                    worn(skin, frame, Costume { look, day })
                };
                let (without, with) = (on(13), on(14));
                // All it wears is as it was, and there is more besides,
                // and only where there was nothing.
                assert!(without.iter().all(|at| with.contains(at)), "{frame}");
                assert!(with.len() > without.len(), "{skin:?} {frame}");
            }
        }
    }

    /// For looking at the art: every frame of either pet in either look,
    /// with its wings, as a picture (a PPM file) at the path in
    /// `HEXCODE_COSTUME_SHEET`.
    #[test]
    fn a_sheet_of_every_frame_can_be_had() {
        const ACROSS: usize = 16;
        const ZOOM: usize = 4;
        let cell = (WIDTH + 2) * ZOOM;
        let mut rows: Vec<Vec<[u8; 3]>> = Vec::new();
        for (skin, look) in Skin::ALL
            .into_iter()
            .flat_map(|skin| Look::ALL.map(|look| (skin, look)))
        {
            for first in (0..frames(skin)).step_by(ACROSS) {
                let top = rows.len();
                rows.resize(top + cell, vec![[0x12, 0x14, 0x1a]; ACROSS * cell]);
                for frame in first..frames(skin).min(first + ACROSS) {
                    let costume = Dress::Costume(Costume {
                        look,
                        day: valentine::THE_DAY,
                    });
                    let rgba = picture(skin, frame, false, costume);
                    for (at, px) in rgba.as_chunks::<4>().0.iter().enumerate() {
                        let left = (frame - first) * cell + (at % WIDTH) * ZOOM;
                        let down = top + (at / WIDTH) * ZOOM;
                        for row in &mut rows[down..down + ZOOM] {
                            if px[3] != 0 {
                                row[left..left + ZOOM].fill([px[0], px[1], px[2]]);
                            }
                        }
                    }
                }
            }
        }
        assert!(rows.len() > 4 * cell);
        if let Some(path) = std::env::var_os("HEXCODE_COSTUME_SHEET") {
            let mut bytes = format!("P6 {} {} 255\n", ACROSS * cell, rows.len()).into_bytes();
            bytes.extend(rows.iter().flatten().flatten());
            std::fs::write(path, bytes).unwrap();
        }
    }

    #[test]
    fn facing_the_other_way_so_does_what_it_wears() {
        let costume = Dress::Costume(Costume {
            look: Look::Roses,
            day: 14,
        });
        for skin in Skin::ALL {
            let right = picture(skin, 0, false, costume);
            let left = picture(skin, 0, true, costume);
            let rows = right.chunks(WIDTH * 4).zip(left.chunks(WIDTH * 4));
            for (right, left) in rows {
                let turned: Vec<_> = left.as_chunks::<4>().0.iter().rev().collect();
                assert_eq!(right.as_chunks::<4>().0.iter().collect::<Vec<_>>(), turned);
            }
        }
    }
}
