//! The letters of the About screen: a small hand of its own, drawn here as
//! rows of characters as the app's other pixel art is, and the seven large
//! ones of its name, cut at the corners as the hexagon in the app's icon is.

/// How high a small letter is with all that hangs under it, and how far one
/// line is from the next.
pub const HIGH: usize = 9;
pub const LINE: usize = 11;

/// Every small letter, its rows from the top with a '/' between them; what
/// has more than seven hangs below the line.
const HAND: &[(char, &str)] = &[
    (' ', "..."),
    ('!', "#/#/#/#/#/./#"),
    ('\'', "#/#"),
    ('(', ".#/#./#./#./#./#./.#"),
    (')', "#./.#/.#/.#/.#/.#/#."),
    ('+', "...../...../..#../..#../#####/..#../..#.."),
    (',', "../../../../../.#/.#/#."),
    ('-', "..../..../..../####"),
    ('.', "./././././#/#"),
    ('/', "...#/...#/..#./..#./.#../.#../#..."),
    (':', "././#/#/./#/#"),
    ('&', ".##../#..#./#.#../.#.../#.#.#/#..#./.##.#"),
    (
        '\u{a9}',
        ".#####./#.....#/#..##.#/#.#...#/#..##.#/#.....#/.#####.",
    ),
    ('0', ".###./#...#/#..##/#.#.#/##..#/#...#/.###."),
    ('1', ".#./##./.#./.#./.#./.#./###"),
    ('2', ".###./#...#/....#/...#./..#../.#.../#####"),
    ('3', ".###./#...#/....#/..##./....#/#...#/.###."),
    ('4', "...#./..##./.#.#./#..#./#####/...#./...#."),
    ('5', "#####/#..../####./....#/....#/#...#/.###."),
    ('6', ".###./#..../#..../####./#...#/#...#/.###."),
    ('7', "#####/....#/...#./...#./..#../..#../..#.."),
    ('8', ".###./#...#/#...#/.###./#...#/#...#/.###."),
    ('9', ".###./#...#/#...#/.####/....#/....#/.###."),
    ('A', ".###./#...#/#...#/#####/#...#/#...#/#...#"),
    ('B', "####./#...#/#...#/####./#...#/#...#/####."),
    ('C', ".###./#...#/#..../#..../#..../#...#/.###."),
    ('D', "####./#...#/#...#/#...#/#...#/#...#/####."),
    ('E', "#####/#..../#..../####./#..../#..../#####"),
    ('F', "#####/#..../#..../####./#..../#..../#...."),
    ('G', ".###./#...#/#..../#.###/#...#/#...#/.###."),
    ('H', "#...#/#...#/#...#/#####/#...#/#...#/#...#"),
    ('I', "###/.#./.#./.#./.#./.#./###"),
    ('J', "..###/...#./...#./...#./...#./#..#./.##.."),
    ('K', "#...#/#..#./#.#../##.../#.#../#..#./#...#"),
    ('L', "#..../#..../#..../#..../#..../#..../#####"),
    ('M', "#...#/##.##/#.#.#/#.#.#/#...#/#...#/#...#"),
    ('N', "#...#/##..#/#.#.#/#.#.#/#..##/#...#/#...#"),
    ('O', ".###./#...#/#...#/#...#/#...#/#...#/.###."),
    ('P', "####./#...#/#...#/####./#..../#..../#...."),
    ('Q', ".###./#...#/#...#/#...#/#.#.#/#..#./.##.#"),
    ('R', "####./#...#/#...#/####./#.#../#..#./#...#"),
    ('S', ".###./#...#/#..../.###./....#/#...#/.###."),
    ('T', "#####/..#../..#../..#../..#../..#../..#.."),
    ('U', "#...#/#...#/#...#/#...#/#...#/#...#/.###."),
    ('V', "#...#/#...#/#...#/#...#/#...#/.#.#./..#.."),
    ('W', "#...#/#...#/#...#/#.#.#/#.#.#/##.##/#...#"),
    ('X', "#...#/#...#/.#.#./..#../.#.#./#...#/#...#"),
    ('Y', "#...#/#...#/.#.#./..#../..#../..#../..#.."),
    ('Z', "#####/....#/...#./..#../.#.../#..../#####"),
    ('a', "...../...../.###./....#/.####/#...#/.####"),
    ('b', "#..../#..../####./#...#/#...#/#...#/####."),
    ('c', "..../..../.###/#.../#.../#.../.###"),
    ('d', "....#/....#/.####/#...#/#...#/#...#/.####"),
    ('e', "...../...../.###./#...#/#####/#..../.###."),
    ('\u{eb}', ".#.#./...../.###./#...#/#####/#..../.###."),
    ('f', "..##/.#../####/.#../.#../.#../.#.."),
    ('g', "...../...../.####/#...#/#...#/#...#/.####/....#/.###."),
    ('h', "#..../#..../####./#...#/#...#/#...#/#...#"),
    ('i', "#/./#/#/#/#/#"),
    ('j', ".#/../.#/.#/.#/.#/.#/.#/#."),
    ('k', "#.../#.../#..#/#.#./##../#.#./#..#"),
    ('l', "#./#./#./#./#./#./.#"),
    ('m', "...../...../##.#./#.#.#/#.#.#/#.#.#/#.#.#"),
    ('n', "...../...../####./#...#/#...#/#...#/#...#"),
    ('o', "...../...../.###./#...#/#...#/#...#/.###."),
    ('p', "...../...../####./#...#/#...#/#...#/####./#..../#...."),
    ('q', "...../...../.####/#...#/#...#/#...#/.####/....#/....#"),
    ('r', "..../..../#.##/##../#.../#.../#..."),
    ('s', "...../...../.####/#..../.###./....#/####."),
    ('t', ".#../.#../####/.#../.#../.#../..##"),
    ('u', "...../...../#...#/#...#/#...#/#...#/.####"),
    ('v', "...../...../#...#/#...#/#...#/.#.#./..#.."),
    ('w', "...../...../#...#/#.#.#/#.#.#/#.#.#/.#.#."),
    ('x', "...../...../#...#/.#.#./..#../.#.#./#...#"),
    ('y', "...../...../#...#/#...#/#...#/#...#/.####/....#/.###."),
    ('z', "...../...../#####/...#./..#../.#.../#####"),
];

fn drawn(letter: char) -> &'static str {
    let found = HAND.iter().find(|(one, _)| *one == letter);
    // (A test sees to it that all that is written has its letters.)
    found.map_or("...", |(_, rows)| rows)
}

fn width(letter: char) -> usize {
    drawn(letter).split('/').next().map_or(0, str::len)
}

/// How wide some words are.
pub fn wide(words: &str) -> usize {
    let all: usize = words.chars().map(|c| width(c) + 1).sum();
    all.saturating_sub(1)
}

/// Every pixel of some words, across and down from their corner.
pub fn pixels(words: &str) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut x = 0;
    for letter in words.chars() {
        for (y, row) in drawn(letter).split('/').enumerate() {
            let inked = row.bytes().enumerate().filter(|(_, ink)| *ink == b'#');
            found.extend(inked.map(|(n, _)| (x + n, y)));
        }
        x += width(letter) + 1;
    }
    found
}

/// Words broken into lines no wider than that.
pub fn lines(words: &str, most: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in words.split_whitespace() {
        match lines.last_mut() {
            Some(line) if wide(line) + wide(" ") + 2 + wide(word) <= most => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines
}

/// Some words twice as large, in one long strip `2 * HIGH` high: a byte for
/// each pixel, set or not. The corners between two pixels that only touch
/// are filled in halfway, so that a slant is a slant and not stairs.
pub fn strip(words: &str) -> (usize, Vec<u8>) {
    let (w, h) = (wide(words) + 1, HIGH);
    let mut small = vec![false; w * h];
    for (x, y) in pixels(words) {
        small[y * w + x] = true;
    }
    let at = |x: isize, y: isize| {
        (0..w as isize).contains(&x)
            && (0..h as isize).contains(&y)
            && small[y as usize * w + x as usize]
    };
    let mut large = vec![0u8; 4 * w * h];
    for (n, pixel) in large.iter_mut().enumerate() {
        let (x, y) = ((n % (2 * w)) as isize, (n / (2 * w)) as isize);
        let (sx, sy) = (x / 2, y / 2);
        let (dx, dy) = (x % 2 * 2 - 1, y % 2 * 2 - 1);
        let slants = at(sx + dx, sy) && at(sx, sy + dy) && !at(sx + dx, sy + dy);
        *pixel = if at(sx, sy) || slants { 255 } else { 0 };
    }
    (2 * w, large)
}

/// The name in large letters: how large one is, how thick its strokes are and
/// how far one is from the next.
pub const NAME: &str = "HEXCODE";
const LARGE: (f32, f32) = (37.0, 46.0);
const THICK: f32 = 10.0;
const APART: usize = 5;
pub const NAME_HIGH: usize = LARGE.1 as usize;
pub const NAME_WIDE: usize = NAME.len() * (LARGE.0 as usize + APART) - APART;

/// Whether a point is in a box about the middle whose corners are cut off,
/// `cut` across, at the angle of a hexagon's sides.
fn in_box(x: f32, y: f32, (w, h): (f32, f32), cut: f32) -> bool {
    let (x, y) = (w / 2.0 - x.abs(), h / 2.0 - y.abs());
    x >= 0.0 && y >= 0.0 && x + y * 0.577 >= cut
}

/// Whether a point, from the middle of a large letter, is in it.
fn in_letter(letter: char, x: f32, y: f32) -> bool {
    let (w, h) = LARGE;
    let inner = (w - 2.0 * THICK, h - 2.0 * THICK);
    let left = x < THICK - w / 2.0;
    let ring = || in_box(x, y, LARGE, 11.0) && !in_box(x, y, inner, 4.0);
    match letter {
        'H' => x.abs() > w / 2.0 - THICK || y.abs() < THICK / 2.0,
        'E' => {
            // (Its arms end as the icon's prompt does, at a slant.)
            let arm = y.abs() > h / 2.0 - THICK;
            let end = w / 2.0 - (h / 2.0 - y.abs()) * 0.577;
            let short = y.abs() < THICK / 2.0 && x < w / 2.0 - 8.0 - y.abs() * 0.577;
            let cut = x > 0.0 || in_box(x, y, LARGE, 6.0);
            cut && (left || short || arm && x < end)
        }
        'X' => {
            let far = w / 2.0 - 6.5;
            (x.abs() - 1.5 - y.abs() / (h / 2.0) * (far - 1.5)).abs() < 6.5
        }
        'C' => {
            let mouth = h / 2.0 - THICK - 3.0;
            ring() && !(x > 0.0 && y.abs() < mouth)
        }
        'O' => ring(),
        'D' if x < 0.0 => left || y.abs() > h / 2.0 - THICK,
        'D' => ring(),
        _ => false,
    }
}

/// The name, `NAME_WIDE` by `NAME_HIGH`: whether each pixel is in a letter.
pub fn name() -> Vec<bool> {
    let step = LARGE.0 as usize + APART;
    let letters: Vec<char> = NAME.chars().collect();
    (0..NAME_WIDE * NAME_HIGH)
        .map(|n| {
            let (x, y) = (n % NAME_WIDE, n / NAME_WIDE);
            let along = (x % step) as f32 + 0.5;
            let (x, y, there) = (
                along - LARGE.0 / 2.0,
                y as f32 + 0.5 - LARGE.1 / 2.0,
                along < LARGE.0,
            );
            there && in_letter(letters[n % NAME_WIDE / step], x, y)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_is_drawn_whole() {
        for (letter, rows) in HAND {
            let rows: Vec<&str> = rows.split('/').collect();
            assert!(rows.len() <= HIGH, "{letter}");
            for row in &rows {
                assert_eq!(row.len(), width(*letter), "{letter}");
                assert!(row.bytes().all(|b| b == b'#' || b == b'.'), "{letter}");
            }
            assert_eq!(HAND.iter().filter(|(one, _)| one == letter).count(), 1);
        }
    }

    #[test]
    fn words_are_broken_where_they_fit() {
        let words = "one two three four five six seven";
        let broken = lines(words, 60);
        assert!(broken.len() > 2 && broken.iter().all(|line| wide(line) <= 60));
        assert_eq!(broken.join(" "), words);
        let (wide, strip) = strip("O.");
        assert_eq!(strip.len(), wide * 2 * HIGH);
        assert!(strip.contains(&255));
    }
}
