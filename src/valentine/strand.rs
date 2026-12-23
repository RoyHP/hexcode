//! The string of paper hearts along the top of the window, large and small
//! in turn, hung where the winter's lights are and by the same rule
//! (`lights::clear`): from points a span apart, only where nothing else is,
//! each span always in the same place.
//!
//! A few of the hearts are aglow, one of every seven side by side. Now and
//! then one goes out and another of the same seven lights up instead, in
//! three steps. Whether a heart is aglow is worked out from a seed, the time
//! and which heart it is, and nothing else, so that none changes when
//! something takes a part of the string away;
//! and only a moment when that changes asks for a frame: three close
//! together every nine seconds, and none in between.

use super::{art, canvas, chance};
use crate::lights;

/// As long as a span of the lights, and how many rows its hearts go down.
pub const SPAN: usize = lights::art::SPAN;
pub const HIGH: usize = 15;
/// How many hearts a span has, and the columns they hang at.
pub const HEARTS: usize = 4;
const AT: [usize; HEARTS] = [8, 23, 37, 52];
/// How far a span's picture reaches past its ends and under its hearts:
/// room for the glow of those at its ends.
pub const MARGIN: usize = 14;
pub const DEEP: usize = 26;
/// The hearts one after another, over two spans: the colour of the lit
/// half and of the other, and whether it is a large one.
const KINDS: [(u8, u8, bool); 2 * HEARTS] = [
    (b'H', b'h', true),
    (b'R', b'r', false),
    (b'z', b'l', true),
    (b'h', b'a', false),
    (b'R', b'r', true),
    (b'H', b'h', false),
    (b'q', b'R', true),
    (b'H', b'h', false),
];
/// How far the string sags in the middle of a span.
const SAG: f32 = 4.0;
/// The glow about a heart: its colour, how strong it is in the middle, and
/// how far it reaches, in art pixels.
const GLOW: [u8; 3] = [0xff, 0x7a, 0x86];
const STRONG: f32 = 0.62;
const REACH: f32 = 38.0 / 3.0;
/// How brightly a heart glows: not at all, and in steps up to this.
pub const LEVELS: u8 = 3;

/// The row the string is on at a column of a span.
fn string(column: usize) -> usize {
    let along = column as f32 / SPAN as f32;
    (1.0 + SAG * 4.0 * along * (1.0 - along)).round() as usize
}

/// A span's picture, `SPAN` wide and a `MARGIN` more to either side, `DEEP`
/// high: its string, and its hearts, each aglow as `levels` says. Spans
/// are drawn from left to right, each over the one before. As RGBA, the
/// colours made less by how much is seen, as every picture here is.
pub fn picture(span: usize, levels: [u8; HEARTS]) -> (usize, usize, Vec<u8>) {
    let (wide, high) = (SPAN + 2 * MARGIN, DEEP);
    let mut rgba = vec![[0u8; 4]; wide * high];
    let mut set = |x: usize, y: usize, colour: [u8; 3]| {
        if x < wide && y < high {
            let [r, g, b] = colour;
            rgba[y * wide + x] = [r, g, b, 0xff];
        }
    };
    let paint = |cell: u8| canvas::colour(cell).unwrap_or_default();
    for x in 0..SPAN {
        let (here, next) = (string(x), string(x + 1));
        for y in here.min(next)..=here.max(next) {
            set(MARGIN + x, y, paint(b'#'));
        }
    }
    for x in [0, SPAN] {
        set(MARGIN + x, 0, paint(b'+'));
        set(MARGIN + x, 1, paint(b'+'));
    }
    for (heart, column) in AT.into_iter().enumerate() {
        let (mut lit, mut shade, large) = KINDS[(span * HEARTS + heart) % KINDS.len()];
        let rows = if large {
            art::BIG_HEART
        } else {
            art::SMALL_HEART
        };
        let top = string(column) + usize::from(!large);
        let level = levels[heart].min(LEVELS);
        if level > 0 {
            // Its glow, over what is there and under itself.
            let strength = STRONG * f32::from(level) / f32::from(LEVELS);
            let from = (column + MARGIN - 12, (top + 5) as i32 - 12);
            for (down, across) in (0..25).flat_map(|y| (0..25).map(move |x| (y, x))) {
                let away = |at: i32| (at as f32 + 0.5 - REACH) / REACH;
                let far = away(down).hypot(away(across));
                let seen = strength * (1.0 - far).max(0.0).powf(1.4);
                let (x, y) = (from.0 + across as usize, from.1 + down);
                if x < wide && (0..high as i32).contains(&y) {
                    let under = &mut rgba[y as usize * wide + x];
                    let over = |colour: u8, under: u8| {
                        (f32::from(colour) * seen + f32::from(under) * (1.0 - seen)).round() as u8
                    };
                    let [r, g, b] = GLOW;
                    let [ur, ug, ub, ua] = *under;
                    *under = [over(r, ur), over(g, ug), over(b, ub), over(0xff, ua)];
                }
            }
            if level > 1 {
                (lit, shade) = match lit {
                    b'z' | b'q' => (b'w', b'Z'),
                    _ => (b'q', b'R'),
                };
            }
        }
        let left = column + MARGIN - rows[0].len() / 2;
        for (y, row) in rows.iter().enumerate() {
            for (x, cell) in row.bytes().enumerate().filter(|(_, cell)| *cell != b'.') {
                let [r, g, b] = paint(if cell == b'a' { lit } else { shade });
                if let Some(at) = rgba.get_mut((top + y) * wide + left + x) {
                    *at = [r, g, b, 0xff];
                }
            }
        }
    }
    (wide, high, rgba.into_flattened())
}

/// The hearts are lit in parts of so many, side by side along the string:
/// one of each is aglow.
const PART: usize = 7;
/// How often one goes out and another of its part lights up instead, in
/// milliseconds; every so many parts one has its turn; and how long each
/// step of the change is.
pub const TURN_MS: u64 = 9_000;
const TURNS: u64 = 4;
const STEP_MS: u64 = 350;

/// Which heart of a part is aglow for its `term`th time.
fn lit(seed: u64, part: usize, term: u64) -> usize {
    // (Never the same twice running: each term goes on from the last by
    // less than all the way round.)
    let roll = |count: u64, salt: u64, most: usize| {
        (chance(seed ^ part as u64, count, salt) * most as f64) as usize
    };
    let on: usize = (0..term % 64).map(|term| 1 + roll(term, 2, PART - 1)).sum();
    (roll(0, 1, PART) + on) % PART
}

/// How brightly a heart glows at a moment, up to `LEVELS`: by which it is
/// along the whole string, whatever is hung of it.
pub fn level(seed: u64, at: u64, heart: usize) -> u8 {
    let (part, which) = (heart / PART, heart % PART);
    let turn = at / TURN_MS + TURNS - part as u64 % TURNS;
    let term = turn / TURNS;
    let now = lit(seed, part, term) == which;
    if !turn.is_multiple_of(TURNS) {
        return if now { LEVELS } else { 0 };
    }
    // It is this part's turn.
    let was = term > 0 && lit(seed, part, term - 1) == which;
    let step = (at % TURN_MS / STEP_MS + 1).min(u64::from(LEVELS)) as u8;
    match (was, now) {
        (true, true) => LEVELS,
        (false, true) => step,
        (true, false) => LEVELS - step,
        (false, false) => 0,
    }
}

/// How brightly each heart of a span glows.
pub fn levels(seed: u64, at: u64, span: usize) -> [u8; HEARTS] {
    std::array::from_fn(|heart| level(seed, at, span * HEARTS + heart))
}

/// The next moment after `at` that the glow changes.
pub fn next_change(at: u64) -> u64 {
    let (turn, into) = (at / TURN_MS * TURN_MS, at % TURN_MS);
    let step = into / STEP_MS + 1;
    if step < u64::from(LEVELS) {
        turn + step * STEP_MS
    } else {
        turn + TURN_MS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: usize = SPAN + 2 * MARGIN;

    fn at(picture: &(usize, usize, Vec<u8>), x: usize, y: usize) -> [u8; 4] {
        let at = (y * picture.0 + x) * 4;
        picture.2[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn four_hearts_hang_on_a_span_and_the_same_eight_come_round() {
        let (first, second) = (picture(4, [0; 4]), picture(5, [0; 4]));
        assert_eq!((first.0, first.1), (WIDE, DEEP));
        assert_ne!(first.2, second.2);
        assert_eq!(first.2, picture(6, [0; 4]).2);
        for (span, picture) in [(4, &first), (5, &second)] {
            for (heart, column) in AT.into_iter().enumerate() {
                let (lit, shade, large) = KINDS[(span * HEARTS + heart) % 8];
                let row = string(column) + if large { 4 } else { 3 };
                let [r, g, b] = canvas::colour(lit).unwrap();
                assert_eq!(at(picture, MARGIN + column - 2, row), [r, g, b, 255]);
                let [r, g, b] = canvas::colour(shade).unwrap();
                assert_eq!(at(picture, MARGIN + column + 2, row), [r, g, b, 255]);
            }
            // None of the hearts goes further down than the string is
            // said to: there is nothing of it on the row after.
            let row = |y: usize| (0..WIDE).any(|x| at(picture, x, y)[3] > 0);
            assert!(row(HIGH - 1) && !row(HIGH));
        }
    }

    #[test]
    fn a_heart_aglow_is_lit_and_its_glow_is_all_in_the_picture() {
        for heart in 0..HEARTS {
            let mut levels = [0; HEARTS];
            levels[heart] = LEVELS;
            let (out, lit) = (picture(4, [0; HEARTS]), picture(4, levels));
            // The other hearts are as they were but for what of the glow
            // falls on those before it.
            for (other, column) in AT.into_iter().enumerate().skip(heart + 1) {
                assert!(other > heart);
                let row = string(column) + 3;
                assert_eq!(
                    at(&lit, MARGIN + column, row),
                    at(&out, MARGIN + column, row)
                );
            }
            // Nothing of it at the sides or at the foot of the picture: it
            // is not cut off there.
            for y in 0..DEEP {
                assert_eq!((at(&lit, 0, y)[3], at(&lit, WIDE - 1, y)[3]), (0, 0));
            }
            for x in 0..WIDE {
                assert_eq!(at(&lit, x, DEEP - 1)[3], 0, "{heart} {x}");
            }
            assert_ne!(out.2, lit.2);
        }
    }

    #[test]
    fn one_heart_of_every_seven_is_aglow_and_two_only_while_it_changes() {
        let mut seen = std::collections::BTreeSet::new();
        for ms in (0..60 * TURN_MS).step_by(175) {
            let mut changing = 0;
            for part in 0..12 {
                let hearts = part * PART..(part + 1) * PART;
                let glow: Vec<(usize, u8)> = hearts
                    .map(|heart| (heart, level(7, ms, heart)))
                    .filter(|(_, level)| *level > 0)
                    .collect();
                // (What one gives the other takes.)
                let all: u8 = glow.iter().map(|(_, level)| level).sum();
                assert_eq!(all, LEVELS, "{ms} {part}");
                assert!(glow.len() <= 2, "{ms} {part}");
                changing += usize::from(glow.len() == 2);
                seen.extend(glow.into_iter().map(|(heart, _)| heart));
            }
            // One part in four at a time.
            let into = ms % TURN_MS;
            assert_eq!(changing, if into < 2 * STEP_MS { 3 } else { 0 }, "{ms}");
        }
        assert!(seen.len() > 70, "{seen:?}");
    }

    #[test]
    fn it_changes_at_the_moments_it_says_and_at_no_other() {
        let glow = |at: u64| (0..12).map(|span| levels(3, at, span)).collect::<Vec<_>>();
        let mut at = 5 * TURN_MS + 10;
        for _ in 0..60 {
            let next = next_change(at);
            assert!(next > at);
            let now = glow(at);
            for ms in (at..next).step_by(50) {
                assert_eq!(glow(ms), now, "{ms}");
            }
            assert_ne!(glow(next), now, "{next}");
            at = next;
        }
        // Three close together every nine seconds.
        assert_eq!(at, 5 * TURN_MS + 60 / 3 * TURN_MS);
    }
}
