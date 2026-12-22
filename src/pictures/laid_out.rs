//! What the reader of broken lines makes of the screens there may be.
//!
//! How Claude Code sets out a picture's line is not written down anywhere,
//! and differs between its versions. So the lines are laid out here in the
//! ways its library has (Ink, which has Yoga for the columns and wrap-ansi
//! for the rows in them): as one text or two or three, any of them giving
//! way; with the space at which a row is broken left on it, or taken off;
//! the edges of the columns rounded one way or another, by which one may
//! come to lie over the last cell of the next; plain, set in, or in a box;
//! and in windows from narrow to wide. Of every screen that comes of it no
//! cell may give a path that is not the picture's own.

use std::path::{Path, PathBuf};

use super::*;
use crate::session::char_cells;

/// A character on the screen, and which picture's path it is of, if any.
type Inked = (char, Option<usize>);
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
            let here = 1 + (long as isize - (wide - had) as isize - 1).div_euclid(wide as isize);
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
struct How {
    /// How many texts the line is, and which of them give way.
    shape: usize,
    trim: bool,
    /// The columns' edges are rounded as Yoga does those of a text.
    yoga: bool,
    /// How far it is set in, and whether it is in a box.
    set_in: usize,
    boxed: bool,
}

const SHAPES: usize = 8;

/// The texts of a line, each with whether it gives way; and the room
/// between them.
fn texts(shape: usize, path: &str, size: &str, of: usize) -> (Vec<(Text, bool)>, usize) {
    let of = Some(of);
    let mark = |text: &str| inked(text, None);
    let path = inked(path, of);
    let tail = mark(&format!(" ({size})"));
    let whole = [path.clone(), tail.clone()].concat();
    let begins = mark("\u{203a} [image] ");
    match shape {
        0 => (vec![(begins, true), (path, true), (tail, true)], 0),
        1 => (vec![(begins, false), (path, true), (tail, true)], 0),
        2 => (vec![(begins, false), (path, true), (tail, false)], 0),
        3 => {
            let (begins, size) = (mark("\u{203a} [image]"), mark(&format!("({size})")));
            (vec![(begins, false), (path, true), (size, true)], 1)
        }
        4 => (vec![(begins, false), (whole, true)], 0),
        5 => (vec![(begins, true), (whole, true)], 0),
        6 => {
            let rest = [mark("[image] "), whole].concat();
            (vec![(mark("\u{203a} "), false), (rest, true)], 0)
        }
        _ => (vec![([begins, whole].concat(), true)], 0),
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
fn screen(pictures: &[(&str, &str)], wide: usize, how: How) -> Option<Vec<Vec<Inked>>> {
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
const LISTS: [&[(&str, &str)]; 6] = [
    &[(SHOT, "532.6KB")],
    &[(
        "/private/tmp/work/-Users-someone-repos-project/0c9b0aa3-bb16-4e28-b7a2/shots/tall-3.png",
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
];

/// The files there are: those of the lists, each as large as is written of
/// it, and beside each of them others whose names are a letter or a space
/// more or less.
fn files() -> Vec<(PathBuf, u64)> {
    let mut files = Vec::new();
    for (path, size) in LISTS.iter().flat_map(|list| list.iter()) {
        let (number, unit) = size.split_at(size.len() - 2);
        let unit = if unit == "KB" {
            1024.0
        } else {
            1024.0 * 1024.0
        };
        let bytes = (number.parse::<f64>().unwrap() * unit).round() as u64;
        let path = Path::new("/work").join(path);
        let name: Vec<char> = path
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .chars()
            .collect();
        files.push((path.clone(), bytes));
        for at in 1..name.len() - 4 {
            let other = |name: Vec<char>| path.with_file_name(name.iter().collect::<String>());
            let (mut less, mut more) = (name.clone(), name.clone());
            less.remove(at);
            more.insert(at, 'x');
            files.push((other(less), 7_777 + at as u64));
            files.push((other(more), 8_888 + at as u64));
        }
    }
    files
}

#[test]
fn no_screen_a_marked_line_may_come_to_gives_a_path_that_is_not_its_own() {
    let there = files();
    let names = |dir: &Path| {
        let mut names: Vec<String> = Vec::new();
        for (path, _) in there.iter().filter(|(path, _)| path.starts_with(dir)) {
            let rest = path.strip_prefix(dir).ok()?;
            let name = rest.components().next()?.as_os_str().to_str()?.to_owned();
            if !names.contains(&name) {
                names.push(name);
            }
        }
        Some(names)
    };
    let size = |file: &Path| {
        let found = there.iter().find(|(path, _)| path == file);
        found.map(|(_, size)| *size)
    };
    let files = gaps::Files {
        names: &names,
        size: &size,
    };
    let base = [PathBuf::from("/work")];
    let mut known: std::collections::HashMap<String, Option<PathBuf>> = Default::default();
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
                let first = 40 + (shape * 7 + set_in + usize::from(trim) * 3) % 5;
                for (list, wide) in
                    (LISTS.iter()).flat_map(|list| (first..150).step_by(5).map(move |w| (list, w)))
                {
                    let Some(screen) = screen(list, wide, how) else {
                        continue;
                    };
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
                            let found = find(row, col, |row| rows.get(row).cloned());
                            let found = found.and_then(|found| {
                                let file = known.entry(found.path.clone()).or_insert_with(|| {
                                    match gaps::any(&found.path) {
                                        true => {
                                            gaps::find_among(&files, &found.path, None, &base).ok()
                                        }
                                        false => Some(base[0].join(&found.path)),
                                    }
                                });
                                file.clone()
                            });
                            let own = of.map(|of| base[0].join(list[of].0));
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
    // Nearly every one is read, too. (Not where it was broken within the
    // ending of the name, and lost a letter of that.)
    assert!(lines > 10_000, "{lines}");
    assert!(read * 100 >= lines * 97, "{read} of {lines}");
}
