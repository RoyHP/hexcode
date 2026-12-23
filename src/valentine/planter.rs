//! The flower box under the sessions' windows: white boards with a heart cut
//! in each, greens along it, and a rose more each day until there are
//! fourteen. On the fifteenth their petals are on the ground before it.
//!
//! It stands wholly in the strip between the windows and the bottom edge,
//! in which nothing is written and only the tags under a window are to be
//! clicked: never over a session's window, so never over a line that is
//! typed at or a question. It goes as far to the right as there is a clear
//! stretch for it, and where there is none there is no box. How high the
//! strip is differs a little with the window's size: where it is lower than
//! the box, the roses' stems are shorter by as much, down to `LEAST`, and in
//! a strip lower still there is none.

use super::{Canvas, art, grown};

/// How large its picture is, a pixel being a point; and how high it is at
/// the least.
pub const WIDTH: usize = 154;
pub const HEIGHT: usize = 34;
pub const LEAST: usize = 28;
/// How far its boards are from either side of the picture, and how high
/// the box itself is: the greens stand on the row above it.
const IN: i32 = 5;
const BOX: i32 = 13;
/// How far over that row the middle of a rose is, and how much more that
/// of every other one; and how much of either can be done without.
const STEM: (i32, i32) = (11, 2);
const LONGER: (i32, i32) = (6, 4);
/// How many boards long it is.
const BOARD: i32 = 24;
/// Which place along it each day's rose comes up in, and their colours.
const ORDER: [usize; 14] = [6, 3, 10, 1, 12, 8, 4, 13, 0, 7, 11, 2, 9, 5];
const TINTS: [usize; 14] = [0, 1, 2, 0, 1, 0, 3, 0, 2, 1, 0, 1, 0, 2];
/// The greens, those behind the roses and those before: how much lower than
/// the highest each is, and which leaf.
const BEHIND: [(u8, u8); 38] = [
    (2, 1),
    (3, 0),
    (0, 0),
    (2, 0),
    (1, 0),
    (0, 3),
    (3, 0),
    (1, 0),
    (3, 0),
    (0, 1),
    (0, 3),
    (0, 1),
    (0, 1),
    (2, 3),
    (1, 0),
    (2, 1),
    (0, 1),
    (2, 0),
    (0, 0),
    (1, 3),
    (3, 2),
    (3, 3),
    (2, 2),
    (1, 1),
    (1, 0),
    (2, 3),
    (2, 3),
    (2, 0),
    (0, 3),
    (1, 2),
    (1, 3),
    (3, 0),
    (0, 2),
    (2, 2),
    (3, 3),
    (0, 0),
    (2, 3),
    (0, 0),
];
const BEFORE: [(u8, u8); 30] = [
    (2, 2),
    (2, 3),
    (1, 3),
    (2, 2),
    (0, 3),
    (1, 1),
    (2, 0),
    (1, 0),
    (0, 2),
    (0, 1),
    (1, 3),
    (1, 0),
    (0, 3),
    (1, 2),
    (0, 3),
    (2, 2),
    (2, 3),
    (1, 3),
    (0, 1),
    (0, 1),
    (0, 1),
    (2, 1),
    (0, 3),
    (2, 1),
    (1, 2),
    (0, 1),
    (1, 2),
    (2, 2),
    (0, 0),
    (1, 3),
];
/// Where the petals lie on the fifteenth.
const FALLEN_AT: [i32; 22] = [
    0, 1, 2, 3, 4, 9, 20, 31, 33, 47, 60, 71, 74, 88, 99, 110, 121, 124, 136, 148, 150, 152,
];
const FALLEN: [(u8, u8); 22] = [
    (1, 1),
    (1, 0),
    (1, 2),
    (1, 0),
    (0, 0),
    (0, 1),
    (0, 0),
    (1, 2),
    (0, 0),
    (0, 2),
    (0, 2),
    (0, 1),
    (0, 0),
    (0, 2),
    (1, 0),
    (1, 1),
    (1, 1),
    (0, 0),
    (1, 1),
    (1, 1),
    (1, 0),
    (0, 0),
];

/// The box on a day of the season, its picture so many rows high (`HEIGHT`,
/// or as many fewer as there is no room for).
pub fn picture(day: u32, rows: usize) -> Canvas {
    let rows = rows.clamp(LEAST, HEIGHT);
    let rim = rows as i32 - BOX;
    let wanting = (HEIGHT - rows) as i32;
    let longer = LONGER.0 - wanting.min(LONGER.1);
    let stem = STEM.0 - (wanting - LONGER.1).clamp(0, STEM.1);
    let (there, gone) = grown(day);
    let open = &ORDER[..there as usize];
    let (wide, high) = (WIDTH as i32, rows as i32);
    let mut canvas = Canvas::new(WIDTH, rows);
    let greens = |canvas: &mut Canvas, leaves: &[(u8, u8)], from: i32, over: i32, top: i32| {
        let count = leaves.len() as i32;
        for (at, (lower, leaf)) in (0..).zip(leaves) {
            let x = from + at * over / count;
            canvas.put(x, top + i32::from(*lower), art::LEAVES[usize::from(*leaf)]);
        }
    };
    greens(&mut canvas, &BEHIND, IN + 2, wide - 2 * IN - 8, rim - 5);
    // The stems, every other one longer.
    let place = |rose: usize| {
        let x = IN + 9 + rose as i32 * 10;
        (x, rim - stem - if rose % 2 == 1 { longer } else { 0 })
    };
    for rose in 0..ORDER.len() {
        let (x, y) = place(rose);
        let from = if open.contains(&rose) { y + 3 } else { rim - 7 };
        for row in from..=rim {
            canvas.set(x, row, if rose % 2 == 0 { b'g' } else { b'M' });
        }
    }
    greens(&mut canvas, &BEFORE, IN + 1, wide - 2 * IN - 5, rim - 3);
    // The roses, the taller ones behind.
    let taller = (0..ORDER.len()).filter(|rose| rose % 2 == 1);
    for rose in taller.chain((0..ORDER.len()).filter(|rose| rose % 2 == 0)) {
        let (x, y) = place(rose);
        if gone {
            let bare = art::BARE_IN_THE_BOX;
            canvas.put(x - 1, y + 1, bare[rose % bare.len()]);
        } else if open.contains(&rose) {
            let tint = art::TINTS[TINTS[rose]];
            canvas.put_in(x - 4, y - 4, art::ROSE, |cell| match cell {
                b'1'..=b'3' => tint[usize::from(cell - b'1')],
                cell => cell,
            });
        } else {
            canvas.put(x - 1, rim - 9, &[".M.", "gGg", ".g."]);
        }
    }
    // The boards, and the rim along the top of them.
    for y in rim + 2..high - 1 {
        for x in IN..wide - IN {
            let cell = match (x, y) {
                (x, _) if (x - IN) % BOARD == BOARD - 1 => b'q',
                (_, y) if y < rim + 4 => b'w',
                (x, _) if x < wide - IN - 3 => b'z',
                _ => b'l',
            };
            canvas.set(x, y, cell);
        }
    }
    for x in IN - 2..wide - IN + 2 {
        for (row, cell) in [(1, b'w'), (2, b'w'), (3, b'l')] {
            canvas.set(x, rim + row, cell);
        }
    }
    for x in IN..wide - IN {
        canvas.set(x, high - 3, b'l');
    }
    for board in 0..wide / BOARD {
        canvas.put(IN + 8 + board * BOARD, rim + 5, art::BOX_HEART);
    }
    // Its outline.
    for y in rim + 4..high - 1 {
        canvas.set(IN - 1, y, b'k');
        canvas.set(wide - IN, y, b'k');
    }
    for y in rim + 1..=rim + 3 {
        canvas.set(IN - 3, y, b'k');
        canvas.set(wide - IN + 2, y, b'k');
    }
    for x in IN - 1..=wide - IN {
        canvas.set(x, high - 1, b'k');
    }
    for x in [IN - 2, wide - IN + 1] {
        canvas.set(x, rim + 4, b'k');
    }
    if gone {
        for (x, (lower, petal)) in FALLEN_AT.into_iter().zip(FALLEN) {
            let rows = art::FALLEN_BY_THE_BOX[usize::from(petal)];
            canvas.put(x, high - 3 + i32::from(lower), rows);
        }
    }
    canvas
}

/// The strip under the sessions' windows, in physical pixels: how large the
/// window is, how low the lowest of what is above the strip comes, from
/// where to where the box may stand, and what is in the strip already, each
/// from where to where across.
#[derive(Clone, Debug, PartialEq)]
pub struct Strip {
    pub viewport: (u32, u32),
    pub scale: f32,
    pub under: f32,
    pub from: f32,
    pub to: f32,
    pub taken: Vec<(f32, f32)>,
}

/// How far it keeps from anything else in the strip, and how much must be
/// between it and the window over it, in points.
const ASIDE: f32 = 8.0;
const ABOVE: f32 = 1.0;

impl Strip {
    /// How large the box's pixels are: a point each, in whole pixels.
    pub fn pixel(&self) -> u32 {
        self.scale.round().max(1.0) as u32
    }

    /// The top-left corner of the box where it stands, on whole pixels, and
    /// how many rows high it is: as far to the right as there is a place, if
    /// there is one.
    pub fn place(&self) -> Option<((f32, f32), usize)> {
        let pixel = self.pixel() as f32;
        let wide = WIDTH as f32 * pixel;
        let room = self.viewport.1 as f32 - self.under - ABOVE * self.scale;
        let rows = ((room / pixel).floor().max(0.0) as usize).min(HEIGHT);
        let top = self.viewport.1 as f32 - rows as f32 * pixel;
        let aside = ASIDE * self.scale;
        // (Whatever is not a number is no room.)
        let low = rows >= LEAST;
        let mut right = self.to.min(self.viewport.0 as f32);
        if !low || !self.to.is_finite() || !self.from.is_finite() {
            return None;
        }
        loop {
            let left = (right - wide).floor();
            if left < self.from {
                return None;
            }
            let meets = |(from, to): &&(f32, f32)| from - aside < left + wide && to + aside > left;
            // (Past the one furthest to the left that is in the way: each
            // turn has one fewer to its left.)
            let blocks = self.taken.iter().filter(meets);
            match blocks.map(|(from, _)| from - aside).reduce(f32::min) {
                None => return Some(((left, top), rows)),
                Some(next) => right = next.min(right - 1.0),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip() -> Strip {
        Strip {
            viewport: (2600, 1600),
            scale: 2.0,
            under: 1528.0,
            from: 420.0,
            to: 2566.0,
            taken: vec![(434.0, 856.0)],
        }
    }

    #[test]
    fn it_gets_a_rose_a_day_and_drops_their_petals_on_the_fifteenth() {
        // (A rose has an outline of none: it is its petals that tell.)
        let petals = |day| picture(day, HEIGHT).count(b"hHarRpA");
        let mut before = petals(1);
        for day in 2..=14 {
            let now = petals(day);
            // (The cream one is counted by none of those.)
            assert!(now >= before, "{day}");
            before = now;
        }
        let roses = |day: u32| ORDER[..grown(day).0 as usize].len();
        assert_eq!((roses(1), roses(9), roses(14)), (1, 9, 14));
        assert!(petals(15) < petals(14) / 2);
        // Every place has one rose, and the fourteen are all in the
        // picture, none cut.
        let mut places = ORDER;
        places.sort_unstable();
        assert_eq!(places, std::array::from_fn(|at| at));
        for day in 1..=15 {
            let ((left, top), (right, bottom)) = picture(day, HEIGHT).drawn().unwrap();
            assert!(left < 5 && right >= WIDTH - 5, "{day}");
            assert!(
                top <= HEIGHT - BOX as usize - 9 && bottom == HEIGHT - 1,
                "{day}"
            );
        }
    }

    #[test]
    fn in_a_low_strip_its_stems_are_shorter_and_all_its_roses_whole() {
        // A row less for each that is wanting, the box itself as it is, and
        // as many petals but for those one rose hides of another.
        let whole = picture(14, HEIGHT);
        let red = |canvas: &Canvas| canvas.count(b"hHarRpA");
        for rows in LEAST..=HEIGHT {
            let low = picture(14, rows);
            assert_eq!((low.width, low.height), (WIDTH, rows));
            let ((_, top), (_, bottom)) = low.drawn().unwrap();
            assert_eq!((top, bottom), (0, rows - 1), "{rows}");
            assert!(red(&low) * 100 >= red(&whole) * 90, "{rows}");
            let down = (HEIGHT - rows) as i32;
            for y in HEIGHT as i32 - BOX + 1..HEIGHT as i32 {
                for x in 0..WIDTH as i32 {
                    assert_eq!(low.get(x, y - down), whole.get(x, y), "{rows}: {x},{y}");
                }
            }
        }
        assert_eq!(picture(14, 10), picture(14, LEAST));
    }

    #[test]
    fn it_stands_at_the_right_of_the_strip_and_wholly_under_the_window() {
        let strip = strip();
        let ((left, top), rows) = strip.place().unwrap();
        assert_eq!(rows, HEIGHT);
        assert_eq!((left, top), (2566.0 - 308.0, 1600.0 - 68.0));
        assert!(top > strip.under);
    }

    #[test]
    fn a_tag_in_its_place_has_it_stand_further_to_the_left_or_not_at_all() {
        let mut with = strip();
        with.taken.push((2400.0, 2560.0));
        let ((left, _), _) = with.place().unwrap();
        assert_eq!(left, 2400.0 - 16.0 - 308.0);
        // Between two, clear of both.
        with.taken.push((1700.0, 2100.0));
        let ((left, _), _) = with.place().unwrap();
        assert_eq!(left, 1700.0 - 16.0 - 308.0);
        for (from, to) in &with.taken {
            assert!(left + 308.0 <= *from || left >= *to);
        }
        // No stretch long enough: none.
        with.taken.push((1000.0, 1500.0));
        assert_eq!(with.place(), None);
    }

    #[test]
    fn where_the_strip_is_low_or_narrow_there_is_none() {
        // As high as there is room for, down to the least, and never over the
        // window by a pixel.
        for (under, rows) in [
            (1500.0, Some(34)),
            (1530.0, Some(34)),
            (1530.5, Some(33)),
            (1540.0, Some(29)),
            (1542.0, Some(28)),
            (1542.5, None),
            (1600.0, None),
            (1700.0, None),
        ] {
            let strip = Strip { under, ..strip() };
            let place = strip.place();
            assert_eq!(place.map(|(_, rows)| rows), rows, "{under}");
            if let Some(((_, top), rows)) = place {
                assert!(top >= under + 2.0);
                assert_eq!(top + rows as f32 * 2.0, 1600.0);
            }
        }
        let narrow = Strip {
            to: 720.0,
            taken: Vec::new(),
            ..strip()
        };
        assert_eq!(narrow.place(), None);
        let odd = Strip {
            to: f32::NAN,
            ..strip()
        };
        assert_eq!(odd.place(), None);
        // On a screen of one pixel to a point it is as large in points.
        let one = Strip {
            viewport: (1300, 800),
            scale: 1.0,
            under: 764.0,
            from: 210.0,
            to: 1283.0,
            taken: Vec::new(),
        };
        assert_eq!(
            (one.pixel(), one.place()),
            (1, Some(((1129.0, 766.0), HEIGHT)))
        );
    }
}
