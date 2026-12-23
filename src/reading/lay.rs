//! A Markdown file, laid out in cells for a page so many across: every row of
//! it, however many there are, so that whoever shows it has only to look up
//! those in sight.
//!
//! A row is pieces of the text, by where they are in it: nothing is written
//! twice, and a file of two megabytes takes no more than some tens of them
//! laid out. Nothing is ever cut off. Lines of text are broken between words,
//! and a word that is longer than a line within it; a line of code goes on in
//! the next row, with a sign before it there; and a cell of a table has as
//! many rows as it takes. A table with more columns than there is room for is
//! written out as a list, a column under another.

use std::{ops::Range, sync::atomic::AtomicBool, sync::atomic::Ordering};

use pulldown_cmark::Alignment;

use super::blocks::{Around, Block, Doc, Ink, Kind, Rich, Run, Table};
use crate::{
    changes::{canvas::width, page::glyphs},
    session::cell_flags::BOLD,
};

/// Marks a piece that is there to look at and is no part of the text.
pub const DECO: u8 = 1 << 6;
/// Marks one that is a character over and over: which, and how many times.
pub const FILL: u8 = 1 << 7;

/// The fewest cells there is a page for.
const COLS_LEAST: u16 = 12;
/// How far apart a tab goes.
const TAB: usize = 4;
/// The least room a column of a table is given, and the most that is kept for
/// its longest word.
const COLUMN: Range<usize> = 4..18;
/// Between two columns: a cell, a line and another.
const BETWEEN: usize = 3;
/// How much of the head of a column is said before each of its cells, in a
/// table that is written out as a list.
const HEAD_MOST: usize = 40;

/// Some text in a row, all of it written one way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    pub x: u16,
    /// Bold and the like, with [`DECO`] and [`FILL`].
    pub face: u8,
    pub ink: Ink,
    /// Where it is in the text.
    pub from: u32,
    pub to: u32,
    pub link: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ground {
    #[default]
    None,
    /// Behind code, from the cell before its row to the one after the page.
    Code,
    /// Behind a heading of the first kind, the same; its letters are no larger
    /// than any, and it is to stand out all the same.
    Title,
    /// Behind the heads of a table.
    Heads,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Row {
    /// Which of [`Laid::pieces`] are in it.
    pub pieces: (u32, u32),
    /// Where in the file it begins.
    pub at: u32,
    /// Which of [`Laid::bars`] are beside it.
    pub bars: u32,
    /// The first cell that is its own.
    pub left: u16,
    pub ground: Ground,
    /// It goes on from the row before it: no line ended there.
    pub joined: bool,
    /// There is no text in it, nor an empty line of it.
    pub deco: bool,
}

/// A page laid out.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Laid {
    pub cols: u16,
    /// As it is written, and not as it is meant: the pieces are of
    /// [`Doc::source`], and of [`Doc::said`] otherwise.
    pub raw: bool,
    pub rows: Vec<Row>,
    pub pieces: Vec<Piece>,
    /// The lines beside quotes: of each quote, which it is of, the cell and
    /// the colour. The first is none.
    pub bars: Vec<Vec<(u32, u16, Ink)>>,
}

impl Laid {
    /// The text its pieces are of.
    pub fn text<'a>(&self, doc: &'a Doc) -> &'a str {
        match self.raw {
            true => &doc.source,
            false => &doc.said,
        }
    }

    pub fn pieces(&self, row: &Row) -> &[Piece] {
        let (from, to) = (row.pieces.0 as usize, row.pieces.1 as usize);
        self.pieces.get(from..to).unwrap_or_default()
    }

    /// How much memory it takes, about.
    pub fn weight(&self) -> usize {
        self.rows.len() * size_of::<Row>()
            + self.pieces.len() * size_of::<Piece>()
            + self
                .bars
                .iter()
                .map(|bars| 24 + bars.len() * 12)
                .sum::<usize>()
    }

    /// The last row that begins no further on in the file than there.
    pub fn row_at(&self, at: u32) -> usize {
        let after = self.rows.partition_point(|row| row.at <= at);
        let Some(last) = after.checked_sub(1) else {
            return 0;
        };
        // (Of several that begin there, the first with anything to be seen:
        // the empty ones go before.)
        let there = self.rows[last].at;
        let first = self.rows.partition_point(|row| row.at < there);
        let empty = |row: &&Row| row.pieces.0 == row.pieces.1 && row.ground == Ground::None;
        first + self.rows[first..last].iter().take_while(empty).count()
    }
}

/// Lay a file out for a page `cols` cells across: as it is meant, or as it is
/// written (`raw`). None, if it is told to `stop` before that is done.
pub fn lay(doc: &Doc, cols: u16, raw: bool, stop: &AtomicBool) -> Option<Laid> {
    let cols = cols.max(COLS_LEAST);
    let raw = raw || doc.plain;
    let mut layer = Layer {
        doc,
        text: if raw { &doc.source } else { &doc.said },
        out: Laid {
            cols,
            raw,
            bars: vec![Vec::new()],
            ..Laid::default()
        },
        indents: Vec::new(),
    };
    if raw {
        layer.as_written(stop)?;
    } else {
        layer.frames();
        for n in 0..doc.blocks.len() {
            if n % 64 == 0 && stop.load(Ordering::SeqCst) {
                return None;
            }
            layer.block(n, stop)?;
        }
    }
    layer.out.rows.shrink_to_fit();
    layer.out.pieces.shrink_to_fit();
    Some(layer.out)
}

// ---- breaking a line --------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Is {
    Space,
    Tab,
    /// A character as wide as two, after which a line may be broken.
    Wide,
    /// One within a word after which it is broken sooner than elsewhere.
    Soft,
    Other,
}

/// A text, a glyph at a time: how long each is in bytes, how many cells it
/// takes and what it is.
struct Steps<'a> {
    text: &'a str,
    at: usize,
    word: std::vec::IntoIter<(usize, usize, Is)>,
}

impl<'a> Steps<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            at: 0,
            word: Vec::new().into_iter(),
        }
    }
}

impl Iterator for Steps<'_> {
    type Item = (usize, usize, Is);

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(step) = self.word.next() {
            return Some(step);
        }
        let bytes = self.text.as_bytes();
        let byte = *bytes.get(self.at)?;
        let plain = bytes.get(self.at + 1).is_none_or(u8::is_ascii);
        if plain && matches!(byte, b' '..=b'~' | b'\t') {
            self.at += 1;
            let is = match byte {
                b' ' => Is::Space,
                b'\t' => Is::Tab,
                b'/' | b'-' | b'_' | b'.' | b',' | b';' | b':' | b'?' | b'&' | b'=' | b'|' => {
                    Is::Soft
                }
                _ => Is::Other,
            };
            return Some((1, 1, is));
        }
        // (Up to the next space: what goes together is within that.)
        let rest = &self.text[self.at..];
        let first = rest.chars().next().map_or(1, char::len_utf8);
        let end = rest[first..]
            .find([' ', '\t'])
            .map_or(rest.len(), |at| first + at);
        self.at += end;
        let of = |(range, glyph): (Range<usize>, crate::changes::page::Glyph)| {
            let cells = usize::from(glyph.cells());
            let is = if cells == 2 { Is::Wide } else { Is::Other };
            (range.len(), cells, is)
        };
        let glyphs: Vec<_> = glyphs(&rest[..end]).into_iter().map(of).collect();
        self.word = glyphs.into_iter();
        self.word.next()
    }
}

/// How many cells some text takes: tabs as if it began a line.
fn cells(text: &str) -> usize {
    if text.is_ascii() && !text.contains('\t') {
        return text.len();
    }
    let step = |all: usize, (_, cells, is): (usize, usize, Is)| match is {
        Is::Tab => all + TAB - all % TAB,
        _ => all + cells,
    };
    Steps::new(text).fold(0, step)
}

/// Break a line for rows `room` cells across (and `hang` fewer after the
/// first): between words, or after what takes two cells, and within a word
/// only if it is longer than a row. `each` is given where in the line each
/// row begins and ends, and how many cells of the line are before it. The
/// spaces a row ends with are its own, and have no room to need.
fn broken(line: &str, room: usize, hang: usize, mut each: impl FnMut(Range<usize>, usize)) {
    let room = room.max(2);
    if line.len() <= room && line.bytes().all(|b| (b' '..=b'~').contains(&b)) {
        return each(0..line.len(), 0);
    }
    let mut most = room;
    let rest = room.saturating_sub(hang).max(2);
    // Where the row begins, and what is before it.
    let (mut from, mut before) = (0, 0);
    // How far the line has been gone along: in bytes, in all its cells, and
    // in those of this row.
    let (mut at, mut all, mut used) = (0, 0, 0);
    // Where it could be broken: after a space or the like, or within a word.
    let mut after: Option<(usize, usize)> = None;
    let mut within: Option<(usize, usize)> = None;
    // Whether there is anything on the row yet but room.
    let mut begun = false;
    for (len, cells, is) in Steps::new(line) {
        let cells = match is {
            Is::Tab => TAB - all % TAB,
            _ => cells,
        };
        let blank = matches!(is, Is::Space | Is::Tab);
        while !blank && used > 0 && used + cells > most {
            // (What is left over has room in the next row: that begins no
            // further in than where this one can first be broken.)
            let place = after.take().or(within.take());
            let (to, cells_to) = place.unwrap_or((at, used));
            within = None;
            each(from..to, before);
            (from, before) = (to, before + cells_to);
            used -= cells_to;
            most = rest;
        }
        at += len;
        all += cells;
        used += cells;
        begun |= !blank;
        match is {
            // (Not after what a line is set in by: that row would be empty.)
            Is::Space | Is::Tab if !begun => {}
            Is::Space | Is::Tab | Is::Wide => after = Some((at, used)),
            Is::Soft if 2 * used >= most => within = Some((at, used)),
            _ => {}
        }
    }
    each(from..line.len(), before);
}

// ---- laying out ---------------------------------------------------------------

struct Layer<'a> {
    doc: &'a Doc,
    text: &'a str,
    out: Laid,
    /// For each of the frames, the first cell of what is in it, and which bars
    /// are beside that.
    indents: Vec<(u16, u32)>,
}

impl Layer<'_> {
    /// Work out how far in each quote and each list is. Those that are very
    /// far in are not any further: there has to be room to read.
    fn frames(&mut self) {
        let most = self.out.cols / 2;
        self.indents.reserve(self.doc.frames.len());
        for (n, frame) in self.doc.frames.iter().enumerate() {
            let (indent, bars) = match n {
                0 => (0, 0),
                _ => self.indents[frame.parent as usize],
            };
            let by = match frame.around {
                Around::Page => 0,
                Around::Quote(_) => 2,
                Around::Item { list, .. } => {
                    self.doc.lists.get(list as usize).map_or(2, |wide| wide + 1)
                }
                Around::Foot => 4,
            };
            if indent + by > most {
                self.indents.push((indent, bars));
                continue;
            }
            let bars = match frame.around {
                Around::Quote(ink) => {
                    let mut all = self.out.bars[bars as usize].clone();
                    all.push((n as u32, indent, ink));
                    self.out.bars.push(all);
                    self.out.bars.len() as u32 - 1
                }
                _ => bars,
            };
            self.indents.push((indent + by, bars));
        }
    }

    /// The bars that are beside both of two blocks.
    fn shared_bars(&mut self, a: u32, b: u32) -> u32 {
        if a == b {
            return a;
        }
        let (one, other) = (&self.out.bars[a as usize], &self.out.bars[b as usize]);
        let same = one.iter().zip(other).take_while(|(a, b)| a == b).count();
        if same == one.len() {
            return a;
        }
        if same == other.len() {
            return b;
        }
        if same == 0 {
            return 0;
        }
        let shared = one[..same].to_vec();
        self.out.bars.push(shared);
        self.out.bars.len() as u32 - 1
    }

    /// Put a row on the page.
    fn row(&mut self, pieces: Vec<Piece>, row: Row) {
        let from = self.out.pieces.len() as u32;
        self.out.pieces.extend(pieces);
        // (Where a row begins never goes back, so that one can be looked for
        // by that.)
        let least = self.out.rows.last().map_or(0, |last| last.at);
        self.out.rows.push(Row {
            pieces: (from, self.out.pieces.len() as u32),
            at: row.at.max(least),
            ..row
        });
    }

    fn block(&mut self, n: usize, stop: &AtomicBool) -> Option<()> {
        let block = &self.doc.blocks[n];
        let (indent, bars) = self.indents[block.frame as usize];
        if let Some(before) = n.checked_sub(1).map(|n| &self.doc.blocks[n]) {
            let beside = self.shared_bars(self.indents[before.frame as usize].1, bars);
            for _ in 0..self.gap(before, block) {
                self.row(
                    Vec::new(),
                    Row {
                        at: block.at,
                        bars: beside,
                        ..Row::default()
                    },
                );
            }
        }
        let first = self.out.rows.len();
        let quoted = self.out.bars[bars as usize].last();
        let base = Row {
            at: block.at,
            bars,
            left: quoted.map_or(0, |(_, x, _)| x + 2),
            ..Row::default()
        };
        match &block.kind {
            Kind::Text(rich, 1) => {
                let (left, ground) = (indent, Ground::Title);
                let base = Row {
                    left,
                    ground,
                    ..base
                };
                let edge = Row { deco: true, ..base };
                self.row(Vec::new(), edge);
                self.lines(*rich, indent, base, true);
                self.row(Vec::new(), edge);
                // (What stands before an item of a list, by its text.)
                self.markers(block, first + 1);
                return Some(());
            }
            Kind::Text(rich, level) => {
                self.lines(*rich, indent, base, true);
                if *level == 2 {
                    self.rule('\u{2500}', Ink::Faint, indent, base);
                }
            }
            Kind::Written(rich) => self.lines(*rich, indent, base, false),
            Kind::Code(rich) => self.code(*rich, indent, base),
            Kind::Table(table) => self.table(table, indent, base, stop)?,
            Kind::Rule => self.rule('\u{2500}', Ink::Faint, indent, base),
        }
        self.markers(block, first);
        Some(())
    }

    /// How many empty rows there are between two blocks.
    fn gap(&self, a: &Block, b: &Block) -> usize {
        let root = |block: &Block| self.doc.frames[block.frame as usize].root;
        let level = |block: &Block| match block.kind {
            Kind::Text(_, level) => level,
            _ => 0,
        };
        // (Items of a list that are right under one another; and what kind
        // of note a quote is, over what it says.)
        let named = root(a) == 0 && a.frame == b.frame;
        if a.tight && root(a) == root(b) && (b.tight || named) {
            return 0;
        }
        match level(b) {
            1 | 2 if level(a) == 0 => 2,
            _ => 1,
        }
    }

    /// What stands before the items that begin with a block, on its first
    /// row.
    fn markers(&mut self, block: &Block, first: usize) {
        let (mut frame, mut left) = (block.frame, block.begins);
        let mut found = Vec::new();
        while left > 0 && frame > 0 {
            let of = self.doc.frames[frame as usize];
            if let Around::Item { list, marker, done } = of.around {
                left -= 1;
                let wide = self.doc.lists.get(list as usize).copied().unwrap_or(1);
                let (indent, _) = self.indents[frame as usize];
                let own = width(&self.text[marker.0 as usize..marker.1 as usize]);
                // (Numbers end in the same cell.)
                let x = (indent.saturating_sub(wide + 1)) + wide.saturating_sub(own);
                let ink = match done {
                    Some(true) => Ink::Done,
                    _ => Ink::Marker,
                };
                found.push((x, marker, ink, done));
            }
            frame = of.parent;
        }
        // (Very far in, several would be in the same cells: the last is.)
        found.reverse();
        found.dedup_by(|next, kept| {
            let same = next.0 <= kept.0;
            if same {
                *kept = *next;
            }
            same
        });
        let Some(row) = self.out.rows.get(first).copied() else {
            return;
        };
        let pieces = found.into_iter().map(|(x, marker, ink, done)| match done {
            // (A box in the place of the marker.)
            Some(done) => Piece {
                x,
                face: FILL,
                ink,
                from: u32::from(if done { '\u{2611}' } else { '\u{2610}' }),
                to: 1,
                link: 0,
            },
            None => Piece {
                x,
                face: 0,
                ink,
                from: marker.0,
                to: marker.1,
                link: 0,
            },
        });
        let pieces: Vec<Piece> = pieces.collect();
        if pieces.is_empty() {
            return;
        }
        // (Its row is among the last, and those after it move along.)
        let (at, by) = (row.pieces.0 as usize, pieces.len() as u32);
        self.out.pieces.splice(at..at, pieces);
        self.out.rows[first].pieces.1 += by;
        for row in &mut self.out.rows[first + 1..] {
            row.pieces.0 += by;
            row.pieces.1 += by;
        }
    }

    /// Lines of text, each broken into as many rows as it takes: between
    /// words, or (as it is written) with what goes on a little further in.
    fn lines(&mut self, rich: Rich, indent: u16, base: Row, words: bool) {
        let room = usize::from(self.out.cols - indent);
        let hang = if words { 0 } else { 2.min(room / 4) };
        let of = (self.doc, self.text);
        set(of, rich, room, hang, |pieces, joined, at| {
            let row = Row {
                at: at.unwrap_or(base.at),
                joined,
                ..base
            };
            self.row(shifted(pieces, indent), row);
        });
    }

    fn rule(&mut self, sign: char, ink: Ink, indent: u16, base: Row) {
        let piece = fill(indent, sign, self.out.cols - indent, ink);
        let row = Row { deco: true, ..base };
        self.row(vec![piece], row);
    }

    /// Code, on a ground of its own, which goes a cell further than it does on
    /// either side. What there is no room for goes on in the next row, with a
    /// sign there that it does.
    fn code(&mut self, rich: Rich, left: u16, base: Row) {
        let room = usize::from(self.out.cols - left);
        let hang = 2.min(room / 4);
        let of = (self.doc, self.text);
        set(of, rich, room, hang, |mut pieces, joined, at| {
            if joined && hang == 2 {
                pieces.insert(0, fill(0, '\u{21aa}', 1, Ink::Faint));
            }
            let row = Row {
                at: at.unwrap_or(base.at),
                joined,
                left,
                ground: Ground::Code,
                ..base
            };
            self.row(shifted(pieces, left), row);
        });
    }

    /// The file as it is written, a line of it under another.
    fn as_written(&mut self, stop: &AtomicBool) -> Option<()> {
        let room = usize::from(self.out.cols);
        let text = self.text;
        let mut from = 0;
        for (n, line) in text.split_inclusive('\n').enumerate() {
            if n % 256 == 0 && stop.load(Ordering::SeqCst) {
                return None;
            }
            let bare = line.strip_suffix('\n').unwrap_or(line);
            let bare = bare.strip_suffix('\r').unwrap_or(bare);
            // (What goes on is as far in as the line is, and a little more.)
            let lead = bare.len() - bare.trim_start_matches(' ').len();
            let hang = (lead + 2).min(room / 3);
            broken(bare, room, hang, |range, before| {
                let joined = range.start > 0;
                let run = Run {
                    to: (from + range.end) as u32,
                    at: (from + range.start) as u32,
                    face: 0,
                    ink: Ink::Text,
                    link: 0,
                };
                let mut cutter = Cutter {
                    text,
                    runs: &[run],
                    next: 0,
                    from: run.at,
                };
                let x = if joined { hang } else { 0 };
                let place = from + range.start..from + range.end;
                let (pieces, _) = cutter.cut(place, before, x);
                self.row(
                    pieces,
                    Row {
                        at: run.at,
                        joined,
                        ..Row::default()
                    },
                );
            });
            from += line.len();
        }
        Some(())
    }

    // ---- a table -----------------------------------------------------------------

    fn rich_text(&self, rich: Rich) -> &str {
        let runs = &self.doc.runs[rich.runs.0 as usize..rich.runs.1 as usize];
        let to = runs.last().map_or(rich.from, |run| run.to);
        &self.text[rich.from as usize..to as usize]
    }

    /// A table: its columns as wide as what is in them, or where there is no
    /// room for that, as wide as they can be, with what is in a cell broken
    /// over rows. With so many columns that none would have room for a word,
    /// it is a list instead.
    fn table(&mut self, table: &Table, indent: u16, base: Row, stop: &AtomicBool) -> Option<()> {
        let many = table.aligns.len().max(1);
        let room = usize::from(self.out.cols - indent);
        let lines = BETWEEN * (many - 1);
        if many * COLUMN.start + lines > room {
            return self.table_as_list(table, indent, base, stop);
        }
        // How wide each column would be, and how wide its longest word is; and
        // the same of what is under its head.
        let mut wide = vec![1usize; many];
        let mut least = vec![1usize; many];
        let mut under = vec![0usize; many];
        for (n, (from, to)) in table.rows.iter().enumerate() {
            if n % 256 == 0 && stop.load(Ordering::SeqCst) {
                return None;
            }
            for (column, cell) in (*from..*to).enumerate().take(many) {
                let text = self.rich_text(table.cells[cell as usize]);
                for line in text.split('\n') {
                    wide[column] = wide[column].max(cells(line));
                    // (Of what is very long, no more than would be kept room
                    // for.)
                    let word = |word: &str| match word.len() > 4 * COLUMN.end {
                        true => COLUMN.end,
                        false => cells(word),
                    };
                    let longest = line.split([' ', '\t']).map(word).max().unwrap_or(1);
                    least[column] = least[column].max(longest);
                    if n > 0 {
                        under[column] = under[column].max(cells(line));
                    }
                }
                if n > 0 && text.contains('\n') {
                    under[column] = usize::MAX;
                }
            }
        }
        let Some(columns) = shared(&wide, &least, room - lines) else {
            return self.table_as_list(table, indent, base, stop);
        };
        // (Where any cell goes on over rows, there is a line between any two
        // rows of the table: else one could not be told from the next.)
        let lined = under.iter().zip(&columns).any(|(under, wide)| under > wide);
        let last = table.rows.len().saturating_sub(1);
        let left = base.left.max(indent);
        for (n, row) in table.rows.iter().enumerate() {
            if n % 64 == 0 && stop.load(Ordering::SeqCst) {
                return None;
            }
            let (rows, at) = self.table_row(table, *row, &columns, indent);
            let base = Row {
                at: at.unwrap_or(base.at),
                left,
                ..base
            };
            let ground = if n == 0 { Ground::Heads } else { Ground::None };
            for pieces in rows {
                self.row(pieces, Row { ground, ..base });
            }
            if (n == 0 && last > 0) || (lined && n < last) {
                let sign = if n == 0 { '\u{2500}' } else { '\u{2508}' };
                self.table_line(&columns, indent, base, sign, n == 0);
            }
        }
        Some(())
    }

    /// The line between two rows of a table.
    fn table_line(&mut self, columns: &[usize], indent: u16, base: Row, sign: char, heads: bool) {
        let mut pieces = Vec::new();
        let mut x = usize::from(indent);
        for (n, wide) in columns.iter().enumerate() {
            let first = n == 0;
            // (With the cell either side of what is between two.)
            let from = if first { x } else { x - 1 };
            let after = usize::from(n + 1 < columns.len());
            let to = x + wide + after;
            pieces.push(fill(from as u16, sign, (to - from) as u16, Ink::Faint));
            if after > 0 {
                let cross = if heads { '\u{253c}' } else { '\u{2502}' };
                pieces.push(fill(to as u16, cross, 1, Ink::Faint));
            }
            x += wide + BETWEEN;
        }
        self.row(pieces, Row { deco: true, ..base });
    }

    /// A row of a table: as many rows of the page as its highest cell takes,
    /// and where in the file it begins.
    fn table_row(
        &self,
        table: &Table,
        (from, to): (u32, u32),
        columns: &[usize],
        indent: u16,
    ) -> (Vec<Vec<Piece>>, Option<u32>) {
        let mut rows: Vec<Vec<Piece>> = vec![Vec::new()];
        let mut began: Option<u32> = None;
        let mut x = usize::from(indent);
        for (column, wide) in columns.iter().enumerate() {
            let mut n = 0;
            let mut put = |pieces: Vec<Piece>, _, at: Option<u32>| {
                began = began.or(at);
                let used = pieces.last().map_or(0, |last| {
                    let text = &self.text[last.from as usize..last.to as usize];
                    usize::from(last.x) + cells(text.trim_end_matches(' '))
                });
                let left = wide.saturating_sub(used);
                let by = match table.aligns.get(column) {
                    Some(Alignment::Right) => left,
                    Some(Alignment::Center) => left / 2,
                    _ => 0,
                };
                if rows.len() <= n {
                    rows.push(Vec::new());
                }
                rows[n].extend(shifted(pieces, (x + by) as u16));
                n += 1;
            };
            if let Some(cell) = (from + column as u32..to).next() {
                let cell = table.cells[cell as usize];
                set((self.doc, self.text), cell, *wide, 0, &mut put);
            }
            x += wide + BETWEEN;
        }
        for pieces in &mut rows {
            let mut x = usize::from(indent);
            for wide in &columns[..columns.len() - 1] {
                x += wide + BETWEEN;
                pieces.push(fill(x as u16 - 2, '\u{2502}', 1, Ink::Faint));
            }
            pieces.sort_by_key(|piece| piece.x);
        }
        (rows, began)
    }

    /// A table with more columns than there is room for: each of its rows a
    /// list of what is in it, by the heads of the columns.
    fn table_as_list(
        &mut self,
        table: &Table,
        indent: u16,
        base: Row,
        stop: &AtomicBool,
    ) -> Option<()> {
        let room = usize::from(self.out.cols - indent);
        let hang = 2.min(room / 4);
        let heads: Vec<Rich> = match table.rows.first() {
            Some((from, to)) => table.cells[*from as usize..*to as usize].to_vec(),
            None => return Some(()),
        };
        // How much of each head is said each time: one that is very long is
        // said whole once, before all else.
        let short: Vec<usize> = heads
            .iter()
            .map(|head| {
                let text = self.rich_text(*head);
                let end = text.find('\n').unwrap_or(text.len());
                let mut used = 0;
                for (len, cells, _) in Steps::new(&text[..end]) {
                    if used + cells > HEAD_MOST.min(room / 2) {
                        break;
                    }
                    used += len;
                }
                used
            })
            .collect();
        let whole = |n: usize| short[n] == self.rich_text(heads[n]).len();
        if !(0..heads.len()).all(whole) || table.rows.len() == 1 {
            for head in &heads {
                self.lines(*head, indent, base, true);
            }
            self.rule('\u{2500}', Ink::Faint, indent, base);
        }
        let mut before = false;
        for (n, (from, to)) in table.rows.iter().enumerate().skip(1) {
            if n % 64 == 0 && stop.load(Ordering::SeqCst) {
                return None;
            }
            if std::mem::replace(&mut before, true) {
                self.rule('\u{2508}', Ink::Faint, indent, base);
            }
            for (column, cell) in (*from..*to).enumerate() {
                let cell = table.cells[cell as usize];
                let (Some(head), false) = (heads.get(column), self.rich_text(cell).is_empty())
                else {
                    continue;
                };
                let name = Piece {
                    x: 0,
                    face: BOLD,
                    ink: Ink::Marker,
                    from: head.from,
                    to: head.from + short[column] as u32,
                    link: 0,
                };
                let used = cells(&self.text[name.from as usize..name.to as usize]);
                // (What is in the cell begins two cells after its head, on
                // the same row, and is as wide as that leaves.)
                let left = (used + 2).min(room / 2).max(hang);
                let mut first = true;
                let of = (self.doc, self.text);
                set(of, cell, room - left, 0, |pieces, joined, at| {
                    let mut pieces = shifted(pieces, left as u16);
                    if std::mem::take(&mut first) && used > 0 {
                        pieces.insert(0, name);
                    }
                    let row = Row {
                        at: at.unwrap_or(base.at),
                        joined,
                        ..base
                    };
                    self.row(shifted(pieces, indent), row);
                });
            }
        }
        Some(())
    }
}

/// The rows some text takes in a room: `each` is given the pieces of one,
/// whether it goes on from the one before, and where in the file it begins, if
/// there is anything in it.
fn set(
    (doc, text): (&Doc, &str),
    rich: Rich,
    room: usize,
    hang: usize,
    mut each: impl FnMut(Vec<Piece>, bool, Option<u32>),
) {
    let runs = &doc.runs[rich.runs.0 as usize..rich.runs.1 as usize];
    let from = rich.from as usize;
    let to = runs.last().map_or(from, |run| run.to as usize);
    let mut cutter = Cutter {
        text,
        runs,
        next: 0,
        from: rich.from,
    };
    let mut line_from = from;
    for line in text[from..to].split('\n') {
        broken(line, room, hang, |range, before| {
            let joined = range.start > 0;
            let place = line_from + range.start..line_from + range.end;
            let x = if joined { hang } else { 0 };
            let (pieces, at) = cutter.cut(place, before, x);
            each(pieces, joined, at);
        });
        line_from += line.len() + 1;
    }
}

/// How wide each column of a table is, given how wide it would be and how wide
/// its longest word is, in so much room: as wide as it would be, or where
/// there is no room for that, those that need more than their share as wide as
/// each other. None, if there is not even room for some of a word in each.
fn shared(wide: &[usize], least: &[usize], room: usize) -> Option<Vec<usize>> {
    if wide.iter().sum::<usize>() <= room {
        return Some(wide.to_vec());
    }
    let floor = |most: usize| -> Vec<usize> {
        let of = |(wide, least): (&usize, &usize)| (*least).min(most).max(COLUMN.start).min(*wide);
        wide.iter().zip(least).map(of).collect()
    };
    // (Room for the longest words, or for as much of them as there can be.)
    let floors = (COLUMN.start..=COLUMN.end)
        .rev()
        .map(floor)
        .find(|floors| floors.iter().sum::<usize>() <= room)?;
    let at_level = |level: usize| -> Vec<usize> {
        let of = |(wide, floor): (&usize, &usize)| (*wide).min(level).max(*floor);
        wide.iter().zip(&floors).map(of).collect()
    };
    let fits = |level: &usize| at_level(*level).iter().sum::<usize>() <= room;
    let level = (0..=room).rev().find(fits).unwrap_or(0);
    let mut columns = at_level(level);
    // (What is left over, a cell each.)
    let mut left = room - columns.iter().sum::<usize>();
    for (column, wide) in columns.iter_mut().zip(wide) {
        if left > 0 && *column < *wide {
            *column += 1;
            left -= 1;
        }
    }
    Some(columns)
}

/// A character over and over.
fn fill(x: u16, sign: char, many: u16, ink: Ink) -> Piece {
    Piece {
        x,
        face: FILL | DECO,
        ink,
        from: u32::from(sign),
        to: u32::from(many),
        link: 0,
    }
}

fn shifted(mut pieces: Vec<Piece>, by: u16) -> Vec<Piece> {
    for piece in &mut pieces {
        piece.x = piece.x.saturating_add(by);
    }
    pieces
}

/// Cuts text up where the way it is written changes, one row after another.
struct Cutter<'a> {
    text: &'a str,
    runs: &'a [Run],
    /// The run that is come to, and where it begins.
    next: usize,
    from: u32,
}

impl Cutter<'_> {
    /// The pieces of some of the text (which begins no sooner than what was
    /// cut last ended), from cell `x` of its row on, with so many cells of its
    /// line before it; and where in the file it begins. What is after a tab is
    /// a piece of its own.
    fn cut(&mut self, place: Range<usize>, before: usize, x: usize) -> (Vec<Piece>, Option<u32>) {
        let mut pieces: Vec<Piece> = Vec::new();
        let mut began = None;
        let (mut at, mut column) = (place.start, before);
        while let Some(run) = self.runs.get(self.next) {
            let to = (run.to as usize).min(place.end);
            if at < to {
                began = began.or(Some(run.at + (at as u32).saturating_sub(self.from)));
            }
            while at < to {
                let rest = &self.text[at..to];
                let tab = rest.find('\t').map(|tab| tab + 1);
                let end = at + tab.unwrap_or(rest.len());
                pieces.push(Piece {
                    x: (x + column - before).min(usize::from(u16::MAX)) as u16,
                    face: run.face,
                    ink: run.ink,
                    from: at as u32,
                    to: end as u32,
                    link: run.link,
                });
                column += cells(&self.text[at..end - usize::from(tab.is_some())]);
                if tab.is_some() {
                    column += TAB - column % TAB;
                }
                at = end;
            }
            if run.to as usize > place.end || self.next + 1 == self.runs.len() {
                break;
            }
            self.from = run.to;
            self.next += 1;
        }
        (pieces, began)
    }
}
