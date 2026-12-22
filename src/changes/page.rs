//! The text of a file or of a diff, made ready to be shown: a row for each
//! line, with its numbers, what changed within it and its colours, and what
//! is folded away. All of it is worked out once, off the main thread; what
//! is left for a frame is to lay out the rows in sight.

use std::ops::Range;

use unicode_normalization::char::is_combining_mark;

use super::{
    ink::{Ink, Inker},
    shown_as_code, shown_control, words,
};
use crate::session::char_cells;

/// Lines on each side of a change that are shown.
const ABOUT: usize = 3;
/// The fewest lines that are folded: a fold takes a row itself.
const FOLD_LEAST: usize = 4;
/// The longest line that is shown whole, in characters.
const LINE_MOST: usize = 4_000;
/// The most lines a page has.
const LINES_MOST: usize = 400_000;
/// How far apart a tab goes.
const TAB: usize = 4;

/// A line of a file, or of a diff.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    /// Its number in the file as it was, and as it is. One that has only
    /// the first is gone, and one that has only the second is new.
    pub old: Option<u32>,
    pub new: Option<u32>,
    /// What it says, without what ends it.
    pub text: String,
    /// How many characters more there are, of a line that is very long.
    pub rest: usize,
    /// What changed within it (in bytes of `text`).
    pub marks: Vec<Range<usize>>,
    pub ink: Vec<(Range<usize>, Ink)>,
    /// It ends as lines do on Windows, with a `\r`.
    pub cr: bool,
    /// It is the last, and does not end.
    pub open: bool,
    /// In a file that is shown as it is: this line was changed (`true`), or
    /// is new.
    pub margin: Option<bool>,
}

impl Row {
    pub fn is_change(&self) -> bool {
        self.old.is_some() != self.new.is_some()
    }
}

/// Lines that are folded away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fold {
    /// Which rows they are; none of them, where the lines are not here to
    /// be shown (of a long file, only what is about the changes is asked
    /// for): then the row they would come before.
    pub rows: Range<usize>,
    pub lines: u32,
    pub open: bool,
}

impl Fold {
    pub fn opens(&self) -> bool {
        !self.rows.is_empty()
    }
}

/// One thing under another on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Row(usize),
    Fold(usize),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub rows: Vec<Row>,
    pub folds: Vec<Fold>,
    /// The file as it is, not a diff.
    pub whole: bool,
    pub plus: u32,
    pub minus: u32,
    /// Every line ends with a `\r`: that is said once.
    pub crlf: bool,
    /// Lines that there are more of than are here.
    pub cut: bool,
}

/// One piece of a diff.
struct Hunk<'a> {
    old: u32,
    new: u32,
    lines: Vec<&'a str>,
}

/// The numbers of `@@ -12,3 +14,5 @@`: from which line and how many, before
/// and after.
fn hunk_head(line: &str) -> Option<[u32; 4]> {
    let rest = line.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(" +")?;
    let (new, _) = rest.split_once(" @@")?;
    let pair = |text: &str| -> Option<(u32, u32)> {
        match text.split_once(',') {
            Some((from, many)) => Some((from.parse().ok()?, many.parse().ok()?)),
            None => Some((text.parse().ok()?, 1)),
        }
    };
    let ((a, b), (c, d)) = (pair(old)?, pair(new)?);
    Some([a, b, c, d])
}

/// The pieces of a diff of one file. What comes before the first is about
/// the file and not of it.
fn hunks(text: &str) -> Vec<Hunk<'_>> {
    let mut hunks: Vec<Hunk> = Vec::new();
    // How many lines the piece has yet to come: only by that is a line of
    // it told from what follows it.
    let mut left = (0, 0);
    for line in text.split('\n') {
        if left == (0, 0)
            && let Some([old, olds, new, news]) = hunk_head(line)
        {
            hunks.push(Hunk {
                old,
                new,
                lines: Vec::new(),
            });
            left = (olds, news);
            continue;
        }
        let Some(hunk) = hunks.last_mut() else {
            continue;
        };
        match line.as_bytes().first() {
            Some(b'\\') => hunk.lines.push(line),
            _ if left == (0, 0) => {}
            Some(b'+') => {
                left.1 = left.1.saturating_sub(1);
                hunk.lines.push(line);
            }
            Some(b'-') => {
                left.0 = left.0.saturating_sub(1);
                hunk.lines.push(line);
            }
            // (An empty line may come without the space before it.)
            Some(b' ') | None => {
                left = (left.0.saturating_sub(1), left.1.saturating_sub(1));
                hunk.lines.push(line);
            }
            _ => {}
        }
    }
    hunks
}

/// Which lines of a file a diff (with nothing about the changes) puts in:
/// the first and the last of each run, and whether they are there in the
/// place of others. (Of a run that is longer than what it replaces, as many
/// are as were taken out, and the rest is new.)
pub fn marks(text: &str) -> Vec<(u32, u32, bool)> {
    let mut marks = Vec::new();
    for hunk in hunks(text) {
        let lines = |sign: char| hunk.lines.iter().filter(|l| l.starts_with(sign)).count() as u32;
        let (gone, put) = (lines('-'), lines('+'));
        let changed = gone.min(put);
        if changed > 0 {
            marks.push((hunk.new, hunk.new + changed - 1, true));
        }
        if put > changed {
            marks.push((hunk.new + changed, hunk.new + put - 1, false));
        }
    }
    marks
}

/// A line's text as a row keeps it: without the `\r` it may end in, and no
/// longer than is shown.
fn row_text(line: &str) -> Row {
    let (line, cr) = match line.strip_suffix('\r') {
        Some(line) => (line, true),
        None => (line, false),
    };
    let mut row = Row {
        cr,
        ..Row::default()
    };
    match line.char_indices().nth(LINE_MOST) {
        None => row.text = line.to_owned(),
        Some((end, _)) => {
            row.text = line[..end].to_owned();
            row.rest = line[end..].chars().count();
        }
    }
    row
}

impl Page {
    /// A diff, as git writes it, of a file of this name (which has its
    /// colours).
    pub fn of_diff(text: &str, file: &str) -> Self {
        let mut page = Self::default();
        let (mut before, mut after) = (Inker::new(file), Inker::new(file));
        // The line that comes next, of the file as it was and as it is.
        let mut next = (1u32, 1u32);
        for hunk in hunks(text) {
            // (A piece that puts lines in after line 3 and takes none out
            // says 3, not 4; and one of an empty file says 0.)
            let first = (hunk.lines.iter())
                .find(|line| !line.starts_with('\\'))
                .and_then(|line| line.chars().next());
            let none_old = !hunk
                .lines
                .iter()
                .any(|l| l.is_empty() || l.starts_with([' ', '-']));
            let none_new = !hunk
                .lines
                .iter()
                .any(|l| l.is_empty() || l.starts_with([' ', '+']));
            let at = (
                hunk.old + u32::from(none_old && first.is_some()),
                hunk.new + u32::from(none_new && first.is_some()),
            );
            if at.1 > next.1 {
                page.folds.push(Fold {
                    rows: page.rows.len()..page.rows.len(),
                    lines: at.1 - next.1,
                    open: false,
                });
                (before, after) = (Inker::new(file), Inker::new(file));
            }
            next = at;
            for line in hunk.lines {
                if page.rows.len() >= LINES_MOST {
                    page.cut = true;
                    break;
                }
                if line.starts_with('\\') {
                    if let Some(last) = page.rows.last_mut() {
                        last.open = true;
                    }
                    continue;
                }
                let kind = line.as_bytes().first().copied().unwrap_or(b' ');
                let mut row = row_text(line.get(1..).unwrap_or(""));
                if kind != b'+' {
                    row.old = Some(next.0);
                    next.0 += 1;
                    row.ink = before.line(&row.text);
                }
                if kind != b'-' {
                    row.new = Some(next.1);
                    next.1 += 1;
                    row.ink = after.line(&row.text);
                }
                page.plus += u32::from(kind == b'+');
                page.minus += u32::from(kind == b'-');
                page.rows.push(row);
            }
        }
        page.pair();
        page.fold();
        page.endings();
        page
    }

    /// A file as it is. `new`: it is all new, and is shown as a diff would
    /// show it; otherwise with a mark by the lines that `marks` has.
    pub fn of_file(text: &str, file: &str, new: bool, marks: &[(u32, u32, bool)]) -> Self {
        let mut page = Self {
            whole: !new,
            ..Self::default()
        };
        let mut inker = Inker::new(file);
        let ends = text.ends_with('\n');
        let lines = text.split('\n').count() - usize::from(ends);
        for (line, n) in text
            .split('\n')
            .take(if text.is_empty() { 0 } else { lines })
            .zip(1u32..)
        {
            if page.rows.len() >= LINES_MOST {
                page.cut = true;
                break;
            }
            let mut row = row_text(line);
            row.new = Some(n);
            row.old = (!new).then_some(n);
            row.ink = inker.line(&row.text);
            page.rows.push(row);
        }
        for (from, to, changed) in marks {
            let from = (*from).max(1) as usize - 1;
            for row in page.rows.iter_mut().take(*to as usize).skip(from) {
                row.margin = Some(*changed);
            }
        }
        if !ends
            && !page.cut
            && let Some(last) = page.rows.last_mut()
        {
            last.open = true;
        }
        if new {
            page.plus = page.rows.len() as u32;
        }
        page.endings();
        page
    }

    /// Mark what changed within the lines of each run of lines taken out
    /// and lines put in in their place.
    fn pair(&mut self) {
        let mut budget = words::Budget::default();
        let mut at = 0;
        while at < self.rows.len() {
            let end = |from: usize, is: fn(&Row) -> bool| {
                (from..self.rows.len())
                    .find(|&i| !is(&self.rows[i]))
                    .unwrap_or(self.rows.len())
            };
            let gone = at..end(at, |row| row.new.is_none());
            let put = gone.end..end(gone.end, |row| row.old.is_none());
            at = put.end.max(at + 1);
            if gone.is_empty() || put.is_empty() {
                continue;
            }
            let text = |rows: &Range<usize>| -> Vec<&str> {
                self.rows[rows.clone()]
                    .iter()
                    .map(|row| &row.text[..])
                    .collect()
            };
            let (a, b) = words::marks(&text(&gone), &text(&put), &mut budget);
            for (row, marks) in self.rows[gone.start..put.end]
                .iter_mut()
                .zip(a.into_iter().chain(b))
            {
                row.marks = marks;
            }
        }
    }

    /// Fold away what is not about a change.
    fn fold(&mut self) {
        let changed: Vec<usize> = (0..self.rows.len())
            .filter(|&i| self.rows[i].is_change())
            .collect();
        if changed.is_empty() {
            return;
        }
        let mut found = Vec::new();
        let mut from = 0;
        for &at in &changed {
            found.push(from..at.saturating_sub(ABOUT));
            from = at + 1 + ABOUT;
        }
        found.push(from..self.rows.len());
        let mut folds = std::mem::take(&mut self.folds);
        for rows in found {
            if rows.len() >= FOLD_LEAST {
                // (Not over a place where lines are missing.)
                if folds
                    .iter()
                    .any(|f| !f.opens() && rows.start < f.rows.start && f.rows.start < rows.end)
                {
                    continue;
                }
                folds.push(Fold {
                    lines: rows.len() as u32,
                    rows,
                    open: false,
                });
            }
        }
        folds.sort_by_key(|fold| (fold.rows.start, fold.rows.end));
        self.folds = folds;
    }

    fn endings(&mut self) {
        self.crlf = !self.rows.is_empty() && self.rows.iter().all(|row| row.cr || row.open);
        self.crlf &= self.rows.iter().any(|row| row.cr);
    }

    /// What there is on the page, with the folds as they are now.
    pub fn items(&self) -> Vec<Item> {
        let mut items = Vec::with_capacity(self.rows.len());
        let mut at = 0;
        for (index, fold) in self.folds.iter().enumerate() {
            items.extend((at..fold.rows.start).map(Item::Row));
            at = at.max(fold.rows.start);
            if !fold.open {
                items.push(Item::Fold(index));
                at = at.max(fold.rows.end);
            }
        }
        items.extend((at..self.rows.len()).map(Item::Row));
        items
    }
}

// ---- how a line is laid out ------------------------------------------------

/// What is put in a cell, or in the few a character takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Glyph {
    Char(char),
    /// Several characters that are seen as one: a letter with its accents.
    Cluster(String),
    /// Room, for a tab.
    Tab(u16),
    /// Something that would not be seen, or would not be seen for what it
    /// is: what is put in its place.
    Hidden(String),
}

impl Glyph {
    pub fn cells(&self) -> u16 {
        match self {
            Self::Char(c) => char_cells(*c),
            Self::Cluster(text) => text.chars().next().map_or(1, char_cells),
            Self::Tab(cells) => *cells,
            Self::Hidden(text) => text.chars().map(char_cells).sum(),
        }
    }
}

/// Whether a character goes with the one before it.
fn joins(c: char) -> bool {
    matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}')
        || (!c.is_ascii() && is_combining_mark(c))
}

/// The most characters that are put together in one cell.
const CLUSTER_MOST: usize = 12;

/// A line, a glyph at a time, each with where it begins and ends (in bytes).
/// Tabs go to the next stop, counted from the start of the line.
pub fn glyphs(text: &str) -> Vec<(Range<usize>, Glyph)> {
    let mut out: Vec<(Range<usize>, Glyph)> = Vec::with_capacity(text.len());
    let mut column = 0usize;
    let mut joined = false;
    for (at, c) in text.char_indices() {
        let place = at..at + c.len_utf8();
        if (joins(c) || joined)
            && let Some((range, last)) = out.last_mut()
            && range.end == at
        {
            let base = match last {
                Glyph::Char(base) => Some(base.to_string()),
                Glyph::Cluster(text) if text.chars().count() < CLUSTER_MOST => Some(text.clone()),
                _ => None,
            };
            if let Some(mut text) = base {
                text.push(c);
                *last = Glyph::Cluster(text);
                range.end = place.end;
                joined = c == '\u{200d}';
                continue;
            }
        }
        joined = false;
        let glyph = match c {
            '\t' => Glyph::Tab((TAB - column % TAB) as u16),
            _ => match shown_control(c) {
                Some(picture) => Glyph::Hidden(picture.to_string()),
                None if shown_as_code(c) || joins(c) => Glyph::Hidden(format!("‹{:X}›", c as u32)),
                None => Glyph::Char(c),
            },
        };
        column += usize::from(glyph.cells());
        out.push((place, glyph));
    }
    out
}

/// Where a line goes on in the next row, when there is not room for all of
/// it: how far that row begins in from the left, and which glyphs are in
/// each row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wrapped {
    pub hang: usize,
    pub rows: Vec<Range<usize>>,
}

/// Break a line for a page `room` cells across: after a space, or a comma
/// or a bracket, rather than within a word.
pub fn wrap(glyphs: &[(Range<usize>, Glyph)], room: usize) -> Wrapped {
    let room = room.max(4);
    let lead: usize = (glyphs.iter())
        .take_while(|(_, glyph)| matches!(glyph, Glyph::Tab(_) | Glyph::Char(' ')))
        .map(|(_, glyph)| usize::from(glyph.cells()))
        .sum();
    let hang = (lead + 4).min(room / 3);
    let mut rows = Vec::new();
    let mut from = 0;
    loop {
        let most = if rows.is_empty() { room } else { room - hang };
        let (mut to, mut used) = (from, 0);
        while let Some((_, glyph)) = glyphs.get(to) {
            let cells = usize::from(glyph.cells());
            if used + cells > most && to > from {
                break;
            }
            used += cells;
            to += 1;
        }
        if to < glyphs.len() {
            let half = from + (to - from) / 2;
            let after = |of: &[char]| {
                (half..to)
                    .rev()
                    .find(|&i| matches!(&glyphs[i].1, Glyph::Char(c) if of.contains(c)))
            };
            if let Some(at) = after(&[' ']).or_else(|| after(&[',', '(', '/'])) {
                to = at + 1;
            }
        }
        rows.push(from..to);
        from = to;
        if from >= glyphs.len() {
            break;
        }
    }
    Wrapped { hang, rows }
}

/// What is said after the end of a line, of the line and not in it.
pub fn after(row: &Row, crlf: bool) -> String {
    let mut words = String::new();
    if row.rest > 0 {
        words.push_str(&format!("… {} more", super::thousands(row.rest as u64)));
    }
    if row.cr && !crlf {
        words.push('␍');
    }
    if row.open {
        if !words.is_empty() {
            words.push(' ');
        }
        words.push_str("  no line ending");
    }
    words
}

/// How many rows a line takes on a page `room` cells across.
pub fn height(row: &Row, crlf: bool, room: usize) -> u32 {
    let plain = row.rest == 0 && !row.open && (!row.cr || crlf);
    if plain && row.text.len() <= room && row.text.bytes().all(|b| (b' '..=b'~').contains(&b)) {
        return 1;
    }
    let glyphs = glyphs(&row.text);
    let wrapped = wrap(&glyphs, room);
    wrapped.rows.len() as u32 + u32::from(!fits_after(&glyphs, &wrapped, &after(row, crlf), room))
}

/// Whether what is said after a line has room on the last of its rows; if
/// not it has one of its own.
pub fn fits_after(
    glyphs: &[(Range<usize>, Glyph)],
    wrapped: &Wrapped,
    after: &str,
    room: usize,
) -> bool {
    let last = wrapped.rows.last().cloned().unwrap_or(0..0);
    let used: usize = glyphs[last]
        .iter()
        .map(|(_, glyph)| usize::from(glyph.cells()))
        .sum();
    let inset = if wrapped.rows.len() > 1 {
        wrapped.hang
    } else {
        0
    };
    let words: usize = after.chars().map(|c| usize::from(char_cells(c))).sum();
    after.is_empty() || inset + used + words <= room
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = "diff --git a/x.ts b/x.ts\nindex 1..2 100644\n--- a/x.ts\n+++ b/x.ts\n\
        @@ -1,12 +1,13 @@\n one\n two\n three\n four\n five\n six\n seven\n eight\n-nine is a line\n\
        +nine was a line\n+new\n ten\n eleven\n twelve\n";

    fn seen(page: &Page) -> Vec<String> {
        page.items()
            .into_iter()
            .map(|item| match item {
                Item::Fold(f) => format!("… {}", page.folds[f].lines),
                Item::Row(i) => {
                    let row = &page.rows[i];
                    let number = |n: Option<u32>| n.map_or("-".to_owned(), |n| n.to_string());
                    format!("{} {} {}", number(row.old), number(row.new), row.text)
                }
            })
            .collect()
    }

    #[test]
    fn a_diff_is_rows_with_both_numbers_and_the_rest_folded() {
        let mut page = Page::of_diff(DIFF, "x.ts");
        assert_eq!(
            seen(&page),
            [
                "… 5",
                "6 6 six",
                "7 7 seven",
                "8 8 eight",
                "9 - nine is a line",
                "- 9 nine was a line",
                "- 10 new",
                "10 11 ten",
                "11 12 eleven",
                "12 13 twelve"
            ]
        );
        assert_eq!((page.plus, page.minus, page.whole), (2, 1, false));
        assert_eq!(page.rows[8].marks.len(), 1);
        assert_eq!(&page.rows[8].text[page.rows[8].marks[0].clone()], "is");
        // Opened, all of it is there.
        page.folds[0].open = true;
        assert_eq!(page.items().len(), page.rows.len());
    }

    #[test]
    fn lines_that_look_like_a_diffs_own_are_lines() {
        // Taken out: `-- a/x`, and `@@ -1 +1 @@`; put in: `++ b/x`.
        let text = "--- a/x\n+++ b/x\n@@ -1,3 +1,2 @@\n--- a/x\n-@@ -1 +1 @@\n+++ b/x\n same\ndiff --git a/y b/y\n+no\n";
        let page = Page::of_diff(text, "x");
        assert_eq!(
            seen(&page),
            ["1 - -- a/x", "2 - @@ -1 +1 @@", "- 1 ++ b/x", "3 2 same"]
        );
    }

    #[test]
    fn of_a_long_file_what_is_missing_is_said_and_cannot_be_opened() {
        let text = "@@ -100,3 +100,4 @@ fn x\n a\n+b\n c\n d\n@@ -200,2 +201,1 @@\n e\n-f\n";
        let page = Page::of_diff(text, "x");
        assert_eq!(
            seen(&page),
            [
                "… 99",
                "100 100 a",
                "- 101 b",
                "101 102 c",
                "102 103 d",
                "… 97",
                "200 201 e",
                "201 - f"
            ]
        );
        assert!(page.folds.iter().all(|fold| !fold.opens()));
        // Pieces with nothing about the changes: put in after a line, and
        // taken out after one.
        let page = Page::of_diff("@@ -3,0 +4,2 @@\n+a\n+b\n@@ -9 +11,0 @@\n-c\n", "x");
        assert_eq!(seen(&page), ["… 3", "- 4 a", "- 5 b", "… 6", "9 - c"]);
        assert_eq!(
            marks("@@ -3,0 +4,2 @@\n+a\n+b\n@@ -9 +11,0 @@\n-c\n@@ -20 +21 @@\n-x\n+y\n"),
            [(4, 5, false), (21, 21, true)]
        );
        assert_eq!(
            marks("@@ -2,2 +2,3 @@\n-a\n-b\n+c\n+d\n+e\n"),
            [(2, 3, true), (4, 4, false)]
        );
    }

    #[test]
    fn a_new_file_and_an_empty_one_and_one_that_does_not_end() {
        let page = Page::of_diff(
            "@@ -0,0 +1,2 @@\n+a\n+b\n\\ No newline at end of file\n",
            "x",
        );
        assert_eq!(seen(&page), ["- 1 a", "- 2 b"]);
        assert!(page.rows[1].open && !page.rows[0].open);
        let page = Page::of_file("a\nb", "x", true, &[]);
        assert_eq!(
            (seen(&page), page.plus),
            (vec!["- 1 a".to_owned(), "- 2 b".to_owned()], 2)
        );
        assert!(page.rows[1].open);
        let page = Page::of_file("a\n\n", "x", false, &[(2, 9, true)]);
        assert_eq!(seen(&page), ["1 1 a", "2 2 "]);
        assert_eq!(
            (page.rows[0].margin, page.rows[1].margin),
            (None, Some(true))
        );
        assert!(!page.rows[1].open && page.whole);
        for nothing in ["", "diff --git a/x b/x\nold mode 100644\nnew mode 100755\n"] {
            assert_eq!(Page::of_diff(nothing, "x"), Page::default());
        }
        assert!(Page::of_file("", "x", true, &[]).rows.is_empty());
    }

    #[test]
    fn how_lines_end_is_said_once_or_where_it_differs() {
        let page = Page::of_file("a\r\nb\r\n", "x", false, &[]);
        assert!(page.crlf && page.rows[0].cr && page.rows[0].text == "a");
        let page = Page::of_diff("@@ -1,2 +1,2 @@\n a\r\n-b\r\n+b\n", "x");
        assert!(!page.crlf);
        assert_eq!(after(&page.rows[1], page.crlf), "␍");
        assert_eq!(after(&page.rows[2], page.crlf), "");
        // Nothing in the line itself changed.
        assert!(page.rows[1].marks.is_empty());
    }

    #[test]
    fn what_would_not_be_seen_in_a_line_is() {
        let shown = |text: &str| -> Vec<(u16, String)> {
            glyphs(text)
                .into_iter()
                .map(|(_, glyph)| {
                    let cells = glyph.cells();
                    let said = match glyph {
                        Glyph::Char(c) => c.to_string(),
                        Glyph::Cluster(text) | Glyph::Hidden(text) => text,
                        Glyph::Tab(_) => "tab".into(),
                    };
                    (cells, said)
                })
                .collect()
        };
        let one = |cells, text: &str| (cells, text.to_owned());
        assert_eq!(shown("a\tb"), [one(1, "a"), one(3, "tab"), one(1, "b")]);
        assert_eq!(shown("工\t"), [one(2, "工"), one(2, "tab")]);
        assert_eq!(
            shown("a\u{202e}b"),
            [one(1, "a"), one(6, "‹202E›"), one(1, "b")]
        );
        assert_eq!(shown("\x1b"), [one(1, "␛")]);
        assert_eq!(shown("e\u{301}x"), [one(1, "e\u{301}"), one(1, "x")]);
        assert_eq!(
            shown("👩\u{200d}💻!"),
            [one(2, "👩\u{200d}💻"), one(1, "!")]
        );
        // What joins and has nothing before it to join is shown.
        assert_eq!(shown("\u{200d}a"), [one(6, "‹200D›"), one(1, "a")]);
        assert_eq!(shown("\r"), [one(1, "␍")]);
        // Not any number of them in one cell.
        let many = format!("e{}", "\u{301}".repeat(100));
        assert!(glyphs(&many).len() > 50);
    }

    #[test]
    fn a_line_goes_on_in_the_next_row_and_nothing_of_it_is_lost() {
        for text in [
            "",
            "short",
            "const sum = (amounts: number[]) => amounts.reduce((all, one) => all + one, 0);",
            "    deep(in, there, 工作工作工作工作工作工作工作工作, and, more, of, it)",
            "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
            "\t\t\t\t\t\t\t\t\t\tx",
            "a\u{202e}\u{202e}\u{202e}\u{202e}\u{202e}\u{202e}b",
        ] {
            let glyphs = glyphs(text);
            for room in 0..90 {
                let wrapped = wrap(&glyphs, room);
                let mut at = 0;
                for (n, row) in wrapped.rows.iter().enumerate() {
                    assert_eq!(row.start, at);
                    assert!(row.end > row.start || glyphs.is_empty());
                    at = row.end;
                    let used: usize = glyphs[row.clone()]
                        .iter()
                        .map(|(_, g)| usize::from(g.cells()))
                        .sum();
                    let inset = if n == 0 { 0 } else { wrapped.hang };
                    // (Something wider than the page is there by itself.)
                    assert!(
                        inset + used <= room.max(4) || row.len() == 1,
                        "{text:?} {room}"
                    );
                }
                assert_eq!(at, glyphs.len());
                let row = Row {
                    text: text.to_owned(),
                    ..Row::default()
                };
                assert_eq!(height(&row, false, room.max(4)), wrapped.rows.len() as u32);
            }
        }
        // Broken after a space.
        let glyphs = glyphs("one two three four");
        let rows = wrap(&glyphs, 11).rows;
        assert_eq!(rows[0], 0..8);
    }

    #[test]
    fn a_line_without_end_is_cut_short_and_said_to_be() {
        let page = Page::of_file(&"x".repeat(1_000_000), "a.min.js", false, &[]);
        assert_eq!(
            (page.rows[0].text.len(), page.rows[0].rest),
            (LINE_MOST, 1_000_000 - LINE_MOST)
        );
        assert_eq!(
            after(&page.rows[0], false),
            "… 996,000 more   no line ending"
        );
        assert!(height(&page.rows[0], false, 100) >= 41);
    }

    #[test]
    fn a_diff_of_a_megabyte_is_made_ready_in_a_moment() {
        let mut text = String::from("@@ -1,20000 +1,20000 @@\n");
        for n in 0..10_000 {
            text.push_str(&format!(
                " const unchanged{n} = \"a line that is as it was\";\n"
            ));
            text.push_str(&format!("-const value{n} = compute({n}, \"before\");\n"));
            text.push_str(&format!(
                "+const value{n} = compute({n}, \"after that\");\n"
            ));
        }
        assert!(text.len() > 1_000_000);
        let began = std::time::Instant::now();
        let page = Page::of_diff(&text, "x.ts");
        assert_eq!(
            (page.rows.len(), page.plus, page.minus),
            (30_000, 10_000, 10_000)
        );
        let all: u32 = page.rows.iter().map(|row| height(row, false, 120)).sum();
        assert_eq!(all, 30_000);
        eprintln!("a diff of {} bytes: {:?}", text.len(), began.elapsed());
        assert!(began.elapsed().as_secs() < 90);
    }
}
