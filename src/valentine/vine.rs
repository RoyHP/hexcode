//! The climbing rose: a stem along the top of the window and one down
//! each side, with leaves and roses. It grows from both ends of the top and
//! from the top of the sides, a piece more each day. On the fourteenth it
//! is all there and every rose is open; until then the last of them, near
//! where it has got to, are buds. On the fifteenth the petals are off.
//!
//! The one along the top is hung as the winter's lights are: in spans, a
//! picture each, all the same distance from the window's left edge
//! whatever is there, so that none of it moves when a span near something
//! else goes. A rose or a leaf that reaches over the end of its span is in
//! that span's picture, which is that much wider: none is cut in two.

use super::{Canvas, art, grown};
use crate::lights;

/// How many rows the one along the top has, how wide the ones down the
/// sides are, and how far a span's picture reaches past its ends.
pub const HIGH: usize = 18;
/// How far down it hangs, as far as what is under it goes: a rose where the
/// stem is lowest hangs a row lower, which is still in the title bar.
pub const HANGS: usize = 16;
pub const WIDE: usize = 13;
pub const MARGIN: usize = 8;
/// As long as a span of the lights.
pub const SPAN: usize = lights::art::SPAN;

/// How far on from one leaf the next is, besides the least it is: along the
/// top, down the left side and down the right.
const ALONG: [u8; 64] = [
    0, 2, 2, 0, 1, 2, 1, 2, 2, 0, 2, 0, 1, 1, 2, 0, 0, 2, 1, 2, 2, 1, 1, 2, 0, 0, 2, 0, 2, 1, 2, 0,
    2, 0, 0, 2, 0, 1, 0, 1, 1, 2, 2, 1, 2, 1, 1, 2, 2, 1, 0, 1, 0, 0, 0, 1, 0, 1, 2, 1, 2, 1, 1, 2,
];
const LEFT: [u8; 64] = [
    2, 2, 0, 3, 1, 0, 1, 0, 2, 3, 1, 3, 0, 1, 0, 1, 3, 2, 1, 3, 1, 0, 1, 3, 1, 1, 0, 0, 1, 1, 1, 1,
    2, 2, 1, 1, 1, 1, 3, 2, 0, 2, 3, 1, 1, 2, 0, 2, 2, 0, 2, 0, 2, 2, 2, 3, 2, 1, 3, 3, 1, 0, 2, 0,
];
const RIGHT: [u8; 64] = [
    3, 2, 2, 1, 1, 0, 2, 3, 0, 2, 0, 3, 1, 3, 3, 1, 1, 1, 0, 0, 1, 0, 3, 0, 2, 1, 1, 3, 0, 2, 1, 3,
    2, 2, 0, 1, 0, 3, 0, 3, 3, 1, 0, 1, 3, 0, 0, 0, 1, 1, 2, 0, 0, 1, 0, 0, 3, 1, 3, 0, 3, 1, 0, 1,
];
const LEAST: usize = 8;

/// How much of the way there is on the first day, before the day's own
/// piece: the rest comes in fourteen pieces.
const TOP_AT_FIRST: f64 = 0.12;
const SIDE_AT_FIRST: f64 = 0.10;
/// How far behind where the vine has got to its roses are open: along the
/// top, in shares of half its length, and down the sides in its pixels.
const BUDS_ALONG: f64 = 0.16;
const BUDS_DOWN: i32 = 34;
/// Which colours the roses are, one after another.
const TOP_TINTS: [usize; 6] = [0, 1, 0, 2, 1, 3];
const SIDE_TINTS: [usize; 6] = [0, 1, 2, 0, 3, 1];

/// Something that grows on it, its picture's top-left corner there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Growth {
    x: i32,
    y: i32,
    what: What,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    Leaf(usize),
    Rose(usize),
    Bud(usize),
    Bare(usize),
}

impl What {
    fn rows(self) -> &'static [&'static str] {
        match self {
            What::Leaf(which) => art::LEAVES[which % art::LEAVES.len()],
            What::Rose(_) => art::ROSE,
            What::Bud(_) => art::BUD,
            What::Bare(which) => art::BARE[which % art::BARE.len()],
        }
    }

    /// Which of so many spans its middle is on, its left side being at
    /// `x`: the last, where the vine's end is short of its middle.
    fn span(self, x: i32, spans: usize) -> usize {
        let half = self.rows()[0].len() as i32 / 2;
        let span = (x + half).max(0) as usize / SPAN;
        span.min(spans.saturating_sub(1))
    }
}

impl Growth {
    fn put(self, canvas: &mut Canvas, left: i32) {
        let tint = match self.what {
            What::Rose(tint) | What::Bud(tint) => art::TINTS[tint],
            What::Leaf(_) | What::Bare(_) => [0; 3],
        };
        canvas.put_in(self.x - left, self.y, self.what.rows(), |cell| match cell {
            b'1'..=b'3' => tint[usize::from(cell - b'1')],
            cell => cell,
        });
    }
}

/// The row the stem along the top is on at a column, and the row the thin
/// one that winds about it is.
fn stem(x: usize) -> i32 {
    let x = x as f64;
    (6.0 + 2.4 * (x / 9.5).sin() + 1.2 * (x / 4.1 + 1.0).sin()) as i32
}

fn thin(x: usize) -> i32 {
    (6.0 - 2.4 * (x as f64 / 9.5 + 0.4).sin()) as i32
}

/// The vine along the top: so many spans long, on a day of the season.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Top {
    pub spans: usize,
    pub day: u32,
}

impl Top {
    fn long(&self) -> usize {
        self.spans * SPAN
    }

    /// How much of each half of it there is, from its end: all of it 1.
    fn reach(&self) -> f64 {
        TOP_AT_FIRST + (1.0 - TOP_AT_FIRST) * f64::from(grown(self.day).0) / 14.0
    }

    /// Whether it has got as far as a column, or, `less` short of the
    /// whole, had.
    fn there(&self, x: usize, less: f64, more: f64) -> bool {
        let from_end = x.min((self.long() - 1).saturating_sub(x)) as f64;
        from_end <= (self.reach() - less) * self.long() as f64 / 2.0 + more
    }

    fn grown(&self, x: usize) -> bool {
        self.there(x, 0.0, 1.0)
    }

    /// All that grows on it, in the order it is drawn: the leaves, then
    /// the roses.
    fn growths(&self) -> Vec<Growth> {
        let (_, gone) = grown(self.day);
        let (mut leaves, mut roses) = (Vec::new(), Vec::new());
        let (mut x, mut count) = (4, 0);
        while x + 4 < self.long() {
            let row = stem(x);
            let up = count % 2 == 0;
            if self.grown(x) {
                let mut leaf = |x: usize, y: i32, which: usize| {
                    leaves.push(Growth {
                        x: x as i32,
                        y,
                        what: What::Leaf(which % art::LEAVES.len()),
                    });
                };
                leaf(x, if up { row - 4 } else { row + 1 }, count);
                if count % 3 == 1 {
                    leaf(x + 5, if up { row + 2 } else { row - 4 }, count + 1);
                }
            }
            let (at, rose) = (x + 6, count / 2);
            if up && self.grown(at) {
                let (x, row) = (at as i32, stem(at));
                let tint = TOP_TINTS[rose % TOP_TINTS.len()];
                let open = self.day >= super::THE_DAY || self.there(at, BUDS_ALONG, 0.0);
                roses.push(if gone {
                    Growth {
                        x: x - 2,
                        y: row - 1,
                        what: What::Bare(rose),
                    }
                } else if open && at + 4 < self.long() {
                    Growth {
                        x: x - 4,
                        y: row - 3 + (rose % 2) as i32 * 2,
                        what: What::Rose(tint),
                    }
                } else {
                    Growth {
                        x: x - 2,
                        y: row - 1,
                        what: What::Bud(tint),
                    }
                });
            }
            x += LEAST + usize::from(ALONG[count % ALONG.len()]);
            count += 1;
        }
        leaves.extend(roses);
        leaves
    }

    /// The pictures of its spans, one after another: each `SPAN` wide and
    /// `MARGIN` more to either side.
    pub fn pictures(&self) -> Vec<Canvas> {
        let growths = self.growths();
        let last = self.long().saturating_sub(1);
        (0..self.spans)
            .map(|span| {
                let mut canvas = Canvas::new(SPAN + 2 * MARGIN, HIGH);
                let left = (span * SPAN) as i32 - MARGIN as i32;
                for x in (span * SPAN..(span + 1) * SPAN).filter(|x| self.grown(*x)) {
                    let (here, next) = (stem(x), stem((x + 1).min(last)));
                    let across = x as i32 - left;
                    for row in here.min(next)..=here.max(next) {
                        canvas.set(across, row, b'g');
                        canvas.set(across, row + 1, b'M');
                    }
                    if x / 13 % 3 != 0 {
                        canvas.set(across, thin(x), b'M');
                    }
                }
                for growth in &growths {
                    if growth.what.span(growth.x, self.spans) == span {
                        growth.put(&mut canvas, left);
                    }
                }
                canvas
            })
            .collect()
    }
}

/// Which side of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// The column the stem down a side is on at a row.
fn down(y: usize) -> i32 {
    let y = y as f64;
    (WIDE as f64 / 2.0 + 1.8 * (y / 8.0).sin() + (y / 3.7).sin()) as i32
}

/// The vine down one side, where there is room for it `long` pixels long, on
/// a day of the season.
pub fn side(side: Side, long: usize, day: u32) -> Canvas {
    let (days, gone) = grown(day);
    let share = SIDE_AT_FIRST + (1.0 - SIDE_AT_FIRST) * f64::from(days) / 14.0;
    let there = ((long as f64 * share) as usize).min(long);
    let steps = match side {
        Side::Left => &LEFT,
        Side::Right => &RIGHT,
    };
    let mut canvas = Canvas::new(WIDE, long);
    for y in 0..there {
        let (here, next) = (down(y), down(y + 1));
        for x in here.min(next)..=here.max(next) {
            canvas.set(x, y as i32, b'g');
            canvas.set(x + 1, y as i32, b'M');
        }
    }
    let (mut y, mut count) = (5, 0);
    while y + 4 < there {
        let (x, row) = (down(y), y as i32);
        let left = count % 2 == 0;
        let leaf = Growth {
            x: if left { x - 5 } else { x + 2 },
            y: row - 2,
            what: What::Leaf(count % art::LEAVES.len()),
        };
        leaf.put(&mut canvas, 0);
        if !left {
            let tint = SIDE_TINTS[count / 2 % SIDE_TINTS.len()];
            let open = day >= super::THE_DAY || row < there as i32 - BUDS_DOWN;
            let (x, what) = if gone {
                (x - 2, What::Bare(count % 4 / 2))
            } else if open {
                (x - 4, What::Rose(tint))
            } else {
                (x - 2, What::Bud(tint))
            };
            Growth {
                x,
                y: row + 3,
                what,
            }
            .put(&mut canvas, 0);
        }
        y += LEAST + usize::from(steps[count % steps.len()]);
        count += 1;
    }
    canvas
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: &[u8] = b"hHarRpAzwl";

    fn kinds(top: &Top) -> [usize; 4] {
        let mut kinds = [0; 4];
        for growth in top.growths() {
            kinds[match growth.what {
                What::Leaf(_) => 0,
                What::Rose(_) => 1,
                What::Bud(_) => 2,
                What::Bare(_) => 3,
            }] += 1;
        }
        kinds
    }

    #[test]
    fn it_grows_a_piece_each_day_from_both_ends_until_it_is_all_there() {
        let long = 8 * SPAN;
        let there = |day: u32| -> Vec<bool> {
            let top = Top { spans: 8, day };
            (0..long).map(|x| top.grown(x)).collect()
        };
        let mut before = 0;
        for day in 1..=14 {
            let now = there(day);
            // From one end as from the other, with nothing missing on the
            // way, and more of it than the day before.
            let left = now.iter().take_while(|there| **there).count();
            let right = now.iter().rev().take_while(|there| **there).count();
            assert_eq!(left, right, "{day}");
            let all = now.iter().filter(|there| **there).count();
            assert_eq!(all, (left + right).min(long), "{day}");
            assert!(all > before, "{day}: {all}");
            before = all;
            // (It has not met in the middle before the fourteenth.)
            assert_eq!(all == long, day == 14, "{day}");
        }
        assert!(there(15).iter().all(|there| *there));
    }

    #[test]
    fn its_roses_are_buds_first_all_open_on_the_day_and_bare_the_day_after() {
        let on = |day| kinds(&Top { spans: 8, day });
        for day in 1..=13 {
            let [leaves, roses, buds, bare] = on(day);
            assert!(leaves > 0 && buds > 0 && bare == 0, "{day}");
            assert_eq!(roses > 0, day > 1, "{day}");
        }
        let [leaves, roses, buds, bare] = on(14);
        assert!(roses > 15 && buds <= 1 && bare == 0, "{roses} {buds}");
        assert_eq!(on(15), [leaves, 0, 0, roses + buds]);
    }

    #[test]
    fn a_span_has_all_of_what_grows_on_it_and_none_is_drawn_twice_or_cut() {
        for (spans, day) in [(2, 14), (7, 14), (7, 6), (15, 15)] {
            let top = Top { spans, day };
            let growths = top.growths();
            let mut on = vec![0; spans];
            for growth in &growths {
                let span = growth.what.span(growth.x, spans);
                on[span] += 1;
                // All of it is in that span's picture, across.
                let left = growth.x - (span * SPAN) as i32 + MARGIN as i32;
                let wide = growth.what.rows()[0].len() as i32;
                assert!(left >= 0, "{growth:?}");
                assert!(left + wide <= (SPAN + 2 * MARGIN) as i32, "{growth:?}");
                // And none of it under the picture's last row.
                let high = growth.what.rows().len() as i32;
                assert!(growth.y + high <= HIGH as i32, "{growth:?}");
            }
            assert_eq!(on.iter().sum::<usize>(), growths.len());
            let pictures = top.pictures();
            assert_eq!(pictures.len(), spans);
            // (Before the day itself it has not met in the middle.)
            let there = |picture: &Canvas| picture.drawn().is_some();
            assert!(there(&pictures[0]) && there(&pictures[spans - 1]));
            assert!(day < 14 || pictures.iter().all(there));
        }
    }

    #[test]
    fn along_the_top_it_hangs_no_lower_than_it_says_but_for_a_row() {
        let top = Top { spans: 60, day: 14 };
        let lowest = |growth: &Growth| growth.y + growth.what.rows().len() as i32;
        let lowest = top.growths().iter().map(lowest).max().unwrap();
        assert!(lowest <= HANGS as i32 + 1, "{lowest}");
        assert!((0..60 * SPAN).all(|x| stem(x) + 2 < HANGS as i32));
    }

    #[test]
    fn a_vine_goes_down_each_side_as_far_as_the_day_and_never_out_of_its_room() {
        for which in [Side::Left, Side::Right] {
            let mut before = 0;
            for day in 1..=14 {
                let picture = side(which, 500, day);
                assert_eq!((picture.width, picture.height), (WIDE, 500));
                let ((_, top), (_, bottom)) = picture.drawn().unwrap();
                assert_eq!(top, 0);
                assert!(bottom > before, "{day}");
                before = bottom;
                // (Nothing of it is missing on the way down.)
                let on = |y: usize| (0..WIDE as i32).any(|x| picture.get(x, y as i32) != b'.');
                assert!((0..=bottom).all(on), "{day}");
            }
            assert!(before >= 498);
            let (day, after) = (side(which, 500, 14), side(which, 500, 15));
            assert!(day.count(RED) > 800 && after.count(RED) < 100);
        }
        assert_ne!(side(Side::Left, 300, 14), side(Side::Right, 300, 14));
        // In no room at all, nothing.
        assert_eq!(side(Side::Left, 0, 14).drawn(), None);
    }
}
