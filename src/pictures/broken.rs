//! The line Claude Code writes of a picture, `› [image] PATH (SIZE)`, where
//! it broke it over rows of its own.
//!
//! It sets such a line out with the mark, the path and the size side by
//! side, each in a column that goes on below itself when it is too narrow,
//! or with two or all of them as one text. The terminal knows nothing of
//! that: to it each row is a line that ended. So the rows are read here as
//! what they were made from: where the path began, every row that goes on
//! from the same cell, and what of the size is beside it ([`Broken::at`]).
//!
//! Neighbouring columns can overlap by a cell. The space after the mark is
//! then gone, or the last letter of a row of the path; and a space at
//! which a row was broken is gone in any case. The path that comes of it
//! says where (see [`super::gaps`]), and is not one to go by until the
//! file has been found.
//!
//! What is under a marked row and goes on from it is part of its path and
//! of nothing else. Where no path comes of it all, there is none on any of
//! its rows: the end of a path is not a path.

use crate::links::{Row, SPACER, Span, path_char};

use super::{MARK, begins_path, gaps, named_as_picture};

/// How many rows a path may be broken over, the first with them.
pub(super) const ROWS: usize = 16;
/// How a row of a list may begin, before a mark that is not on the row.
const POINTERS: &str = "\u{203a}\u{276f}>\u{2022}\u{25cf}\u{23fa}\u{23bf}*-+";
/// The sides of a box that text may be in.
const SIDES: &str = "\u{2502}\u{2503}\u{2551}|";
/// Files that are pictures and are not shown here: a name that ends so is
/// whole, and what is under it is another.
const OTHERS: [&str; 8] = ["svg", "avif", "ico", "icns", "pdf", "psd", "jxl", "jp2"];

/// A marked line that was broken over rows, as it is on the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Broken {
    /// Its first row, and how many it takes.
    pub first: usize,
    pub rows: usize,
    /// The picture's path, with marks where something may be missing (see
    /// `gaps`); none if no picture's path comes of it.
    pub path: Option<String>,
    /// The cells it is in.
    pub spans: Vec<Span>,
}

/// The part of a row there is text in: within the sides of a box, if it is
/// in one.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Room {
    from: usize,
    to: usize,
    boxed: bool,
}

impl Room {
    fn of(row: &[char]) -> Option<Self> {
        let from = row.iter().position(|c| *c != ' ')?;
        let last = row.iter().rposition(|c| *c != ' ')?;
        let boxed = last > from && SIDES.contains(row[from]) && row[last] == row[from];
        Some(match boxed {
            true => Self {
                from: from + 1,
                to: last,
                boxed,
            },
            false => Self {
                from: 0,
                to: row.len(),
                boxed,
            },
        })
    }

    /// The cells of another row, to where text ends in it; none if it is not
    /// in the same box.
    fn cells<'a>(&self, row: &'a [char]) -> Option<&'a [char]> {
        let side = |at: usize| row.get(at).is_some_and(|c| SIDES.contains(*c));
        if self.boxed && !(side(self.from - 1) && side(self.to)) {
            return None;
        }
        row.get(..self.to.min(row.len()))
    }
}

/// The first cell with anything in it, from one on.
fn next(row: &[char], from: usize) -> Option<usize> {
    (from..row.len()).find(|at| row[*at] != ' ')
}

/// Where the text of a row ends, that begins at one cell.
fn end(row: &[char], from: usize) -> usize {
    let last = row.iter().rposition(|c| *c != ' ').map_or(0, |at| at + 1);
    last.max(from)
}

fn text(cells: &[char]) -> String {
    cells.iter().filter(|c| **c != SPACER).collect()
}

/// How a marked line begins.
struct Begins {
    /// The first cell of its text, and that of the mark; and where the
    /// path begins, unless the row has nothing after the mark.
    base: usize,
    mark: usize,
    left: Option<usize>,
    /// How much of the mark is on the row: all of it, unless its column is
    /// narrower than it is, and it goes on below itself.
    marked: usize,
}

/// How much of the mark is written from a cell on.
fn mark_at(row: &[char], at: usize) -> usize {
    let same = |(c, m): &(&char, char)| c.eq_ignore_ascii_case(m);
    row[at..].iter().zip(MARK.chars()).take_while(same).count()
}

/// Whether the rows of the mark's column come to the mark, put together: the
/// last letter of each may be covered.
fn is_mark(rows: &str) -> bool {
    let mut rest = rows.chars().map(|c| c.to_ascii_lowercase()).peekable();
    let there = (MARK.chars())
        .filter(|m| rest.next_if_eq(m).is_some())
        .count();
    rest.peek().is_none() && (there >= 6 || (there >= 4 && rows.ends_with(']')))
}

impl Begins {
    /// The line that begins on a row, given the row and those after it.
    fn on(row: &[char], room: Room, below: &[Vec<char>]) -> Option<Self> {
        let base = next(row, room.from).filter(|at| *at < room.to)?;
        let whole = MARK.chars().count();
        let pointed = POINTERS.contains(row[base]);
        if let Some(mark) = (base..room.to).find(|at| mark_at(row, *at) == whole) {
            // (After a pointer or the like, at the most: not in a sentence.)
            if row[base..mark].iter().any(|c| c.is_alphanumeric()) {
                return None;
            }
            let left = next(row, mark + whole).filter(|at| *at < room.to);
            // (Right after it, nothing but a path.)
            let close = left == Some(mark + whole);
            if close && !row[mark + whole].is_alphanumeric() && !"/~._".contains(row[mark + whole])
            {
                return None;
            }
            return Some(Self {
                base,
                mark,
                left,
                marked: whole,
            });
        }
        // Not all of it is here: what is on the rows below is to complete
        // it, before the cell the path begins in.
        let mark = match pointed {
            true => next(row, base + 1).unwrap_or(base + 1),
            false => base,
        };
        let marked = match mark < room.to {
            true => mark_at(row, mark),
            false => 0,
        };
        let left = match marked {
            0 if pointed => mark,
            0 | 1 => return None,
            _ => next(row, mark + marked)?,
        };
        if left >= room.to || left < base + 2 {
            return None;
        }
        // (Close to a mark that is cut there can only be a path.)
        let mut first = row[left..room.to].split(|c| " (".contains(*c));
        if !first.next()?.iter().all(|c| path_char(*c) || *c == SPACER) {
            return None;
        }
        let mut margin = text(row.get(mark..left.min(mark + marked))?);
        let mut below = below.iter().take(3);
        while !is_mark(&margin) {
            let cells = room.cells(below.next()?)?;
            if next(cells, room.from)? < base {
                return None;
            }
            margin.extend(cells.get(base..left)?.iter().filter(|c| **c != ' '));
        }
        Some(Self {
            base,
            mark: base,
            left: Some(left),
            marked,
        })
    }
}

/// What of the size is seen beside the path, in a column of its own.
#[derive(Default)]
struct Size {
    /// The cell its bracket is in.
    at: Option<usize>,
    /// It, as far as it has been read: `(478.1K`.
    said: String,
    /// Whether it was ever beside the path, and not at its end.
    beside: bool,
}

/// Whether some text may be a size in brackets, or the beginning of one.
fn size_so_far(said: &str) -> bool {
    let Some(inside) = said.strip_prefix('(') else {
        return false;
    };
    let digits = |c: char| c.is_ascii_digit() || ".,".contains(c);
    let unit = inside.trim_start_matches(digits).trim_start();
    if inside.len() > 16 || (!unit.is_empty() && !inside.starts_with(|c: char| digits(c))) {
        return false;
    }
    let (unit, over) = match unit.strip_suffix(')') {
        Some(unit) => (unit, true),
        None => (unit, false),
    };
    // (As Claude Code writes them, and no other: what is beside it may be
    // the last letter of the path.)
    let known = ["b", "kb", "mb", "gb", "bytes", "byte"];
    let unit = unit.to_ascii_lowercase();
    match over {
        true => {
            let digits = inside.chars().any(|c| c.is_ascii_digit());
            digits && known.contains(&unit.trim())
        }
        false => known.iter().any(|known| known.starts_with(&unit)),
    }
}

impl Size {
    fn is_whole(&self) -> bool {
        self.said.ends_with(')')
    }

    /// Take what there is of it at the end of a row whose path begins at
    /// `left`. Returns where the path's own text ends; none if there is
    /// something else on the row.
    fn take(&mut self, row: &[char], left: usize, to: usize) -> Option<usize> {
        let row = &row[..to];
        let stop = end(row, left);
        let trimmed = |stop: usize| {
            let last = row[left..stop].iter().rposition(|c| *c != ' ');
            last.map_or(left, |at| left + at + 1)
        };
        match self.at {
            // Its beginning: a bracket, and all that follows it.
            None => {
                let Some(open) = (left..stop).rev().find(|at| row[*at] == '(') else {
                    return Some(stop);
                };
                let said = text(&row[open..stop]);
                if !size_so_far(&said) {
                    return Some(stop);
                }
                (self.at, self.said) = (Some(open), said);
                Some(trimmed(open))
            }
            // The rest of it, below its beginning: from the same cell, or
            // the one before it (where the space was).
            Some(at) => {
                if stop <= at.saturating_sub(1) {
                    return Some(stop);
                }
                for from in [at.saturating_sub(1), at] {
                    let from = from.max(left);
                    if from >= stop || row[from] == ' ' {
                        continue;
                    }
                    let said = format!("{}{}", self.said, text(&row[from..stop]));
                    if !self.is_whole() && size_so_far(&said) {
                        self.said = said;
                        return Some(trimmed(from));
                    }
                }
                // (A row of the path that is a cell wider than one with
                // something beside it.)
                (stop <= at + 1).then_some(stop)
            }
        }
    }
}

/// Whether what there is of a path is a picture's name that ends here: with
/// what follows on the next row, if anything does.
fn is_done(path: &str, after: Option<&str>) -> bool {
    // (`.tif`, which may be `.tiff`.)
    let more = after.is_some_and(|after| {
        let after = after.split(' ').next().unwrap_or_default();
        path.to_ascii_lowercase().ends_with(".tif") && after.eq_ignore_ascii_case("f")
    });
    named_as_picture(path) && !more
}

/// Whether a name is that of a file that is not shown as a picture.
fn is_other(path: &str) -> bool {
    let kind = path.rsplit_once('.').map(|(_, kind)| kind);
    kind.is_some_and(|kind| OTHERS.contains(&kind.to_ascii_lowercase().as_str()))
}

impl Broken {
    /// The marked line that begins on a row, if it is one that was broken;
    /// one that is whole on its row is not, nor is one the terminal itself
    /// wrapped.
    pub(super) fn at(first: usize, read: &mut impl FnMut(usize) -> Option<Row>) -> Option<Self> {
        // (Nearly every row is none, and the rest is not read for it.)
        let row = read(first).filter(|row| !row.wrapped)?.cells;
        let room = Room::of(&row)?;
        let base = next(&row, room.from)?;
        let marked = |row: &[char]| {
            let mut twos = row.windows(2);
            twos.any(|two| two[0] == '[' && matches!(two[1], 'i' | 'I'))
        };
        if !marked(&row) {
            // (The mark may be on the next, below its pointer.)
            let next = read(first + 1).filter(|_| POINTERS.contains(row[base]))?;
            if !marked(&next.cells) {
                return None;
            }
        }
        let mut below: Vec<Vec<char>> = Vec::new();
        for at in first + 1..first + ROWS {
            match read(at) {
                Some(row) if !row.wrapped && next(&row.cells, 0).is_some() => below.push(row.cells),
                _ => break,
            }
        }
        let begins = Begins::on(&row, room, &below)?;
        Self::read(first, &row, room, &below, &begins)
    }

    fn read(
        first: usize,
        row: &[char],
        room: Room,
        below: &[Vec<char>],
        begins: &Begins,
    ) -> Option<Self> {
        let whole = MARK.chars().count();
        let slim = begins.marked < whole;
        let mut size = Size::default();
        // (What a row says, if it is one of these.)
        let says = |n: usize| {
            let cells = below.get(n).and_then(|row| room.cells(row));
            let said = cells.and_then(|cells| cells.get(room.from..)).map(text);
            said.map_or(String::new(), |said| said.trim().to_owned())
        };
        // Each row of the path: the row, its cells and its text.
        let mut parts: Vec<(usize, usize, usize, String)> = Vec::new();
        if let Some(left) = begins.left {
            let stop = size.take(row, left, room.to)?;
            let path = text(&row[left..stop]);
            if path.contains("  ") {
                return None;
            }
            size.beside = size.at.is_some();
            if is_done(&path, None) && !slim {
                // Whole: read as any other text is, unless there is a space
                // in it, of which a size after it is the end.
                let sized = size.beside || size_so_far(&says(0));
                let spaced = sized && path.contains(' ');
                return spaced.then(|| Self::of(first, vec![(0, left, stop, path)], &size, true));
            }
            // Another kind of file, or words, or a picture and words.
            let first_word = path.split(' ').next().unwrap_or_default();
            if is_other(&path)
                || (named_as_picture(first_word) && first_word != path)
                || !(begins_path(first_word) || (size.beside && first_word == path))
            {
                return None;
            }
            let done = is_done(&path, None);
            parts.push((0, left, stop, path));
            if done {
                return Some(Self::of(first, parts, &size, true));
            }
        }
        // Where the rows that follow begin, once the first of them has.
        let mut from: Option<usize> = begins.left.filter(|_| size.beside || slim);
        let mut done = false;
        for (n, row) in below.iter().enumerate() {
            let Some(cells) = room.cells(row) else { break };
            let mut starts = match next(cells, room.from) {
                Some(at) => at,
                None => break,
            };
            // (The rest of the mark, in its own column.)
            if slim && let Some(left) = begins.left.filter(|left| starts < *left) {
                starts = match next(cells, left) {
                    Some(at) => at,
                    None => break,
                };
            } else if (room.from..room.to.min(cells.len())).any(|at| mark_at(cells, at) == whole) {
                break;
            }
            // From the cell the others do, or one further in, where the row
            // was broken at a space and has kept it.
            let at = match from {
                Some(at) if starts == at || starts == at + 1 => at,
                Some(_) => break,
                None => match begins.left {
                    Some(left) if starts == left + 1 => left,
                    _ if starts == begins.mark + 1 => begins.mark,
                    _ if starts == begins.base + 1 => begins.base,
                    _ => starts,
                },
            };
            let had = size.at;
            let was_whole = size.is_whole();
            let Some(stop) = size.take(cells, at, room.to.min(cells.len())) else {
                break;
            };
            // (A size of its own, below one that was whole: another line.)
            if was_whole && end(cells, at) > stop {
                break;
            }
            let path = text(&cells[at..stop]);
            // (With nothing of the path on it, or with more on it than that.)
            if path.trim().is_empty() || path.trim().contains("  ") {
                break;
            }
            if begins.left.is_none() && parts.is_empty() && !begins_path(path.trim()) {
                break;
            }
            from = Some(at);
            parts.push((n + 1, at, stop, path));
            let so_far: String = parts.iter().map(|part| part.3.as_str()).collect();
            if is_done(&so_far, Some(&says(n + 1))) {
                // A size a space after the path is at its end; anywhere
                // else it is in a column of its own.
                size.beside |= size
                    .at
                    .is_some_and(|size| had.is_none() && size != stop + 1);
                done = true;
                break;
            }
            size.beside |= size.at.is_some();
        }
        // With no size anywhere it is not such a line, unless it goes on
        // from the very cell it began in.
        if done && size.at.is_none() {
            let said = says(parts.last().map_or(0, |part| part.0));
            if size_so_far(&said) {
                size.said = said;
            }
        }
        let aligned = begins.left.is_some_and(|left| {
            parts.len() > 1
                && parts
                    .iter()
                    .all(|part| part.1 == left && !part.3.contains(' '))
        });
        if size.said.is_empty() && !aligned && !slim {
            return None;
        }
        done &= !size.said.is_empty();
        // (Nothing goes on from it: read as it stands, unless it was cut.)
        if !done && parts.len() < 2 && !size.beside && !slim {
            return None;
        }
        Some(Self::of(first, parts, &size, done))
    }

    fn of(
        first: usize,
        parts: Vec<(usize, usize, usize, String)>,
        size: &Size,
        done: bool,
    ) -> Self {
        let rows = parts.last().map_or(0, |part| part.0) + 1;
        let spans = (parts.iter())
            .map(|(row, from, to, _)| Span {
                row: (first + row) as u16,
                start: *from as u16,
                end: *to as u16,
            })
            .collect();
        let texts: Vec<String> = parts.into_iter().map(|part| part.3).collect();
        let said = size.said.trim_matches(['(', ')']);
        Self {
            first,
            rows,
            path: done
                .then(|| gaps::joined(&texts, size.beside, said))
                .filter(|path| super::may_be_path(&gaps::plain(path))),
            spans,
        }
    }

    /// The broken line a row is part of, if it is of one. (From above: a
    /// row may have the mark on it, and the line have begun before it.)
    pub(super) fn around(row: usize, read: &mut impl FnMut(usize) -> Option<Row>) -> Option<Self> {
        let mut at = row.saturating_sub(ROWS - 1);
        while at <= row {
            at += match Self::at(at, read) {
                Some(broken) if row < at + broken.rows => return Some(broken),
                Some(broken) => broken.rows,
                None => 1,
            };
        }
        None
    }
}
