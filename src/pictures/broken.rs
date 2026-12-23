//! The line Claude Code writes of a picture, `› [image] PATH (SIZE)`, where
//! it broke it over rows of its own; or of any other file, `› [file] PATH
//! (SIZE)`, which is read here if it is a film or a Markdown file.
//!
//! It sets such a line out with the mark, the path and the size side by
//! side, each in a column that goes on below itself when it is too narrow,
//! or with two or all of them as one text. The terminal knows nothing of
//! that: to it each row is a line that ended (and one that it may itself
//! have wrapped since, in a window made narrower: see [`super::lines`]). So
//! the lines are read here as what they were made from: where the path
//! began, every line that goes on from the same cell, and what of the size
//! is beside it ([`Broken::at`]).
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

use super::{
    MARKS, begins_path, gaps,
    lines::{Line, Lines},
    named_to_be_seen,
};

/// How many lines a path may be broken over, the first with them.
pub(super) const LINES: usize = 64;
/// How a line of a list may begin, before a mark that is not on the row.
const POINTERS: &str = "\u{203a}\u{276f}>\u{2022}\u{25cf}\u{23fa}\u{23bf}*-+";
/// The sides of a box that text may be in.
const SIDES: &str = "\u{2502}\u{2503}\u{2551}|";
/// Files that are pictures and are not shown here: a name that ends so is
/// whole, and what is under it is another.
const OTHERS: [&str; 11] = [
    "svg", "avif", "ico", "icns", "pdf", "psd", "jxl", "jp2", "webm", "mkv", "avi",
];

/// A marked line that was broken over several, as it is on the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Broken {
    /// How many lines it takes.
    pub lines: usize,
    /// The picture's path, with marks where something may be missing (see
    /// `gaps`); none if no picture's path comes of it.
    pub path: Option<String>,
    /// The cells it is in.
    pub spans: Vec<Span>,
}

/// The part of a line there is text in: within the sides of a box, if it is
/// in one.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Room {
    from: usize,
    /// (Without a box, as far as the line goes.)
    to: usize,
    boxed: bool,
}

impl Room {
    fn of(line: &[char]) -> Option<Self> {
        let from = line.iter().position(|c| *c != ' ')?;
        let last = line.iter().rposition(|c| *c != ' ')?;
        let boxed = last > from && SIDES.contains(line[from]) && line[last] == line[from];
        Some(match boxed {
            true => Self {
                from: from + 1,
                to: last,
                boxed,
            },
            false => Self {
                from: 0,
                to: usize::MAX,
                boxed,
            },
        })
    }

    /// The cells of another line, to where text ends in it; none if it is
    /// not in the same box.
    fn cells<'a>(&self, line: &'a [char]) -> Option<&'a [char]> {
        if !self.boxed {
            return Some(line);
        }
        let side = |at: &usize| line.get(*at).is_some_and(|c| SIDES.contains(*c));
        // (A wide character that is half covered moves the other side of its
        // line along by a cell.)
        let to = [self.to, self.to + 1, self.to - 1].into_iter().find(side)?;
        side(&(self.from - 1)).then(|| &line[..to])
    }
}

/// The first cell with anything in it, from one on.
fn next(cells: &[char], from: usize) -> Option<usize> {
    (from..cells.len()).find(|at| cells[*at] != ' ')
}

/// Where the text of a line ends, that begins at one cell.
fn end(cells: &[char], from: usize) -> usize {
    let last = cells.iter().rposition(|c| *c != ' ').map_or(0, |at| at + 1);
    last.max(from)
}

fn text(cells: &[char]) -> String {
    cells.iter().filter(|c| **c != SPACER).collect()
}

/// How a marked line begins.
struct Begins {
    /// The mark it has.
    word: &'static str,
    /// The first cell of its text, and that of the mark; and where the
    /// path begins, unless the line has nothing after the mark.
    base: usize,
    mark: usize,
    left: Option<usize>,
    /// The mark is not all on it: its column is narrower than it is, and it
    /// goes on below itself. `lead`: none of it is, and it begins below.
    slim: bool,
    lead: bool,
}

/// How much of the mark is written from a cell on.
fn mark_at(cells: &[char], at: usize, word: &str) -> usize {
    let same = |(c, m): &(&char, char)| c.eq_ignore_ascii_case(m);
    let cells = cells.get(at..).unwrap_or_default();
    cells.iter().zip(word.chars()).take_while(same).count()
}

/// Whether there is any mark on a line.
fn has_mark(cells: &[char]) -> bool {
    let at = |at: usize| (MARKS.iter()).any(|word| mark_at(cells, at, word) == word.len());
    (0..cells.len()).any(at)
}

/// Whether the rows of the mark's column, so many, come to the mark, put
/// together: the last letter of each may be covered.
fn is_mark(text: &str, rows: usize, word: &str) -> bool {
    let mut rest = text.chars().map(|c| c.to_ascii_lowercase()).peekable();
    let there = (word.chars())
        .filter(|m| rest.next_if_eq(m).is_some())
        .count();
    let covered = word.len() - there;
    rest.peek().is_none() && there >= 4 && (covered <= rows || text.ends_with(']'))
}

impl Begins {
    /// The first cell of the `n`th line under this one that has anything in
    /// it, but for the rest of the mark in its own column.
    fn next(&self, n: usize, cells: &[char], room: Room) -> Option<usize> {
        let first = next(cells, room.from)?;
        let Some(left) = self.left.filter(|left| self.slim && first < *left) else {
            return Some(first);
        };
        let margin = text(cells.get(first..left.min(cells.len()))?).to_ascii_lowercase();
        // (With its beginning on it, it is the mark of another line.)
        let another = margin.contains('[') && !(self.lead && n == 1);
        match self.word.contains(margin.trim()) && !another {
            true => next(cells, left),
            false => Some(first),
        }
    }

    /// The marked line that begins with one, given that and those after it.
    fn on(cells: &[char], room: Room, below: &[&[char]], word: &'static str) -> Option<Self> {
        let base = next(cells, room.from)?;
        let pointed = POINTERS.contains(cells[base]);
        if let Some(mark) = (base..cells.len()).find(|at| mark_at(cells, *at, word) == word.len()) {
            // (After a pointer or the like, at the most: not in a sentence.)
            if cells[base..mark].iter().any(|c| c.is_alphanumeric()) {
                return None;
            }
            let after = mark + word.len();
            let left = next(cells, after);
            // (Right after it, nothing but a path.)
            let close = cells.get(after).filter(|c| **c != ' ');
            if close.is_some_and(|c| !c.is_alphanumeric() && !"/~._".contains(*c)) {
                return None;
            }
            return Some(Self {
                word,
                base,
                mark,
                left,
                slim: false,
                lead: false,
            });
        }
        // Not all of it is here: what is on the lines below is to complete
        // it, before the cell the path begins in.
        let mark = match pointed {
            true => next(cells, base + 1)?,
            false => base,
        };
        let marked = mark_at(cells, mark, word);
        let left = match marked {
            0 if pointed => mark,
            1 if pointed => next(cells, mark + 1)?,
            0 | 1 => return None,
            _ => next(cells, mark + marked)?,
        };
        if left < base + 2 {
            return None;
        }
        // (Close to a mark that is cut there can only be a path.)
        let mut first = cells[left..].split(|c| " (".contains(*c));
        let first = first.next()?;
        let plain = |c: &char| path_char(*c) || *c == SPACER || !c.is_ascii();
        if !first.iter().all(plain) && !text(first).starts_with(['/', '~', '.']) {
            return None;
        }
        let mut margin = text(cells.get(mark..left.min(mark + marked))?);
        let mut below = below.iter().take(3);
        let mut rows = usize::from(!margin.is_empty());
        while !is_mark(&margin, rows, word) {
            let cells = room.cells(below.next()?)?;
            if next(cells, room.from)? < base {
                return None;
            }
            let part = cells.get(base..left.min(cells.len()))?;
            rows += usize::from(part.iter().any(|c| *c != ' '));
            margin.extend(part.iter().filter(|c| **c != ' '));
        }
        Some(Self {
            word,
            base,
            mark: base,
            left: Some(left),
            slim: true,
            lead: marked == 0,
        })
    }
}

/// What there is of the size so far.
#[derive(Clone, Default)]
struct Size {
    /// The cell its bracket is in.
    at: Option<usize>,
    /// It, as far as it has been read: `(478.1K`.
    said: String,
    /// Its end has been seen. (Which of the last cells are its own and which
    /// the path's is not always to be told, and then it is not all in what
    /// it says.)
    over: bool,
}

/// Whether some text may be the end of a size in brackets whose beginning
/// is in the row before it: `8.1KB)`, `B)`, `ytes)`. (Not `below)`, nor
/// `b)`, a letter that is small and alone, nor `12)`: any other text ends
/// so.)
fn is_rest_of_size(said: &str) -> bool {
    let Some(inside) = said.strip_suffix(')') else {
        return false;
    };
    let digits = |c: char| c.is_ascii_digit() || ".,".contains(c);
    let unit = inside.trim_start_matches(digits);
    let alone = unit.len() == inside.len() && unit.len() == 1;
    let small = unit.to_ascii_lowercase();
    inside.len() <= 16
        && !(alone && unit == small)
        && !(unit.is_empty() && !inside.is_empty())
        && UNITS.iter().any(|known| known.ends_with(&small))
}

/// The units of a size, as Claude Code writes them.
const UNITS: [&str; 6] = ["b", "kb", "mb", "gb", "bytes", "byte"];

/// Whether some text may be a size in brackets, or the beginning of one.
fn size_so_far(said: &str) -> bool {
    let Some(inside) = said.strip_prefix('(') else {
        return false;
    };
    let digits = |c: char| c.is_ascii_digit() || ".,".contains(c);
    let unit = inside.trim_start_matches(digits).trim_start();
    if inside.matches(['.', ',']).count() > 1 {
        return false;
    }
    if inside.len() > 16 || (!unit.is_empty() && !inside.starts_with(|c: char| digits(c))) {
        return false;
    }
    let (unit, over) = match unit.strip_suffix(')') {
        Some(unit) => (unit, true),
        None => (unit, false),
    };
    // (Those and no other: what is beside it may be the last letter of the
    // path.)
    let known = UNITS;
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
    /// Take what there is of it at the end of a line whose path begins at
    /// `left`. Returns where the path's own text ends; none if there is
    /// something else on the line.
    fn take(&mut self, cells: &[char], left: usize) -> Option<usize> {
        let stop = end(cells, left);
        let trimmed = |stop: usize| {
            let last = cells[left..stop].iter().rposition(|c| *c != ' ');
            last.map_or(left, |at| left + at + 1)
        };
        let begins = |open: usize| {
            let said = text(&cells[open..stop]);
            size_so_far(&said).then_some(said)
        };
        match self.at {
            // Its beginning: a bracket, and all that follows it.
            None => {
                let open = (left..stop).rev().find(|at| cells[*at] == '(');
                let Some((open, said)) = open.and_then(|open| Some((open, begins(open)?))) else {
                    return Some(stop);
                };
                self.over = said.ends_with(')');
                (self.at, self.said) = (Some(open), said);
                Some(trimmed(open))
            }
            // The rest of it, below its beginning: from the same cell, or
            // the one before it (where the space was).
            Some(at) => {
                if stop <= at.saturating_sub(1) {
                    return Some(stop);
                }
                let rest = |from: usize| {
                    let begins = from >= left && from < stop && cells[from] != ' ';
                    let said = begins.then(|| self.said.clone() + &text(&cells[from..stop]));
                    said.filter(|said| !self.over && size_so_far(said))
                };
                // (Or one further, after the space it was broken at.)
                let kept = || rest(at + 1).filter(|_| cells[at] == ' ');
                let (before, below) = (rest(at.saturating_sub(1)), rest(at).or_else(kept));
                // (With room before it, what is in the cell before is not the
                // last letter of the path.)
                let room = left.max(at.saturating_sub(3))..at.saturating_sub(1);
                let apart = room.len() == 2 && cells[room].iter().all(|c| *c == ' ');
                let below = below.filter(|_| before.is_none() || !apart);
                let from = at - usize::from(before.is_some());
                if let Some(said) = before.clone().or(below.clone()) {
                    self.over = said.ends_with(')');
                    if before.is_none() || below.is_none() {
                        self.said = said;
                    }
                    return Some(trimmed(from));
                }
                // (A row of the path that is a cell wider than one with
                // something beside it.)
                (stop <= at + 1).then_some(stop)
            }
        }
    }
}

/// Whether what there is of a path is a picture's name that ends here: with
/// what follows on the next line, if anything does.
fn is_done(path: &str, after: Option<&str>) -> bool {
    // (`.tif`, which may be `.tiff`; and `.md`, which may be `.mdx`.)
    let more = after.is_some_and(|after| {
        let (path, after) = (path.to_ascii_lowercase(), after.to_ascii_lowercase());
        let after = after.split(' ').next().unwrap_or_default();
        (path.ends_with(".tif") && after == "f") || (path.ends_with(".md") && after == "x")
    });
    named_to_be_seen(path) && !more
}

/// Whether a name is that of a file that is not shown as a picture.
fn is_other(path: &str) -> bool {
    let kind = path.rsplit_once('.').map(|(_, kind)| kind);
    kind.is_some_and(|kind| OTHERS.contains(&kind.to_ascii_lowercase().as_str()))
}

/// One row of a path: the line it is on, its cells there and its text; and
/// where the line ends, with what may be beside it.
struct Part {
    line: usize,
    from: usize,
    to: usize,
    text: String,
    end: usize,
}

/// A path being put together, row by row.
struct Reading {
    parts: Vec<Part>,
    /// How many of them are before each row with nothing on it: there the
    /// space is that they were broken at.
    blanks: Vec<usize>,
    size: Size,
}

impl Reading {
    fn so_far(&self) -> String {
        self.parts.iter().map(|part| part.text.as_str()).collect()
    }

    /// What was taken for the size was part of the name (`app (3KB) old.png`).
    fn put_back(&mut self, lines: &[&[char]]) {
        if let Some(last) = self.parts.last_mut() {
            (last.to, last.text) = (last.end, text(&lines[last.line][last.from..last.end]));
        }
        self.size = Size::default();
    }

    /// Whether its rows are as a text is broken that has no room for its
    /// next word, or for all of a long one: none could have been longer.
    fn is_one_text(&self, lines: &[&[char]]) -> bool {
        let wide = self.parts.iter().map(|part| part.end).max().unwrap_or(0);
        // (A space has a row to itself between two that are full.)
        let full = |at: usize| self.parts.get(at).is_some_and(|part| part.end == wide);
        if (self.blanks.iter()).any(|at| *at == 0 || !full(at - 1) || !full(*at)) {
            return false;
        }
        self.parts.windows(2).all(|two| {
            let next = lines[two[1].line][two[1].from..two[1].end].iter();
            let word = next.skip_while(|c| **c == ' ').take_while(|c| **c != ' ');
            two[0].end + word.count() + 1 > wide
        })
    }
}

impl Broken {
    /// The marked line that begins with one of `lines`, if it is one that was
    /// broken. One that is whole is not, unless there is a space in its path.
    pub(super) fn at(
        n: usize,
        lines: &mut Lines,
        read: &mut impl FnMut(usize) -> Option<Row>,
    ) -> Option<Self> {
        let top = n == 0 && lines.are_from_top();
        // (Nearly every line is none, and the rest is not read for it.)
        let marked = |line: &Line| {
            let mut twos = line.cells.windows(2);
            twos.any(|two| two[0] == '[' && matches!(two[1], 'i' | 'I' | 'f' | 'F'))
        };
        let here = lines.get(n, read)?;
        let begins = next(&here.cells, 0)?;
        let (mark, begins) = (marked(here), here.cells[begins]);
        if !mark && !top {
            // (The mark may be on the next, below its pointer.)
            let is_lead = |c: char| POINTERS.contains(c) || SIDES.contains(c);
            let mut after = here.cells.iter().filter(|c| **c != ' ' && !is_lead(**c));
            // (Or all of it but its bracket is.)
            let bracket = after.next() == Some(&'[');
            if !is_lead(begins) || !(bracket || lines.get(n + 1, read).is_some_and(marked)) {
                return None;
            }
        }
        for at in n + 1..n + LINES {
            lines.get(at, read);
        }
        let all: Vec<&Line> = (n..n + LINES).map_while(|at| lines.known(at)).collect();
        let cells: Vec<&[char]> = all.iter().map(|line| line.cells.as_slice()).collect();
        let room = Room::of(cells[0])?;
        let first = room.cells(cells[0])?;
        let read_as = |word| {
            let begins = Begins::on(first, room, &cells[1..], word);
            let read = begins
                .as_ref()
                .and_then(|begins| Self::read(&cells, room, begins));
            // (A file of any other kind is not for here, and its line is read
            // like any text, unless it ends as what is.)
            let ours = |(reading, done, _): &(Reading, bool, usize)| {
                let seen = |part: &Part| named_to_be_seen(part.text.trim());
                word == MARKS[0] || *done || reading.parts.iter().any(seen)
            };
            (begins, read.filter(ours))
        };
        let mut found = read_as(MARKS[0]);
        if found.1.is_none() {
            let other = read_as(MARKS[1]);
            if other.1.is_some() || found.0.is_none() {
                found = other;
            }
        }
        let (begins, read) = found;
        let Some((reading, done, lost)) = read else {
            let left = begins.and_then(|begins| begins.left);
            return (top && (left.is_some() || !mark))
                .then(|| Self::cut(&cells, room, left))
                .flatten();
        };
        // (In a column of its own a letter may be covered; and that it is in
        // none is only seen where its rows go back under the mark.)
        let left = begins.and_then(|begins| begins.left);
        let covered = reading.parts.iter().all(|part| Some(part.from) == left);
        let taken = reading.parts.last().map_or(0, |part| part.line) + 1;
        let spans = (reading.parts.iter())
            .flat_map(|part| all[part.line].spans(part.from..part.to))
            .collect();
        let texts: Vec<String> = reading.parts.into_iter().map(|part| part.text).collect();
        let path = done.then(|| gaps::joined(&texts, covered, &reading.size.said));
        Some(Self {
            lines: taken.max(lost),
            path: path.filter(|path| super::may_be_path(&gaps::plain(path))),
            spans,
        })
    }

    /// Put a path together. Returns it as far as it goes, whether that is all
    /// of it, and how many lines are its own whether or not it is.
    fn read(cells: &[&[char]], room: Room, begins: &Begins) -> Option<(Reading, bool, usize)> {
        let says = |n: usize| {
            let line = cells.get(n).and_then(|line| room.cells(line));
            let said = line.and_then(|cells| cells.get(room.from..)).map(text);
            said.map_or(String::new(), |said| said.trim().to_owned())
        };
        let mut reading = Reading {
            parts: Vec::new(),
            blanks: Vec::new(),
            size: Size::default(),
        };
        // Where its rows begin, once that is known; and whether that is a
        // column of its own, in which there is nothing else.
        let mut from: Option<usize> = None;
        let mut column = false;
        let mut alone = false;
        if let Some(left) = begins.left {
            let first = room.cells(cells[0])?;
            let to = reading.size.take(first, left)?;
            let path = text(&first[left..to]);
            if path.contains("  ") {
                return None;
            }
            // Another kind of file, or words, or a picture and words.
            let word = path.split(' ').next().unwrap_or_default();
            let sized = reading.size.at.is_some();
            let below = room.cells(cells.get(1).copied().unwrap_or_default());
            let goes_on = below.is_some_and(|below| next(below, room.from) == Some(left));
            let done = is_done(&path, goes_on.then(|| says(1)).as_deref());
            // Whole, and read as any other text is, unless there is a space
            // in it, of which a size after it is the end.
            if done && !begins.slim {
                let sized = sized || size_so_far(&says(1));
                if !(sized && path.contains(' ')) {
                    return None;
                }
            } else if !done
                && (is_other(&path)
                    || (named_to_be_seen(word) && word != path)
                    || !(begins_path(word) || (sized && word == path)))
            {
                return None;
            }
            // (A size a space after it may be at its end, and part of the
            // name: that is seen by where the next row begins.)
            let beside = sized && reading.size.at != Some(to + 1);
            (from, column) = match beside || begins.slim {
                true => (Some(left), true),
                false => (None, false),
            };
            let end = end(first, left);
            reading.parts.push(Part {
                line: 0,
                from: left,
                to,
                text: path,
                end,
            });
            if done {
                return Some((reading, true, 1));
            }
            // (With all of its size after it, it is one path up to there,
            // whatever it may be the path of: the last letter of its name can
            // be covered.)
            alone = reading.size.over && reading.parts[0].text.contains(' ');
        }
        let mut done = false;
        // The cells its rows may go on from.
        let left = begins.left.unwrap_or(usize::MAX - 1);
        let known = [left, begins.mark, begins.base];
        for (n, line) in cells.iter().enumerate().skip(1) {
            let Some(cells_of) = room.cells(line) else {
                break;
            };
            let starts = begins.next(n, cells_of, room);
            // (The mark may be on the second row of a line that is so narrow.)
            if has_mark(cells_of) && !(begins.slim && starts >= begins.left) {
                break;
            }
            // (A row of nothing but the space it was broken at, and maybe the
            // rest of the size beside it.)
            let mut rest = reading.size.clone();
            let empty = match (starts, rest.at) {
                (None, _) => true,
                (Some(at), Some(size)) if at > 0 && at + 1 >= size && !rest.over => {
                    rest.take(cells_of, at - 1) == Some(at - 1)
                }
                _ => false,
            };
            if empty {
                let after = cells.get(n + 1).and_then(|line| room.cells(line));
                let after = after.and_then(|cells| begins.next(n + 1, cells, room));
                let goes_on = after.is_some_and(|after| match from {
                    Some(from) => after == from,
                    None => known.contains(&after),
                });
                let so_far = reading.parts.len();
                if !goes_on || reading.blanks.last() == Some(&so_far) {
                    break;
                }
                reading.size = rest;
                reading.blanks.push(so_far);
                continue;
            }
            let Some(starts) = starts else { break };
            // From the cell the others do, or one further in, where the row
            // was broken at a space and has kept it.
            let at = match from {
                Some(at) if starts == at || starts == at + 1 => at,
                Some(_) => break,
                None => {
                    let Some(&at) = known.iter().find(|at| starts == **at || starts == **at + 1)
                    else {
                        break;
                    };
                    at
                }
            };
            let sized = reading.size.at.is_some();
            if sized && !column {
                // (Beside a column after all; or at the end of a text that
                // goes on, and then it was no size.)
                match begins.left == Some(at) {
                    true => column = true,
                    false => reading.put_back(cells),
                }
            }
            let whole = reading.size.over;
            let mut to = reading.size.take(cells_of, at);
            let line_end = end(cells_of, at);
            if whole && to.is_none_or(|to| line_end > to) {
                // (A second size: the first was part of the name.)
                reading.put_back(cells);
                to = reading.size.take(cells_of, at);
            }
            if !sized && to.is_some_and(|to| to <= starts) {
                // (Nothing but a size, before there is a picture's name: it is
                // part of that.)
                (reading.size, to) = (Size::default(), Some(line_end));
            }
            let path = to.map(|to| text(&cells_of[at..to]));
            // (With nothing of the path on it, or with more on it than that.)
            let Some((to, path)) = (to.zip(path))
                .filter(|(_, path)| !path.trim().is_empty() && !path.trim().contains("  "))
            else {
                break;
            };
            if begins.left.is_none() && reading.parts.is_empty() && !begins_path(path.trim()) {
                break;
            }
            from = Some(at);
            reading.parts.push(Part {
                line: n,
                from: at,
                to,
                text: path,
                end: line_end,
            });
            done = is_done(&reading.so_far(), Some(&says(n + 1)));
            // A size a space after the path is at its end; anywhere else it
            // is in a column of its own, and so is the path.
            let open = reading.size.at.filter(|_| !sized);
            if open.is_some_and(|open| open != to + 1) {
                if begins.left != Some(at) {
                    return None;
                }
                column = true;
            }
            if done {
                break;
            }
        }
        let last = reading.parts.last().map_or(0, |part| part.line);
        // The size may be on a row of its own, under a path that is done.
        if done && reading.size.at.is_none() {
            let mut said = says(last + 1);
            if said.is_empty() {
                // (Under the row of the space between them, where the size
                // fills its own as the path does.)
                let wide = reading.parts.iter().map(|part| part.end).max();
                let under = cells.get(last + 2).and_then(|line| room.cells(line));
                let full = under.is_some_and(|under| {
                    let starts = next(under, room.from);
                    starts.is_some() && starts == from && Some(end(under, 0)) == wide
                });
                if full {
                    said = says(last + 2);
                }
            }
            if size_so_far(&said) {
                reading.size.said = said;
            }
        }
        // With no size anywhere it is not such a line, unless it goes on from
        // the very cell it began in.
        let left = begins.left;
        let aligned = reading.parts.len() > 1
            && (reading.parts.iter())
                .all(|part| Some(part.from) == left && !part.text.contains(' '));
        let sized = !reading.size.said.is_empty();
        column |= aligned;
        if done && sized && (column || reading.is_one_text(cells)) {
            return Some((reading, true, 0));
        }
        if !column {
            reading.parts.truncate(1);
            return alone.then_some((reading, false, 1));
        }
        // Not all of it is to be seen, or not as it was: whatever goes on
        // from there is still its own.
        let at = from.or(left)?;
        let goes_on = |(n, line): &(usize, &&[char])| {
            let cells = room
                .cells(line)
                .filter(|cells| begins.slim || !has_mark(cells));
            let starts = cells.and_then(|cells| begins.next(*n, cells, room));
            starts == Some(at) || starts == Some(at + 1)
        };
        let more = cells.iter().enumerate().skip(last + 1);
        let more = more.take_while(goes_on).count();
        Some((reading, false, last + 1 + more))
    }

    /// What is at the very top of what is kept, if it may be the rest of a
    /// broken line whose beginning is gone: rows that all begin at one cell
    /// and come to a picture's name, with a size or a good way in, as they
    /// are in a column. (`left`: where they do, if the first of them has the
    /// mark.)
    fn cut(cells: &[&[char]], room: Room, left: Option<usize>) -> Option<Self> {
        let first = room.cells(cells[0])?;
        let begins = next(first, room.from)?;
        // (The end of the mark may be before them, in its own column.)
        let word = text(first[begins..].split(|c| *c == ' ').next()?);
        let small = word.to_ascii_lowercase();
        let rest_of_mark = word.ends_with(']') && MARKS.iter().any(|mark| mark.ends_with(&small));
        // (A marked line that is whole is what it says, if it has its size
        // where it belongs.)
        let is_marked = left.is_some();
        let left = match left {
            Some(left) => left,
            None if rest_of_mark => next(first, begins + word.len())?,
            None if POINTERS.contains(first[begins]) && word.chars().count() == 1 => return None,
            None => begins,
        };
        let set_in = left - room.from;
        let mut path = String::new();
        let (mut sized, mut apart) = (false, false);
        let mut rows: Vec<(usize, usize)> = Vec::new();
        for (n, line) in cells.iter().enumerate() {
            let line = room
                .cells(line)
                .filter(|cells| n == 0 || !has_mark(cells))?;
            let Some(starts) = next(line, if n == 0 { left } else { room.from }) else {
                // (See `read`.)
                let after = cells.get(n + 1).and_then(|line| room.cells(line));
                match after.and_then(|after| next(after, room.from)) {
                    Some(at) if at == left && n > 0 => continue,
                    _ => return None,
                }
            };
            if starts != left && starts != left + 1 {
                return None;
            }
            let row = text(&line[left..]);
            let row = row.trim_end();
            // (Without what there is of a size at its end: the beginning of
            // one, or the rest.)
            let whole = row.rfind('(').map(|at| &row[at..]);
            let rest = row.rfind(' ').map(|at| row[at..].trim());
            let tail = (whole.filter(|tail| size_so_far(tail)))
                .or(rest.filter(|tail| is_rest_of_size(tail)));
            sized |= tail.is_some();
            let before = &row[..row.len() - tail.map_or(0, str::len)];
            // (Further from a path that is whole than it would be put.)
            apart |= tail.is_some_and(|tail| !tail.starts_with('(')) || before.ends_with("  ");
            if is_marked && !apart {
                return None;
            }
            path.push_str(before.trim_end());
            // (Where it ends, and how long its first word is.)
            let word = before.trim_start().split(' ').next().unwrap_or_default();
            let wide = |text: &str| crate::session::text_cells(text);
            // (With the size, where that is no more than a space away.)
            let all = match before.trim_end().len() + 1 == before.len() {
                true => row,
                false => before.trim_end(),
            };
            rows.push((starts + wide(all), wide(word)));
            let after = cells.get(n + 1).and_then(|line| room.cells(line));
            let after = after.filter(|after| next(after, room.from) == Some(left));
            if is_done(&path, after.map(text).as_deref().map(str::trim)) {
                let below = cells.get(n + 1).and_then(|line| room.cells(line));
                let below = below.map(text).unwrap_or_default();
                sized |= size_so_far(below.trim());
                let wide = rows.iter().map(|row| row.0).max().unwrap_or(0);
                let one = rows.windows(2).all(|two| two[0].0 + two[1].1 + 1 > wide);
                return (one && (sized || set_in >= 5)).then_some(Self {
                    lines: n + 1,
                    path: None,
                    spans: Vec::new(),
                });
            }
        }
        None
    }

    /// The broken line a row is part of, if it is of one. (From above: a
    /// row may have the mark on it, and the line have begun before it.)
    pub(super) fn around(row: usize, read: &mut impl FnMut(usize) -> Option<Row>) -> Option<Self> {
        let mut lines = Lines::about(row, read);
        let mut at = 0;
        while lines.get(at, read).is_some_and(|line| line.rows.0 <= row) {
            at += match Self::at(at, &mut lines, read) {
                Some(broken) => {
                    let last = lines.get(at + broken.lines - 1, read);
                    if last.is_none_or(|last| row <= last.rows.1) {
                        return Some(broken);
                    }
                    broken.lines
                }
                None => 1,
            };
        }
        None
    }
}
