//! Find in a terminal: what matches, which cells a match covers, which
//! match is the current one once the text has moved, and what the find bar
//! says.
//!
//! Everything here works on plain data, so it can be tested without a
//! terminal. Matching is Ghostty's: the text as typed, with ASCII letters
//! found in either case and everything else exactly; a match may run over
//! the rows of a line the terminal wrapped, never over a line's end.

use std::ops::Range;

use unicode_normalization::char::is_combining_mark;

use crate::{
    links::Span,
    session::{Cell, CellText, UnderlineStyle, cell_flags, char_cells},
};

/// The longest text that can be looked for, in characters.
pub const MAX_QUERY: usize = 256;
/// The most matches kept: the newest ones. Beyond it the count says `+`.
pub const MAX_MATCHES: usize = 100_000;

/// A match, and the one that Enter last went to: Ghostty's colours.
pub const MATCH_BG: [u8; 3] = [0xff, 0xe0, 0x82];
pub const CURRENT_BG: [u8; 3] = [0xf2, 0xa5, 0x7e];
pub const MATCH_FG: [u8; 3] = [0x00, 0x00, 0x00];

/// The bar: what it is drawn on, its words, the quieter ones, a warning,
/// the query when all of it is selected, and a button pointed at.
pub const BAR_FILL: [u8; 3] = [0x1b, 0x1e, 0x26];
const BAR_TEXT: [u8; 3] = [0xe6, 0xe8, 0xec];
const BAR_DIM: [u8; 3] = [0x7f, 0x87, 0x96];
const BAR_NONE: [u8; 3] = [0xe0, 0xa4, 0x5a];
const BAR_SELECTED: [u8; 3] = [0x2f, 0x4a, 0x78];
const BAR_POINTED: [u8; 3] = [0x33, 0x3a, 0x48];

/// How wide the bar is where there is room, in cells: as a rule, and when
/// it has a line about Claude Code to say under it.
const BAR_COLS: u16 = 46;
const BAR_COLS_HINT: u16 = 56;
/// Narrower than this there is no bar (the keys still work).
const BAR_COLS_LEAST: u16 = 8;
/// The room the query is given before what is said beside it gets shorter.
const FIELD_ROOM: u16 = 10;

/// What a full-screen Claude Code session is told: its conversation is not
/// in the terminal, and it has a search of its own. The longer wording,
/// and one for a narrow window.
const HINTS: [&str; 2] = [
    "Claude Code: ctrl+o then / searches the conversation",
    "Claude Code: ctrl+o then / searches",
];

/// What is looked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Needle {
    text: String,
    folded: String,
    chars: usize,
}

impl Needle {
    /// Nothing at all is nothing to look for.
    pub fn new(text: &str) -> Option<Self> {
        (!text.is_empty()).then(|| Self {
            text: text.to_owned(),
            folded: text.to_ascii_lowercase(),
            chars: text.chars().count(),
        })
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// How many characters a match is long.
    pub fn chars(&self) -> usize {
        self.chars
    }

    /// How many cells a match is wide, written on one row.
    pub fn cells(&self) -> u16 {
        units(&self.text)
            .iter()
            .fold(0, |sum: u16, (_, width)| sum.saturating_add(*width))
    }
}

/// Make text ready to be searched: ASCII letters are found in either
/// case. One character stays one character, so places in the folded text
/// are places in the text.
pub fn fold(text: &mut str) {
    text.make_ascii_lowercase();
}

/// Where a match starts: its row, and how many characters of that row's
/// text come before it. (It may end on a later row.)
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Match {
    pub row: u32,
    pub start: u32,
}

/// The matches in one line: a row, or several the terminal wrapped, whose
/// rows start at the given places in its text.
fn scan(needle: &Needle, line: &str, parts: &[(u32, usize)], found: &mut Vec<Match>) {
    let mut part = 0;
    // The characters of the part before `counted`, a place in the line.
    let (mut counted, mut chars) = (0, 0u32);
    for (at, _) in line.match_indices(needle.folded.as_str()) {
        while parts.get(part + 1).is_some_and(|next| next.1 <= at) {
            part += 1;
            counted = parts[part].1;
            chars = 0;
        }
        chars += line[counted..at].chars().count() as u32;
        counted = at;
        found.push(Match {
            row: parts[part].0,
            start: chars,
        });
    }
}

/// Every match in some rows of a terminal, oldest first. Each row is its
/// text, already [folded](fold), and whether the terminal wrapped it onto
/// the next. Matches are taken left to right and do not overlap (`aa` is
/// in `aaaa` twice). Blanks at the end of a line are not part of it.
pub fn find<'a>(needle: &Needle, rows: impl IntoIterator<Item = (&'a str, bool)>) -> Vec<Match> {
    let mut found = Vec::new();
    // A line wrapped over several rows: its text so far, and where in it
    // each of its rows starts.
    let mut line = String::new();
    let mut parts: Vec<(u32, usize)> = Vec::new();
    for (row, (text, wrapped)) in rows.into_iter().enumerate() {
        let row = row as u32;
        let text = if wrapped {
            text
        } else {
            text.trim_end_matches(' ')
        };
        if parts.is_empty() && !wrapped {
            scan(needle, text, &[(row, 0)], &mut found);
            continue;
        }
        parts.push((row, line.len()));
        line.push_str(text);
        if !wrapped {
            scan(needle, &line, &parts, &mut found);
            line.clear();
            parts.clear();
        }
    }
    if !parts.is_empty() {
        scan(needle, &line, &parts, &mut found);
    }
    found
}

/// One row of a terminal as the highlighter reads it, cell by cell.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ViewRow {
    /// Its text: a space for a blank cell, nothing for the second cell of
    /// a wide character, every character of a cell that holds several.
    pub text: String,
    /// For each character of the text, the column of the cell it is in and
    /// how many cells that takes.
    pub cells: Vec<(u16, u8)>,
    /// The terminal wrapped this row onto the next one itself.
    pub wrapped: bool,
}

impl ViewRow {
    pub fn push(&mut self, c: char, col: u16, width: u8) {
        self.text.push(c);
        self.cells.push((col, width));
    }

    /// How many characters come before the cell at a column.
    pub fn offset_of(&self, col: u16) -> u32 {
        self.cells.iter().take_while(|cell| cell.0 < col).count() as u32
    }

    /// The column of the cell a character is in.
    pub fn col_of(&self, offset: u32) -> Option<u16> {
        self.cells.get(offset as usize).map(|cell| cell.0)
    }
}

/// The cells of a match of `len` characters found in `rows` (numbered as
/// [`find`] numbers them: a span's row is its place in `rows`), top row
/// first. A wide character is both of its cells.
pub fn spans(rows: &[ViewRow], found: Match, len: usize) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    let (mut row, mut at) = (found.row as usize, found.start as usize);
    let mut left = len;
    while left > 0 {
        let Some(view) = rows.get(row) else { break };
        let Some(&(col, width)) = view.cells.get(at) else {
            // The rest of it is on the next row, if the line goes on.
            if !view.wrapped {
                break;
            }
            row += 1;
            at = 0;
            continue;
        };
        let end = col + u16::from(width);
        match out.last_mut() {
            Some(span) if usize::from(span.row) == row && span.end >= col => {
                span.end = span.end.max(end);
            }
            _ => out.push(Span {
                row: row as u16,
                start: col,
                end,
            }),
        }
        at += 1;
        left -= 1;
    }
    out
}

/// Which match is the current one after the text changed: the one that
/// starts where the current one now is (`was`: where its first character
/// has got to, if it is still anywhere). If nothing found starts there,
/// because the text was cleared away, written over or has scrolled out of
/// what the terminal keeps, none is: no other match was ever gone to.
pub fn replace(matches: &[Match], was: Option<Match>) -> Option<usize> {
    matches.binary_search(&was?).ok()
}

/// The match a first step goes to, when none is the current one yet: the
/// newest that starts in or above what is on screen (rows `top..bottom`)
/// going towards older ones, the oldest in or below it going towards
/// newer ones. Past the end it goes round. None if there are no matches.
pub fn first_step(matches: &[Match], top: u32, bottom: u32, older: bool) -> Option<usize> {
    let last = matches.len().checked_sub(1)?;
    Some(if older {
        matches
            .partition_point(|found| found.row < bottom)
            .checked_sub(1)
            .unwrap_or(last)
    } else {
        match matches.partition_point(|found| found.row < top) {
            past if past > last => 0,
            at => at,
        }
    })
}

/// The match a step goes to from the current one: the next older or the
/// next newer, going round at the ends.
pub fn next_step(count: usize, current: usize, older: bool) -> usize {
    if older {
        current.checked_sub(1).unwrap_or(count - 1)
    } else {
        (current + 1) % count
    }
}

// ---- the bar ---------------------------------------------------------------

/// The text typed into the find bar. It is added to and taken from at its
/// end, like the fields of the panels.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Input {
    text: String,
    /// All of it is selected: what is typed next takes its place.
    all: bool,
}

/// Whether a character is drawn on the one before it rather than after.
fn joins(c: char) -> bool {
    is_combining_mark(c)
        || c == '\u{200d}'
        || ('\u{fe00}'..='\u{fe0f}').contains(&c)
        || ('\u{1f3fb}'..='\u{1f3ff}').contains(&c)
}

/// Characters that take no room and show nothing by themselves (a
/// zero-width space, a mark saying which way text runs): pasted along
/// with what was copied, they would be looked for too, and never found.
fn unseen(c: char) -> bool {
    matches!(
        c,
        '\u{ad}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{feff}'
    )
}

fn regional(c: char) -> bool {
    ('\u{1f1e6}'..='\u{1f1ff}').contains(&c)
}

/// Text cut into what is drawn in one place each: a character with the
/// marks on it, an emoji made of several, a flag. Each with its width in
/// cells.
fn units(text: &str) -> Vec<(String, u16)> {
    let mut out: Vec<(String, u16)> = Vec::new();
    let mut joined = false;
    for c in text.chars() {
        let flag = regional(c)
            && out.last().is_some_and(|(unit, _)| {
                let mut chars = unit.chars();
                chars.next().is_some_and(regional) && chars.next().is_none()
            });
        match out.last_mut() {
            Some((unit, width)) if joined || flag || joins(c) => {
                unit.push(c);
                if flag {
                    *width = 2;
                }
            }
            _ => out.push((c.to_string(), char_cells(c))),
        }
        joined = c == '\u{200d}';
    }
    out
}

impl Input {
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether all of it is selected.
    pub fn selected(&self) -> bool {
        self.all
    }

    /// Put text in the place of what is there, as if typed.
    pub fn set(&mut self, text: &str) {
        self.text.clear();
        self.all = false;
        self.insert(text);
    }

    /// Select all of it, so that typing replaces it.
    pub fn select_all(&mut self) {
        self.all = !self.text.is_empty();
    }

    /// Add what was typed, pasted or composed: one line of it, since what
    /// is looked for is found within a line. Returns whether the text
    /// changed.
    pub fn insert(&mut self, text: &str) -> bool {
        // (The first line with anything on it: what is copied often
        // starts with a line break.)
        let line = text
            .lines()
            .find(|line| !line.trim().is_empty())
            .or_else(|| text.lines().next())
            .unwrap_or("");
        let clean: String = line
            .chars()
            .map(|c| if c == '\t' { ' ' } else { c })
            .filter(|c| !c.is_control() && !unseen(*c))
            .collect();
        if clean.is_empty() {
            return false;
        }
        let before = self.text.clone();
        if std::mem::take(&mut self.all) {
            self.text.clear();
        }
        // No more than there is room for, and no part of a character:
        // half an emoji would find nothing.
        let mut count = self.text.chars().count();
        for (unit, _) in units(&clean) {
            count += unit.chars().count();
            if count > MAX_QUERY {
                break;
            }
            self.text.push_str(&unit);
        }
        self.text != before
    }

    /// Take away the last character with whatever is drawn on it, or all
    /// of the text if it is selected. Returns whether the text changed.
    pub fn backspace(&mut self) -> bool {
        if std::mem::take(&mut self.all) {
            return self.clear();
        }
        match units(&self.text).pop() {
            Some((last, _)) => {
                self.text.truncate(self.text.len() - last.len());
                true
            }
            None => false,
        }
    }

    /// Returns whether there was anything to clear.
    pub fn clear(&mut self) -> bool {
        self.all = false;
        let had = !self.text.is_empty();
        self.text.clear();
        had
    }
}

/// What the bar says beside the query.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// How many matches there are, and whether there are more than are
    /// kept. None while there is nothing to look for.
    pub total: Option<(usize, bool)>,
    /// Which one is the current one, the newest being 1.
    pub current: Option<usize>,
    /// A full-screen program has the terminal: there is only what is on
    /// screen to search.
    pub screen_only: bool,
    /// The session is Claude Code, which then has a search of its own.
    pub claude: bool,
}

/// A part of the bar that can be pointed at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The query, and anything else that is no button.
    Field,
    /// To the next older match, and to the next newer one.
    Older,
    Newer,
    Close,
}

/// The bar as drawn: rows of cells on [`BAR_FILL`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bar {
    pub cols: u16,
    pub rows: Vec<Vec<Cell>>,
    /// The column of the text cursor, in the first row.
    pub cursor: u16,
    /// The buttons, in the first row.
    pub parts: Vec<(Part, Range<u16>)>,
}

impl Bar {
    /// What is at a cell of the bar.
    pub fn part_at(&self, col: u16, row: u16) -> Part {
        self.parts
            .iter()
            .find(|(_, cols)| row == 0 && cols.contains(&col))
            .map_or(Part::Field, |(part, _)| *part)
    }

    /// The middle of a button, in cells from the bar's left edge.
    pub fn middle_of(&self, part: Part) -> Option<f32> {
        self.parts
            .iter()
            .find(|(other, _)| *other == part)
            .map(|(_, cols)| f32::from(cols.start + cols.end) / 2.0)
    }

    /// What a row says, for diagnostics.
    pub fn text(&self, row: usize) -> String {
        let mut out = String::new();
        let mut x = 0;
        for cell in self.rows.get(row).map_or(&[][..], |cells| &cells[..]) {
            while x < cell.x {
                out.push(' ');
                x += 1;
            }
            match &cell.text {
                CellText::None => out.push(' '),
                CellText::Char(c) => out.push(*c),
                CellText::Cluster(text) => out.push_str(text),
            }
            x += if cell.flags & cell_flags::WIDE != 0 {
                2
            } else {
                1
            };
        }
        out.trim_end().to_owned()
    }
}

/// How many cells wide the bar is, in a window with room for `room`
/// across. None if that is no room at all.
pub fn bar_cols(room: usize, status: &Status) -> Option<u16> {
    let wanted = if status.screen_only && status.claude {
        BAR_COLS_HINT
    } else {
        BAR_COLS
    };
    let cols = u16::try_from(room).unwrap_or(u16::MAX).min(wanted);
    (cols >= BAR_COLS_LEAST).then_some(cols)
}

fn put(row: &mut Vec<Cell>, x: &mut u16, text: &str, fg: [u8; 3], bg: Option<[u8; 3]>) {
    for (unit, width) in units(text) {
        let mut chars = unit.chars();
        let text = match (chars.next(), chars.next()) {
            (Some(' '), None) | (None, _) => CellText::None,
            (Some(c), None) => CellText::Char(c),
            _ => CellText::Cluster(unit.as_str().into()),
        };
        if text != CellText::None || bg.is_some() {
            row.push(Cell {
                x: *x,
                text,
                fg,
                bg,
                flags: if width == 2 { cell_flags::WIDE } else { 0 },
                underline: UnderlineStyle::None,
                underline_color: fg,
            });
        }
        *x += width;
    }
}

/// What can be said beside the query, longest first: each a count in its
/// colour and what follows it more quietly.
fn status_texts(status: &Status) -> Vec<(String, [u8; 3], &'static str)> {
    let only = if status.screen_only {
        " · screen only"
    } else {
        ""
    };
    let counts: Vec<(String, [u8; 3])> = match (status.total, status.current) {
        (None, _) => Vec::new(),
        (Some((0, _)), _) => vec![("no matches".into(), BAR_NONE), ("0".into(), BAR_NONE)],
        (Some((total, more)), current) => {
            let total = format!("{total}{}", if more { "+" } else { "" });
            let texts = match current {
                Some(current) => [
                    format!("{current} of {total}"),
                    format!("{current}/{total}"),
                ],
                None if total == "1" => ["1 match".to_owned(), total],
                None => [format!("{total} matches"), total],
            };
            texts.into_iter().map(|text| (text, BAR_TEXT)).collect()
        }
    };
    if counts.is_empty() {
        return if status.screen_only {
            vec![("screen only".into(), BAR_DIM, "")]
        } else {
            Vec::new()
        };
    }
    let mut out = Vec::new();
    if status.screen_only {
        out.push((counts[0].0.clone(), counts[0].1, only));
    }
    out.extend(counts.into_iter().map(|(text, color)| (text, color, "")));
    out
}

/// The bar, `cols` cells wide: the query, how many matches there are and
/// which is the current one, and buttons to step and to close. Under
/// that, for a full-screen Claude Code session, a line about its own
/// search. `pointed` is the button the pointer is on.
pub fn bar(input: &Input, status: &Status, cols: u16, pointed: Option<Part>) -> Bar {
    let mut first = Vec::new();
    // The buttons, at the right: all three where there is room, the one
    // that closes in less, none in next to nothing.
    let buttons: &[(Part, char)] = if cols >= 30 {
        &[(Part::Older, '↑'), (Part::Newer, '↓'), (Part::Close, '×')]
    } else if cols >= 14 {
        &[(Part::Close, '×')]
    } else {
        &[]
    };
    let buttons_at = cols - 3 * buttons.len() as u16;
    let mut parts = Vec::new();
    // What is said beside the query: as much as leaves the query room.
    let width = |(text, _, more): &(String, [u8; 3], &str)| {
        (text.chars().count() + more.chars().count()) as u16
    };
    let texts = status_texts(status);
    let said = texts
        .iter()
        .find(|text| buttons_at.saturating_sub(width(text) + 3) >= FIELD_ROOM)
        .or(texts.last())
        .filter(|text| buttons_at.saturating_sub(width(text) + 3) >= 3);
    let said_at = said.map_or(buttons_at, |text| buttons_at - width(text) - 1);
    // The query, from the second cell: its end, if it is too long to show
    // whole, after a mark that there is more before it.
    let room = usize::from(said_at.saturating_sub(2));
    let mut x = 1;
    if input.text().is_empty() {
        let prompt: String = "find".chars().take(room).collect();
        let mut at = x;
        put(&mut first, &mut at, &prompt, BAR_DIM, None);
    } else {
        let all = units(input.text());
        let mut shown = all.len();
        let mut used = 0;
        while shown > 0 && used + usize::from(all[shown - 1].1) <= room {
            shown -= 1;
            used += usize::from(all[shown].1);
        }
        let selected = input.selected().then_some(BAR_SELECTED);
        if shown > 0 {
            // Room for the mark is taken from the text it stands before.
            while shown < all.len() && used + 1 > room {
                used -= usize::from(all[shown].1);
                shown += 1;
            }
            put(&mut first, &mut x, "…", BAR_DIM, None);
        }
        for (unit, _) in &all[shown..] {
            put(&mut first, &mut x, unit, BAR_TEXT, selected);
        }
    }
    let cursor = x;
    if let Some((text, color, more)) = said {
        let mut x = said_at;
        put(&mut first, &mut x, text, *color, None);
        put(&mut first, &mut x, more, BAR_DIM, None);
    }
    for (index, (part, sign)) in buttons.iter().enumerate() {
        let start = buttons_at + 3 * index as u16;
        let lit = (pointed == Some(*part)).then_some(BAR_POINTED);
        let fg = if lit.is_some() { BAR_TEXT } else { BAR_DIM };
        let mut x = start;
        put(&mut first, &mut x, &format!(" {sign} "), fg, lit);
        parts.push((*part, start..start + 3));
    }
    let mut rows = vec![first];
    if status.screen_only && status.claude {
        let fits = |hint: &&&str| hint.chars().count() + 2 <= usize::from(cols);
        if let Some(hint) = HINTS.iter().find(fits) {
            let mut second = Vec::new();
            put(&mut second, &mut 1, hint, BAR_DIM, None);
            rows.push(second);
        }
    }
    Bar {
        cols,
        rows,
        cursor,
        parts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn needle(text: &str) -> Needle {
        Needle::new(text).expect("something to look for")
    }

    /// Find in rows written as text, `\` at the end of one the terminal
    /// wrapped.
    fn found(text: &str, rows: &[&str]) -> Vec<(u32, u32)> {
        let rows: Vec<(String, bool)> = rows
            .iter()
            .map(|row| {
                let wrapped = row.ends_with('\\');
                let mut text = row.trim_end_matches('\\').to_owned();
                fold(&mut text);
                (text, wrapped)
            })
            .collect();
        find(
            &needle(text),
            rows.iter().map(|(text, wrapped)| (text.as_str(), *wrapped)),
        )
        .into_iter()
        .map(|found| (found.row, found.start))
        .collect()
    }

    /// A row as the highlighter reads it, from text: one cell a
    /// character, two for a wide one, none for a mark on the one before.
    fn view(text: &str, wrapped: bool) -> ViewRow {
        let mut row = ViewRow {
            wrapped,
            ..ViewRow::default()
        };
        let mut col = 0;
        for (unit, width) in units(text) {
            for c in unit.chars() {
                row.push(c, col, width as u8);
            }
            col += width;
        }
        row
    }

    fn cells(spans: &[Span]) -> Vec<(u16, u16, u16)> {
        spans.iter().map(|s| (s.row, s.start, s.end)).collect()
    }

    #[test]
    fn nothing_is_nothing_to_look_for() {
        assert_eq!(Needle::new(""), None);
        assert_eq!(needle("ab").chars(), 2);
    }

    #[test]
    fn ascii_letters_are_found_in_either_case_and_nothing_else_is() {
        assert_eq!(
            found("needle", &["a NEEDLE and a Needle"]),
            [(0, 2), (0, 15)]
        );
        assert_eq!(found("NeEdLe", &["a needle"]), [(0, 2)]);
        // As in Ghostty: no folding beyond ASCII.
        assert_eq!(found("é", &["É é"]), [(0, 2)]);
        assert_eq!(found("straße", &["STRASSE straße"]), [(0, 8)]);
    }

    #[test]
    fn the_text_is_taken_as_typed_with_no_patterns() {
        assert_eq!(found(".*", &["a.*b and abc"]), [(0, 1)]);
        assert_eq!(found("a b", &["a  b a b"]), [(0, 5)]);
        assert_eq!(found("[x]", &["- [x] done"]), [(0, 2)]);
    }

    #[test]
    fn matches_do_not_overlap() {
        assert_eq!(found("aa", &["aaaa"]), [(0, 0), (0, 2)]);
        assert_eq!(found("aa", &["aaaaa"]), [(0, 0), (0, 2)]);
        assert_eq!(found("aba", &["ababa"]), [(0, 0)]);
    }

    #[test]
    fn a_match_runs_over_a_wrap_and_never_over_a_line_end() {
        // One line over two rows: the match starts on the first.
        assert_eq!(found("needle", &["xxxxnee\\", "dle yyy"]), [(0, 4)]);
        // Two lines: no match.
        assert!(found("needle", &["xxxxnee", "dle yyy"]).is_empty());
        // Over three rows, and another wholly on the last.
        assert_eq!(
            found("abcdefgh", &["..abc\\", "def\\", "gh abcdefgh"]),
            [(0, 2), (2, 3)]
        );
        // A row that is the start of a wrapped line after an ordinary one.
        assert_eq!(found("ab", &["ab", "xa\\", "b"]), [(0, 0), (1, 1)]);
        // The last row may be wrapped too: what follows it is not known.
        assert_eq!(found("ab", &["xa\\", "b\\"]), [(0, 1)]);
    }

    #[test]
    fn a_match_on_a_later_row_of_a_wrapped_line_is_counted_from_that_row() {
        assert_eq!(found("x", &["aaaa\\", "bbxb\\", "x"]), [(1, 2), (2, 0)]);
        // In characters, not bytes.
        assert_eq!(found("x", &["日本\\", "語x"]), [(1, 1)]);
        assert_eq!(found("語", &["日本語 and 語"]), [(0, 2), (0, 8)]);
    }

    #[test]
    fn blanks_at_the_end_of_a_line_are_not_part_of_it() {
        assert_eq!(found("a ", &["a   ", "a b"]), [(1, 0)]);
        // But the blank a wrapped row ends in is: the words go on.
        assert_eq!(found("one two", &["one \\", "two"]), [(0, 0)]);
        assert_eq!(found(" ", &["a b  "]), [(0, 1)]);
    }

    #[test]
    fn spans_are_the_cells_of_a_match() {
        let rows = [view("a needle here", false)];
        let all = find(&needle("needle"), [("a needle here", false)]);
        assert_eq!(cells(&spans(&rows, all[0], 6)), [(0, 2, 8)]);
    }

    #[test]
    fn a_wide_character_is_both_of_its_cells() {
        // 日本語 takes six cells; the needle starts in the seventh.
        let rows = [view("日本語needle", false)];
        let all = find(&needle("needle"), [(rows[0].text.as_str(), false)]);
        assert_eq!(all, [Match { row: 0, start: 3 }]);
        assert_eq!(cells(&spans(&rows, all[0], 6)), [(0, 6, 12)]);
        // A match of wide characters.
        let all = find(&needle("本語"), [(rows[0].text.as_str(), false)]);
        assert_eq!(cells(&spans(&rows, all[0], 2)), [(0, 2, 6)]);
    }

    #[test]
    fn marks_and_joined_emoji_stay_in_their_cell() {
        // e + combining acute is one cell; the family is one wide cell.
        let rows = [view("cafe\u{301} 👨\u{200d}👩\u{200d}👧 ok", false)];
        let text = rows[0].text.clone();
        let all = find(&needle("e\u{301}"), [(text.as_str(), false)]);
        assert_eq!(cells(&spans(&rows, all[0], 2)), [(0, 3, 4)]);
        let all = find(&needle("ok"), [(text.as_str(), false)]);
        assert_eq!(cells(&spans(&rows, all[0], 2)), [(0, 8, 10)]);
        // Part of what one cell holds lights the whole cell.
        let all = find(&needle("👩"), [(text.as_str(), false)]);
        assert_eq!(cells(&spans(&rows, all[0], 1)), [(0, 5, 7)]);
    }

    #[test]
    fn a_match_over_a_wrap_is_cells_on_both_rows() {
        let rows = [view("xxxxnee", true), view("dle yyy", false)];
        let all = find(
            &needle("needle"),
            rows.iter().map(|row| (row.text.as_str(), row.wrapped)),
        );
        assert_eq!(cells(&spans(&rows, all[0], 6)), [(0, 4, 7), (1, 0, 3)]);
        // Cut off where the rows that were read end.
        assert_eq!(cells(&spans(&rows[..1], all[0], 6)), [(0, 4, 7)]);
    }

    #[test]
    fn columns_and_places_in_the_text_go_both_ways() {
        let row = view("日本x", false);
        assert_eq!(row.offset_of(0), 0);
        assert_eq!(row.offset_of(2), 1);
        assert_eq!(row.offset_of(4), 2);
        assert_eq!(row.col_of(2), Some(4));
        assert_eq!(row.col_of(3), None);
    }

    fn at(row: u32, start: u32) -> Match {
        Match { row, start }
    }

    #[test]
    fn the_current_match_stays_the_current_one_when_the_text_moves() {
        let matches = [at(3, 0), at(5, 2), at(5, 9), at(8, 1)];
        // Still where it was (wherever that now is).
        assert_eq!(replace(&matches, Some(at(5, 9))), Some(2));
        assert_eq!(replace(&matches, Some(at(3, 0))), Some(0));
        // Written over, or cleared away: no other match was gone to.
        assert_eq!(replace(&matches, Some(at(5, 5))), None);
        assert_eq!(replace(&matches, Some(at(0, 0))), None);
        assert_eq!(replace(&[], Some(at(5, 9))), None);
        // None before, none after; and one that is nowhere any more.
        assert_eq!(replace(&matches, None), None);
    }

    #[test]
    fn the_first_step_starts_from_what_is_on_screen() {
        let matches = [at(3, 0), at(50, 2), at(55, 9), at(80, 1)];
        // Rows 40..60 are on screen: the newest there, or the oldest.
        assert_eq!(first_step(&matches, 40, 60, true), Some(2));
        assert_eq!(first_step(&matches, 40, 60, false), Some(1));
        // None on screen: the nearest above, or below.
        assert_eq!(first_step(&matches, 10, 30, true), Some(0));
        assert_eq!(first_step(&matches, 10, 30, false), Some(1));
        // None that way at all: round to the other end.
        assert_eq!(first_step(&matches, 0, 3, true), Some(3));
        assert_eq!(first_step(&matches, 90, 99, false), Some(0));
        assert_eq!(first_step(&[], 0, 10, true), None);
    }

    #[test]
    fn steps_go_round_at_the_ends() {
        assert_eq!(next_step(3, 1, true), 0);
        assert_eq!(next_step(3, 0, true), 2);
        assert_eq!(next_step(3, 2, false), 0);
        assert_eq!(next_step(1, 0, true), 0);
    }

    fn typed(text: &str) -> Input {
        let mut input = Input::default();
        input.insert(text);
        input
    }

    #[test]
    fn the_query_is_one_line_of_plain_text() {
        assert_eq!(typed("two\nlines").text(), "two");
        assert_eq!(typed("a\tb\u{1b}[31m").text(), "a b[31m");
        assert_eq!(typed("\n").text(), "");
        // What is copied often starts with a line break.
        assert_eq!(typed("\n  \r\nsecond\nthird").text(), "second");
        // Characters that cannot be seen are not looked for.
        assert_eq!(typed("a\u{200b}b\u{feff}\u{202e}c").text(), "abc");
        let long = "x".repeat(MAX_QUERY + 50);
        assert_eq!(typed(&long).text().chars().count(), MAX_QUERY);
        // No part of a character goes in where the whole does not fit.
        let family = "👨\u{200d}👩\u{200d}👧";
        let full = format!("{}{family}", "x".repeat(MAX_QUERY - 3));
        assert_eq!(typed(&full).text(), "x".repeat(MAX_QUERY - 3));
        // No more goes in once it is full.
        let mut input = typed(&long);
        assert!(!input.insert("y"));
    }

    #[test]
    fn typing_replaces_a_query_that_is_selected() {
        let mut input = typed("old");
        input.select_all();
        assert!(input.selected());
        input.insert("n");
        assert_eq!((input.text(), input.selected()), ("n", false));
        input.insert("ew");
        assert_eq!(input.text(), "new");
        input.select_all();
        assert!(input.backspace());
        assert_eq!(input.text(), "");
        // There is nothing to select in an empty one.
        input.select_all();
        assert!(!input.selected());
        assert!(!input.backspace());
    }

    #[test]
    fn backspace_takes_a_character_with_what_is_drawn_on_it() {
        let mut input = typed("ae\u{301}");
        input.backspace();
        assert_eq!(input.text(), "a");
        let mut input = typed("a👨\u{200d}👩\u{200d}👧");
        input.backspace();
        assert_eq!(input.text(), "a");
        let mut input = typed("🇬🇧🇫🇷");
        input.backspace();
        assert_eq!(input.text(), "🇬🇧");
    }

    fn status(total: usize, current: Option<usize>) -> Status {
        Status {
            total: Some((total, false)),
            current,
            ..Status::default()
        }
    }

    #[test]
    fn the_bar_says_what_is_looked_for_and_how_many_there_are() {
        let bar = bar(&typed("needle"), &status(41, Some(3)), 46, None);
        assert_eq!(
            bar.text(0),
            format!(" needle{}3 of 41  ↑  ↓  ×", " ".repeat(22))
        );
        assert_eq!(bar.rows.len(), 1);
        assert_eq!(bar.cursor, 7);
        assert_eq!(bar.part_at(38, 0), Part::Older);
        assert_eq!(bar.part_at(41, 0), Part::Newer);
        assert_eq!(bar.part_at(45, 0), Part::Close);
        assert_eq!(bar.part_at(3, 0), Part::Field);
        assert_eq!(bar.part_at(30, 0), Part::Field);
        assert_eq!(bar.middle_of(Part::Close), Some(44.5));
    }

    fn said(status: &Status, cols: u16) -> String {
        let bar = bar(&typed("q"), status, cols, None);
        let text = bar.text(0);
        let end = bar.parts.first().map_or(cols, |(_, at)| at.start);
        text.chars()
            .take(usize::from(end))
            .skip(2)
            .collect::<String>()
            .trim()
            .to_owned()
    }

    #[test]
    fn the_count_is_said_in_the_room_there_is() {
        assert_eq!(said(&status(41, None), 46), "41 matches");
        assert_eq!(said(&status(1, None), 46), "1 match");
        assert_eq!(said(&status(0, None), 46), "no matches");
        assert_eq!(said(&status(41, Some(41)), 46), "41 of 41");
        let more = Status {
            total: Some((MAX_MATCHES, true)),
            current: Some(7),
            ..Status::default()
        };
        assert_eq!(said(&more, 46), "7 of 100000+");
        // Narrower: shorter, and in the end not at all.
        assert_eq!(said(&status(41, Some(3)), 20), "3/41");
        assert_eq!(said(&status(41, None), 20), "41");
        assert_eq!(said(&status(0, None), 20), "0");
        assert_eq!(said(&status(123456, Some(99999)), 16), "");
        // Nothing to look for: nothing to count.
        assert_eq!(said(&Status::default(), 46), "");
    }

    #[test]
    fn a_full_screen_program_is_said_to_be_all_there_is() {
        let screen = Status {
            screen_only: true,
            ..status(2, Some(1))
        };
        assert_eq!(said(&screen, 46), "1 of 2 · screen only");
        assert_eq!(bar(&typed("q"), &screen, 46, None).rows.len(), 1);
        // With nothing typed yet, too.
        let empty = Status {
            screen_only: true,
            ..Status::default()
        };
        assert_eq!(said(&empty, 46), "screen only");
        // In less room the count alone.
        assert_eq!(said(&screen, 30), "1 of 2");
    }

    #[test]
    fn a_full_screen_claude_session_is_told_of_its_own_search() {
        let claude = Status {
            screen_only: true,
            claude: true,
            ..status(0, None)
        };
        assert_eq!(bar_cols(200, &claude), Some(56));
        let wide = bar(&typed("q"), &claude, 56, None);
        assert_eq!(
            wide.text(1),
            " Claude Code: ctrl+o then / searches the conversation"
        );
        assert!(wide.text(0).contains("no matches · screen only"));
        // In a narrower window, fewer words; in a narrow one, none.
        let narrow = bar(&typed("q"), &claude, 40, None);
        assert_eq!(narrow.text(1), " Claude Code: ctrl+o then / searches");
        assert_eq!(bar(&typed("q"), &claude, 30, None).rows.len(), 1);
        // Not on the ordinary screen, and not for another program.
        let shell = Status {
            claude: false,
            ..claude
        };
        assert_eq!(bar_cols(200, &shell), Some(46));
        assert_eq!(bar(&typed("q"), &shell, 46, None).rows.len(), 1);
        let scrollback = Status {
            screen_only: false,
            ..claude
        };
        assert_eq!(bar(&typed("q"), &scrollback, 56, None).rows.len(), 1);
    }

    #[test]
    fn a_long_query_shows_its_end() {
        let query = "the quick brown fox jumps over the lazy dog and runs";
        let bar = bar(&typed(query), &status(3, Some(1)), 46, None);
        let text = bar.text(0);
        assert!(text.starts_with(" …"), "{text:?}");
        assert!(text.contains("dog and runs "), "{text:?}");
        assert!(text.contains(" 1 of 3 "), "{text:?}");
        // The cursor is after the last character, clear of the count.
        let count = text.chars().position(|c| c == '1').unwrap_or(0);
        assert!(usize::from(bar.cursor) < count, "{text:?}");
        // Nothing is drawn past the bar's width.
        for cell in &bar.rows[0] {
            assert!(cell.x < bar.cols);
        }
    }

    #[test]
    fn wide_and_joined_characters_take_their_cells_in_the_bar() {
        let bar = bar(&typed("日本e\u{301}🇬🇧"), &Status::default(), 46, None);
        let xs: Vec<u16> = bar.rows[0].iter().take(4).map(|cell| cell.x).collect();
        assert_eq!(xs, [1, 3, 5, 6]);
        assert_eq!(bar.cursor, 8);
        assert_eq!(bar.rows[0][2].text, CellText::Cluster("e\u{301}".into()));
        assert_eq!(bar.rows[0][3].flags & cell_flags::WIDE, cell_flags::WIDE);
    }

    #[test]
    fn a_narrow_bar_keeps_what_it_can() {
        assert_eq!(bar_cols(5, &Status::default()), None);
        assert_eq!(bar_cols(20, &Status::default()), Some(20));
        assert_eq!(bar_cols(500, &Status::default()), Some(46));
        // The button that closes stays longest.
        let narrow = bar(&typed("abc"), &status(4, None), 20, None);
        assert_eq!(narrow.parts.len(), 1);
        assert_eq!(narrow.part_at(18, 0), Part::Close);
        let tiny = bar(&typed("abcdefghijkl"), &status(4, None), 8, None);
        assert!(tiny.parts.is_empty());
        for cell in &tiny.rows[0] {
            assert!(cell.x < 8);
        }
        assert!(tiny.cursor < 8);
    }

    #[test]
    fn an_empty_bar_says_what_it_is_for() {
        let bar = bar(&Input::default(), &Status::default(), 46, None);
        assert!(bar.text(0).starts_with(" find "), "{:?}", bar.text(0));
        assert_eq!(bar.cursor, 1);
    }

    #[test]
    fn a_selected_query_and_a_pointed_button_are_lit() {
        let mut input = typed("abc");
        input.select_all();
        let bar = bar(&input, &status(4, None), 46, Some(Part::Close));
        assert_eq!(bar.rows[0][0].bg, Some(BAR_SELECTED));
        let close = bar.rows[0]
            .iter()
            .find(|cell| cell.text == CellText::Char('×'));
        assert_eq!(close.and_then(|cell| cell.bg), Some(BAR_POINTED));
        let older = bar.rows[0]
            .iter()
            .find(|cell| cell.text == CellText::Char('↑'));
        assert_eq!(older.and_then(|cell| cell.bg), None);
    }
}
