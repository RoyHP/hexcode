//! What the reader of broken lines makes of the screens there may be.
//!
//! How Claude Code sets out a picture's line is not written down anywhere,
//! and differs between its versions. So the lines are laid out here in the
//! ways its library has (Ink, which has Yoga for the columns and wrap-ansi
//! for the rows in them): as one text or as up to four, any of them giving
//! way; with the space at which a row is broken left on it, or taken off;
//! the edges of the columns rounded one way or another, by which one may
//! come to lie over the last cell of the next; plain, set in, or in a box;
//! and in windows from narrow to wide. Of every screen that comes of it no
//! cell may be a link to a file that is not the picture's own, with files
//! there that are called nearly as it is, and, in the folder the session
//! works in, as each of the rows its path was broken into.
//!
//! The same screens are shown to a terminal, with files on the disk and the
//! window made narrower and wider, in `session::picture_lines`.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use super::*;
use crate::{links::SPACER, session::char_cells};

/// A character on the screen, and which picture's path it is of, if any.
pub type Inked = (char, Option<usize>);
type Text = Vec<Inked>;

fn inked(text: &str, of: Option<usize>) -> Text {
    text.chars().map(|c| (c, of)).collect()
}

fn cells(text: &[Inked]) -> usize {
    text.iter().map(|(c, _)| usize::from(char_cells(*c))).sum()
}

/// A text broken over rows of so many cells: at spaces, and within a word
/// that is longer than a row.
fn wrap(text: &[Inked], wide: usize, trim: bool) -> Vec<Text> {
    let wide = wide.max(1);
    let mut rows: Vec<Text> = vec![Vec::new()];
    for (n, word) in text.split(|(c, _)| *c == ' ').enumerate() {
        let mut row = rows.pop().unwrap();
        if trim {
            row = row.into_iter().skip_while(|(c, _)| *c == ' ').collect();
        }
        rows.push(row);
        let mut had = cells(rows.last().unwrap());
        if n > 0 {
            if had >= wide && !trim {
                rows.push(Vec::new());
                had = 0;
            }
            if had > 0 || !trim {
                // (The space before this word, whoever's it is.)
                let at = word.as_ptr() as usize - text.as_ptr() as usize;
                let at = at / std::mem::size_of::<Inked>();
                rows.last_mut().unwrap().push(text[at - 1]);
                had += 1;
            }
        }
        let long = cells(word);
        if long > wide {
            let left = wide as isize - had as isize;
            let here = 1 + (long as isize - left - 1).div_euclid(wide as isize);
            if ((long - 1) / wide) < here.max(0) as usize {
                rows.push(Vec::new());
            }
            let mut at = cells(rows.last().unwrap());
            for (n, c) in word.iter().enumerate() {
                let cell = usize::from(char_cells(c.0));
                if at + cell > wide {
                    rows.push(Vec::new());
                    at = 0;
                }
                rows.last_mut().unwrap().push(*c);
                at += cell;
                if at == wide && n + 1 < word.len() {
                    rows.push(Vec::new());
                    at = 0;
                }
            }
            continue;
        }
        if had + long > wide && had > 0 && long > 0 {
            rows.push(Vec::new());
        }
        rows.last_mut().unwrap().extend(word);
    }
    if trim {
        for row in &mut rows {
            while row.last().is_some_and(|(c, _)| *c == ' ') {
                row.pop();
            }
        }
    }
    rows
}

#[derive(Clone, Copy, Debug)]
pub struct How {
    /// How many texts the line is, and which of them give way.
    pub shape: usize,
    pub trim: bool,
    /// The columns' edges are rounded as Yoga does those of a text.
    pub yoga: bool,
    /// How far it is set in, and whether it is in a box.
    pub set_in: usize,
    pub boxed: bool,
}

pub const SHAPES: usize = 11;

/// The texts of a line, each with whether it gives way; and the room
/// between them.
fn texts(shape: usize, path: &str, size: &str, of: usize) -> (Vec<(Text, bool)>, usize) {
    let (of, name) = (Some(of), path);
    let mark = |text: &str| inked(text, None);
    let path = inked(path, of);
    let tail = mark(&format!(" ({size})"));
    let whole = [path.clone(), tail.clone()].concat();
    let word = if film::named_as_film(name) || crate::reading::named_as_text(name) {
        "[file]"
    } else {
        "[image]"
    };
    let begins = mark(&format!("\u{203a} {word} "));
    match shape {
        0 => (vec![(begins, true), (path, true), (tail, true)], 0),
        1 => (vec![(begins, false), (path, true), (tail, true)], 0),
        2 => (vec![(begins, false), (path, true), (tail, false)], 0),
        3 => {
            let begins = mark(&format!("\u{203a} {word}"));
            let size = mark(&format!("({size})"));
            (vec![(begins, false), (path, true), (size, true)], 1)
        }
        4 => (vec![(begins, false), (whole, true)], 0),
        5 => (vec![(begins, true), (whole, true)], 0),
        6 => {
            let rest = [mark(&format!("{word} ")), whole].concat();
            (vec![(mark("\u{203a} "), false), (rest, true)], 0)
        }
        7 => (vec![([begins, whole].concat(), true)], 0),
        8 => {
            let (pointer, mark) = (mark("\u{2022} "), mark(&format!("{word} ")));
            (
                vec![(pointer, false), (mark, true), (path, true), (tail, true)],
                0,
            )
        }
        9 => (
            vec![
                (mark(&format!("{word} ")), true),
                (path, true),
                (tail, true),
            ],
            0,
        ),
        _ => {
            let (pointer, image) = (mark("\u{203a}"), mark(word));
            let size = mark(&format!("({size})"));
            (
                vec![
                    (pointer, false),
                    (image, false),
                    (path, true),
                    (size, false),
                ],
                1,
            )
        }
    }
}

/// The texts side by side, each in its column: where that begins, and its
/// rows.
fn side_by_side(
    texts: &[(Text, bool)],
    wide: usize,
    gap: usize,
    how: How,
) -> Vec<(usize, Vec<Text>)> {
    let natural = |text: &Text| match cells(text) {
        own if own <= wide => own,
        _ => (wrap(text, wide, how.trim).iter())
            .map(|row| cells(row))
            .max()
            .unwrap_or(0),
    };
    let basis: Vec<f64> = texts.iter().map(|(text, _)| natural(text) as f64).collect();
    let free = wide as f64 - basis.iter().sum::<f64>() - (gap * (texts.len() - 1)) as f64;
    let give = |n: usize| if texts[n].1 { basis[n] } else { 0.0 };
    let all: f64 = (0..texts.len()).map(give).sum();
    let mut at = 0.0;
    let mut out = Vec::new();
    for (n, (text, _)) in texts.iter().enumerate() {
        let less = if free < 0.0 && all > 0.0 {
            free * give(n) / all
        } else {
            0.0
        };
        let (from, to) = (at, at + (basis[n] + less).max(0.0));
        let (left, right) = if how.yoga {
            let whole = ((to - from) - (to - from).round()).abs() <= 1e-4;
            let right = if whole {
                (to + 1e-4).floor()
            } else {
                (to - 1e-4).ceil()
            };
            ((from + 1e-4).floor(), right)
        } else {
            ((from + 0.5).floor(), (to + 0.5).floor())
        };
        let column = (right - left) as usize;
        let rows = match cells(text) <= column {
            true => vec![text.clone()],
            false => wrap(text, column, how.trim),
        };
        out.push((left as usize, rows));
        at = to + gap as f64;
    }
    out
}

/// The screen that some pictures' lines come to in a window so wide; none
/// where there is no room for any.
pub fn screen(pictures: &[(&str, &str)], wide: usize, how: How) -> Option<Vec<Vec<Inked>>> {
    let edge = if how.boxed { 2 } else { 0 };
    let room = wide.checked_sub(how.set_in + 2 * edge)?;
    if room < 12 {
        return None;
    }
    let mut screen: Vec<Vec<Inked>> = Vec::new();
    for (of, (path, size)) in pictures.iter().enumerate() {
        let (texts, gap) = texts(how.shape, path, size, of);
        let columns = side_by_side(&texts, room, gap, how);
        let high = columns.iter().map(|(_, rows)| rows.len()).max()?;
        let mut lines = vec![vec![(' ', None); wide]; high];
        for (left, rows) in columns {
            for (line, row) in lines.iter_mut().zip(rows) {
                let mut at = how.set_in + edge + left;
                for (c, of) in row {
                    let cell = usize::from(char_cells(c));
                    if at + cell <= wide {
                        line[at] = (c, of);
                        if cell == 2 {
                            line[at + 1] = (SPACER, of);
                        }
                    }
                    at += cell;
                }
            }
        }
        screen.extend(lines);
    }
    if how.boxed {
        for line in &mut screen {
            line[how.set_in] = ('\u{2502}', None);
            line[wide - 1] = ('\u{2502}', None);
        }
    }
    Some(screen)
}

const SHOT: &str = "/private/tmp/work/shots/button-3-tag-under-the-window.png";
const LISTS: [&[(&str, &str)]; 12] = [
    &[
        (
            "/private/tmp/work/5d1e7c42-90ab-4f36-a1c8/scratchpad/android-rewrite-prompt.md",
            "4.8KB",
        ),
        ("docs/what is left of the plan.markdown", "1.2MB"),
        ("/tmp/b.md", "12 bytes"),
    ],
    &[(
        "/private/tmp/work/5d1e7c42-90ab-4f36-a1c8/out/film-valentine.mp4",
        "3.2MB",
    )],
    &[
        (SHOT, "532.6KB"),
        ("/Users/someone/My Films/the panel, opened.mov", "18.4MB"),
        ("out/how-it-goes-from-the-beginning-to-its-end.m4v", "900KB"),
    ],
    &[(SHOT, "532.6KB")],
    &[(
        "/private/tmp/work/-Users-someone-repos-project/5d1e7c42-90ab-4f36-a1c8/shots/tall-3.png",
        "1.2MB",
    )],
    &[(
        "/Users/someone/Library/Application Support/My Shots/tall one of the window.png",
        "478.1KB",
    )],
    &[(
        "/Users/someone/\u{5199}\u{771f}/\u{7a93}\u{306e}\u{4e0b}\u{306e}\u{30dc}\u{30bf}\u{30f3}-3.png",
        "88KB",
    )],
    &[
        (SHOT, "532.6KB"),
        (
            "/private/tmp/work/shots/button-4-the-same-in-a-small-window.png",
            "64KB",
        ),
        ("/tmp/b.png", "12.5KB"),
        ("/private/tmp/work/shots/x.png", "9.9MB"),
    ],
    &[(
        "docs/pictures/the-panel-with-changes-and-its-list.png",
        "201.3KB",
    )],
    &[
        (
            "/Users/someone/a (copy)/[old] shots/tall one (2).jpeg",
            "733 bytes",
        ),
        ("/Users/someone/it's \"here\"/a.b.c.gif", "11.3MB"),
    ],
    &[
        ("shots/2026/map-of-the-streets.tiff", "20KB"),
        ("../shots/app (3KB) old.webp", "389.5KB"),
    ],
    &[(
        "shots/very-long-name-that-goes-on-and-on-and-is-broken-over-many-rows-in-a-narrow-window.PNG",
        "16.8MB",
    )],
];

/// How many bytes a size is of, as it is written.
pub fn bytes(size: &str) -> u64 {
    let digits = size
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap();
    let (number, unit) = size.split_at(digits);
    let unit = match unit.trim() {
        "KB" => 1024.0,
        "MB" => 1024.0 * 1024.0,
        _ => 1.0,
    };
    (number.parse::<f64>().unwrap() * unit).round() as u64
}

/// The files beside a picture that are called nearly as it is: with a letter
/// or a space more or less, at every place of its name.
pub fn like(path: &Path) -> Vec<(PathBuf, u64)> {
    let name: Vec<char> = path
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .chars()
        .collect();
    let other = |name: Vec<char>| path.with_file_name(name.iter().collect::<String>());
    let mut files = Vec::new();
    for at in 1..name.len() - 4 {
        let (mut less, mut more) = (name.clone(), name.clone());
        less.remove(at);
        more.insert(at, 'x');
        files.push((other(less), 7_777 + at as u64));
        files.push((other(more), 8_888 + at as u64));
    }
    files
}

/// What is on each row of a screen of each picture's path, but for its
/// first: what a file would be called that is the end of one by itself.
pub fn ends(screen: &[Vec<Inked>], pictures: usize) -> Vec<String> {
    let mut ends = Vec::new();
    for of in 0..pictures {
        let rows = screen.iter().map(|line| {
            let own = line
                .iter()
                .filter(|(c, own)| *own == Some(of) && *c != SPACER);
            own.map(|(c, _)| *c).collect::<String>().trim().to_owned()
        });
        // (And the last word of each: what stands by itself in a row.)
        for row in rows.filter(|row| !row.is_empty()).skip(1) {
            let word = row.rsplit(' ').next().unwrap_or_default().to_owned();
            ends.extend([row, word].into_iter().filter(|end| !end.contains('/')));
        }
    }
    ends
}

#[derive(Default)]
struct Disk {
    dirs: HashMap<PathBuf, Vec<String>>,
    files: HashMap<PathBuf, u64>,
}

impl Disk {
    fn put(&mut self, path: PathBuf, size: u64) {
        let mut at = path.as_path();
        while let (Some(up), Some(name)) = (at.parent(), at.file_name()) {
            let names = self.dirs.entry(up.to_owned()).or_default();
            let name = name.to_str().unwrap();
            if !names.iter().any(|known| known == name) {
                names.push(name.to_owned());
            }
            at = up;
        }
        self.files.insert(path, size);
    }
}

/// The file a cell is a link to, as `Session::find_link` has it.
fn link(rows: &[Row], at: (usize, usize), disk: &Disk, ends: &[PathBuf]) -> Option<PathBuf> {
    let base = [PathBuf::from("/work")];
    let read = |row: usize| rows.get(row).cloned();
    let is_file = |path: &PathBuf| disk.files.contains_key(path) || ends.contains(path);
    let on_disk = |path: &str| {
        links::path_candidates(path, None, &base)
            .into_iter()
            .find(is_file)
    };
    let file = || on_disk(&links::find_path(at.0, at.1, read)?.path);
    match written(at.0, at.1, read) {
        Written::Part => None,
        Written::Nothing => file(),
        Written::Run(text) => on_disk(&text.path).or_else(file),
        Written::Marked(text) if !gaps::any(&text.path) => on_disk(&text.path),
        Written::Marked(text) => {
            let names = |dir: &Path| {
                let mut names = disk.dirs.get(dir).cloned();
                let ends = ends.iter().filter(|end| end.parent() == Some(dir));
                let ends = ends.filter_map(|end| end.file_name()?.to_str().map(str::to_owned));
                names.get_or_insert_default().extend(ends);
                names
            };
            let files = gaps::Files {
                names: &names,
                size: &|path| {
                    disk.files
                        .get(path)
                        .copied()
                        .or(ends.contains(&path.to_owned()).then_some(31))
                },
                within: gaps::LONG,
            };
            gaps::find_among(&files, &text.path, None, &base).ok()
        }
    }
}

#[test]
fn no_screen_a_marked_line_may_come_to_is_a_link_to_a_file_that_is_not_its_own() {
    let mut disk = Disk::default();
    for (path, size) in LISTS.iter().flat_map(|list| list.iter()) {
        let path = Path::new("/work").join(path);
        for (path, size) in like(&path) {
            disk.put(path, size);
        }
        disk.put(path, bytes(size));
    }
    let (mut lines, mut read) = (0, 0);
    for shape in 0..SHAPES {
        for (set_in, boxed) in [(0, false), (5, false), (2, true)] {
            for (trim, yoga) in [(false, false), (false, true), (true, false), (true, true)] {
                let how = How {
                    shape,
                    trim,
                    yoga,
                    set_in,
                    boxed,
                };
                // (Not each of them at every width: each has its own.)
                let first = 30 + (shape * 7 + set_in + usize::from(trim) * 3) % 11;
                for (list, wide) in (LISTS.iter())
                    .flat_map(|list| (first..150).step_by(11).map(move |wide| (list, wide)))
                {
                    let Some(screen) = screen(list, wide, how) else {
                        continue;
                    };
                    let ends: Vec<PathBuf> = (ends(&screen, list.len()).iter())
                        .map(|end| Path::new("/work").join(end))
                        .collect();
                    let rows: Vec<Row> = (screen.iter())
                        .map(|line| Row {
                            cells: line.iter().map(|(c, _)| *c).collect(),
                            wrapped: false,
                        })
                        .collect();
                    let mut seen = vec![None; list.len()];
                    for (row, line) in screen.iter().enumerate() {
                        for (col, (c, of)) in line.iter().enumerate() {
                            // (Where a run begins and ends, and here and there.)
                            let edge = |at: Option<usize>| {
                                at.and_then(|at| line.get(at)).is_none_or(|(_, o)| o != of)
                            };
                            if " \0".contains(*c)
                                || !(edge(col.checked_sub(1))
                                    || edge(Some(col + 1))
                                    || col % 9 == 4)
                            {
                                continue;
                            }
                            let found = link(&rows, (row, col), &disk, &ends);
                            let own = of.map(|of| Path::new("/work").join(list[of].0));
                            assert!(
                                found.is_none() || found == own,
                                "{how:?} {wide} wide, {row},{col}: {found:?}\n{}",
                                rows.iter()
                                    .map(|row| row.cells.iter().collect::<String>() + "\n")
                                    .collect::<String>()
                            );
                            if let Some(of) = of {
                                let all = seen[*of].get_or_insert(true);
                                *all &= found.is_some();
                            }
                        }
                    }
                    lines += seen.len();
                    read += seen.iter().filter(|seen| **seen == Some(true)).count();
                }
            }
        }
    }
    // Nearly every one is a link, too. (Not where it was broken within the
    // ending of the name, and lost a letter of that.)
    assert!(lines > 10_000, "{lines}");
    assert!(read * 100 >= lines * 95, "{read} of {lines}");
}
