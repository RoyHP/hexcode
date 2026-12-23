//! A Markdown file that is open: how far down one is in it, what is selected
//! and what is looked for, what a key or the pointer does, and the rows in
//! sight as cells. What it cannot do itself (open a link, copy), it says.
//!
//! Only the rows in sight are ever drawn. Laying it out is not done here
//! either: it is given a page that is ([`super::lay`]), and another when the
//! window is as wide as another or the file is another now, and stays where it
//! was in it.

use std::{
    ops::Range,
    sync::Arc,
    time::{Duration, Instant},
};

use super::{
    blocks::{Doc, Ink},
    colours::Colours,
    lay::{DECO, FILL, Ground, Laid, Piece, Row},
    moved,
};
use crate::{
    changes::{
        canvas::Canvas,
        page::{Glyph, glyphs},
    },
    search::{self, Match, Needle, ViewRow},
    session::{Frame, Key, KeyAction, KeyInput, Mods, cell_flags::BOLD},
};

/// The room left beside what is on the page, in cells: on each side. (Behind
/// code there is a ground that goes a cell into it.)
pub const SIDE: u16 = 2;
/// How long a second click may take to be one of two.
const TWICE: Duration = Duration::from_millis(500);

/// A place on the page: a row of it, and the cells of the glyph there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Spot {
    row: usize,
    from: u16,
    to: u16,
}

/// Where one is in a file, whatever it is laid out for: where in it a row
/// begins, and which of the rows that begin there, counted from the first with
/// anything to be seen on it (some are before that, and some after).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub at: u32,
    which: isize,
}

/// What a key or a click asks for that is not the page's to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    Nothing,
    /// This is to be copied.
    Copy(String),
    /// It is to be shown as it is written, or as it is meant again.
    Turn,
    /// Back to the file one came from.
    Back,
    /// A link was clicked, by its number.
    Follow(u32),
    /// What is on the clipboard is to be put in the find bar.
    Paste,
}

/// What is looked for on the page.
#[derive(Default)]
struct Finding {
    input: search::Input,
    /// Every row of the page as it is searched, one after another, and where
    /// each of them ends.
    text: String,
    ends: Vec<usize>,
    needle: Option<Needle>,
    found: Vec<Match>,
    current: Option<usize>,
}

pub struct Sheet {
    doc: Arc<Doc>,
    laid: Arc<Laid>,
    /// How many rows are in sight.
    rows: u16,
    /// The first of them; and where in the file that was when it was last gone
    /// to: laid out for other widths one after another, it does not creep up.
    top: usize,
    anchor: Place,
    picked: Option<(Spot, Spot)>,
    /// Where the button went down, while it is.
    held: Option<Spot>,
    clicked: Option<(Instant, Spot)>,
    /// The link the pointer is on.
    pointed: Option<u32>,
    finding: Option<Finding>,
}

/// What is in the cells of a row, in order: a glyph of the text, by where it
/// is in that, or a sign that stands for something.
struct Seen {
    x: u16,
    cells: u16,
    said: Result<Range<usize>, char>,
}

impl Sheet {
    pub fn new(doc: Arc<Doc>, laid: Arc<Laid>, rows: u16) -> Self {
        Self {
            doc,
            laid,
            rows: rows.max(1),
            top: 0,
            anchor: Place::default(),
            picked: None,
            held: None,
            clicked: None,
            pointed: None,
            finding: None,
        }
    }

    /// The file is another now, or is laid out otherwise. What is in sight
    /// stays, as far as it is still there.
    pub fn put(&mut self, doc: Arc<Doc>, laid: Arc<Laid>) {
        if !Arc::ptr_eq(&doc, &self.doc) {
            self.anchor.at = moved(&self.doc.source, &doc.source, self.anchor.at);
        }
        (self.doc, self.laid) = (doc, laid);
        (self.picked, self.held, self.pointed) = (None, None, None);
        self.settle();
        if let Some(finding) = &mut self.finding {
            let input = std::mem::take(&mut finding.input);
            let (top, anchor) = (self.top, self.anchor);
            self.look_for(input);
            // (Nobody asked to go to any of it.)
            (self.top, self.anchor) = (top, anchor);
        }
    }

    /// Have in sight, at the top, what was there when it was last gone to.
    fn settle(&mut self) {
        let first = self.laid.row_at(self.anchor.at);
        let there = self.laid.rows.get(first).map(|row| row.at);
        let same = |row: &&Row| Some(row.at) == there;
        self.top = match self.anchor.which {
            before if before < 0 => {
                let rows = self.laid.rows[..first].iter().rev();
                first - rows.take(before.unsigned_abs()).take_while(same).count()
            }
            after => {
                let rows = self.laid.rows.iter().skip(first + 1);
                first + rows.take(after.unsigned_abs()).take_while(same).count()
            }
        };
        self.top = self.top.min(self.furthest());
    }

    pub fn doc(&self) -> &Arc<Doc> {
        &self.doc
    }

    pub fn is_raw(&self) -> bool {
        self.laid.raw
    }

    /// How much memory the page takes, about.
    pub fn weight(&self) -> usize {
        self.laid.weight()
    }

    /// How many cells across it is drawn, with the room beside it.
    pub fn cols(&self) -> u16 {
        self.laid.cols + 2 * SIDE
    }

    /// How many rows the page has in all.
    pub fn height(&self) -> usize {
        self.laid.rows.len()
    }

    /// Have so many rows in sight. Returns whether that is news.
    pub fn fit(&mut self, rows: u16) -> bool {
        let rows = rows.max(1);
        let news = rows != self.rows;
        self.rows = rows;
        self.top = self.top.min(self.furthest());
        news
    }

    fn furthest(&self) -> usize {
        self.height().saturating_sub(usize::from(self.rows))
    }

    fn scroll_to(&mut self, top: usize) -> bool {
        let top = top.min(self.furthest());
        let news = top != self.top;
        self.top = top;
        if news {
            let at = self.laid.rows.get(top).map_or(0, |row| row.at);
            let which = top as isize - self.laid.row_at(at) as isize;
            self.anchor = Place { at, which };
        }
        news
    }

    /// Go down by so many rows, or up. Returns whether that is anywhere else.
    pub fn scroll(&mut self, by: i64) -> bool {
        let top = (self.top as i64).saturating_add(by).max(0);
        self.scroll_to(top as usize)
    }

    /// Go to a place in the file.
    pub fn go(&mut self, at: u32) -> bool {
        self.scroll_to(self.laid.row_at(at))
    }

    /// Where in the file one is: what is at the top.
    pub fn place(&self) -> Place {
        self.anchor
    }

    /// Go back to where one was.
    pub fn go_back(&mut self, to: Place) {
        self.anchor = to;
        self.settle();
    }

    /// Which part of the way down one is, in hundredths; none, where all of
    /// it is in sight.
    pub fn part(&self) -> Option<usize> {
        let all = self.furthest();
        (all > 0).then(|| (100 * self.top + all / 2) / all)
    }

    /// Which part of the page is in sight: where that begins and how much it
    /// is, of one; none, if it is all of it.
    pub fn bar(&self) -> Option<(f32, f32)> {
        let all = self.height() as f32;
        (self.furthest() > 0).then(|| (self.top as f32 / all, f32::from(self.rows) / all))
    }

    // ---- what is where ------------------------------------------------------------

    /// What is in the cells of a row, but for what is there only to look at.
    fn seen(&self, row: &Row) -> Vec<Seen> {
        let text = self.laid.text(&self.doc);
        let mut out = Vec::new();
        for piece in self.laid.pieces(row) {
            if piece.face & DECO != 0 {
                continue;
            }
            if piece.face & FILL != 0 {
                let sign = char::from_u32(piece.from).unwrap_or(' ');
                out.push(Seen {
                    x: piece.x,
                    cells: 1,
                    said: Err(sign),
                });
                continue;
            }
            let from = piece.from as usize;
            let mut x = piece.x;
            for (range, glyph) in glyphs(&text[from..piece.to as usize]) {
                let cells = match glyph {
                    // (How far it goes is seen by where the next piece is.)
                    Glyph::Tab(_) => 1,
                    glyph => glyph.cells(),
                };
                out.push(Seen {
                    x,
                    cells,
                    said: Ok(from + range.start..from + range.end),
                });
                x = x.saturating_add(cells);
            }
        }
        out
    }

    /// The place at a cell of a row in sight, or past what is in that. (Cells
    /// here are counted from where the text begins: see [`SIDE`].)
    fn spot(&self, col: u16, row: u16) -> Option<Spot> {
        let at = self.top + usize::from(row);
        let of = self.laid.rows.get(at)?;
        let seen = self.seen(of);
        let on = seen
            .iter()
            .find(|seen| col < seen.x.saturating_add(seen.cells));
        Some(match on {
            Some(seen) => Spot {
                row: at,
                from: seen.x,
                to: seen.x.saturating_add(seen.cells),
            },
            None => Spot {
                row: at,
                from: u16::MAX,
                to: u16::MAX,
            },
        })
    }

    /// The link at a cell of a row in sight.
    fn link_at(&self, col: u16, row: u16) -> Option<u32> {
        let of = self.laid.rows.get(self.top + usize::from(row))?;
        let on = |piece: &&Piece| {
            piece.link > 0 && piece.x <= col && col < piece.x.saturating_add(self.wide(piece))
        };
        let piece = self.laid.pieces(of).iter().find(on)?;
        Some(piece.link)
    }

    /// How many cells a piece takes, without the spaces its row ends with.
    fn wide(&self, piece: &Piece) -> u16 {
        if piece.face & FILL != 0 {
            return piece.to.min(u32::from(u16::MAX)) as u16;
        }
        crate::changes::canvas::width(self.shown(piece))
    }

    /// What a piece says, but for the spaces and the tab it may end with.
    fn shown(&self, piece: &Piece) -> &str {
        let text = self.laid.text(&self.doc);
        text[piece.from as usize..piece.to as usize].trim_end_matches([' ', '\t'])
    }

    /// Where the link goes that the pointer is on, as the file has it.
    pub fn pointed(&self) -> Option<&str> {
        self.doc.link(self.pointed?)
    }

    // ---- what is selected -----------------------------------------------------------

    pub fn has_picked(&self) -> bool {
        self.picked.is_some()
    }

    fn pick(&mut self, a: Spot, b: Spot) {
        self.picked = Some(if a <= b { (a, b) } else { (b, a) });
    }

    /// Which cells of a row are selected.
    fn picked_in(&self, row: usize) -> Option<Range<u16>> {
        let (from, to) = self.picked?;
        if row < from.row || row > to.row {
            return None;
        }
        let start = if row == from.row { from.from } else { 0 };
        let end = if row == to.row { to.to } else { u16::MAX };
        (start < end).then_some(start..end)
    }

    /// The text that is selected: a line of the file on one line, however many
    /// rows it takes, and what is set out in columns with room between them.
    pub fn picked_text(&self) -> Option<String> {
        let (from, to) = self.picked?;
        let text = self.laid.text(&self.doc);
        let mut out = String::new();
        let mut first = true;
        for at in from.row..=to.row {
            let row = self.laid.rows.get(at)?;
            if row.deco {
                continue;
            }
            if !std::mem::take(&mut first) && !row.joined {
                out.push('\n');
            }
            let Some(cells) = self.picked_in(at) else {
                continue;
            };
            // (A row that goes on begins with its text, wherever that is.)
            let mut x = match row.joined {
                true => None,
                false => Some(row.left.max(cells.start)),
            };
            for seen in self.seen(row) {
                if seen.x < cells.start || seen.x >= cells.end {
                    continue;
                }
                let gap = seen.x.saturating_sub(x.unwrap_or(seen.x));
                out.extend(std::iter::repeat_n(' ', usize::from(gap)));
                x = Some(seen.x.saturating_add(seen.cells));
                match seen.said {
                    Ok(range) => {
                        // (A tab goes as far as what is after it.)
                        if &text[range.clone()] == "\t" {
                            x = None;
                        }
                        out.push_str(&text[range]);
                    }
                    Err(sign) => out.push(sign),
                }
            }
        }
        (!out.is_empty()).then_some(out)
    }

    /// Select the word at a place.
    fn pick_word(&mut self, spot: Spot) {
        let Some(row) = self.laid.rows.get(spot.row) else {
            return;
        };
        let text = self.laid.text(&self.doc);
        let of_word = |seen: &Seen| match &seen.said {
            Ok(range) => text[range.clone()]
                .chars()
                .all(|c| c.is_alphanumeric() || "_-./".contains(c)),
            Err(_) => false,
        };
        let seen = self.seen(row);
        let Some(at) = seen.iter().position(|seen| seen.x == spot.from) else {
            return;
        };
        if !of_word(&seen[at]) {
            return;
        }
        let from = seen[..at].iter().rposition(|s| !of_word(s));
        let from = from.map_or(0, |before| before + 1);
        let to = seen[at..].iter().position(|s| !of_word(s));
        let to = to.map_or(seen.len(), |after| at + after) - 1;
        let place = |seen: &Seen| Spot {
            row: spot.row,
            from: seen.x,
            to: seen.x.saturating_add(seen.cells),
        };
        let (from, to) = (place(&seen[from]), place(&seen[to]));
        self.pick(from, to);
    }

    // ---- the pointer ------------------------------------------------------------------

    /// The pointer is at a cell in sight, or at none. Returns whether that
    /// changes what is drawn.
    pub fn hover(&mut self, at: Option<(u16, u16)>) -> bool {
        let on = at.and_then(|(col, row)| self.link_at(col.checked_sub(SIDE)?, row));
        std::mem::replace(&mut self.pointed, on) != on
    }

    pub fn press(&mut self, col: u16, row: u16, now: Instant) {
        self.picked = None;
        let Some(spot) = self.spot(col.saturating_sub(SIDE), row) else {
            return;
        };
        let twice = self
            .clicked
            .take()
            .is_some_and(|(then, was)| now.saturating_duration_since(then) < TWICE && was == spot);
        if twice {
            return self.pick_word(spot);
        }
        (self.clicked, self.held) = (Some((now, spot)), Some(spot));
    }

    /// The pointer moved with the button down, to a cell in sight or to one
    /// above or below those. Returns whether anything changed.
    pub fn drag(&mut self, col: u16, row: i32) -> bool {
        let Some(from) = self.held else { return false };
        let last = i32::from(self.rows) - 1;
        let scrolled = match row {
            row if row < 0 => self.scroll(-1),
            row if row > last => self.scroll(1),
            _ => false,
        };
        let row = row.clamp(0, last) as u16;
        // (Under the last row, to the end of that.)
        let col = col.saturating_sub(SIDE);
        let to = (0..=row).rev().find_map(|row| self.spot(col, row));
        match to {
            Some(to) if to != from || self.picked.is_some() => {
                self.pick(from, to);
                true
            }
            _ => scrolled,
        }
    }

    /// The button was let go: a click, if nothing was selected with it.
    pub fn release(&mut self, col: u16, row: u16) -> Asked {
        let Some(from) = self.held.take() else {
            return Asked::Nothing;
        };
        let col = col.saturating_sub(SIDE);
        match self.link_at(col, row) {
            Some(link) if self.picked.is_none() && self.spot(col, row) == Some(from) => {
                Asked::Follow(link)
            }
            _ => Asked::Nothing,
        }
    }

    // ---- keys ---------------------------------------------------------------------------

    /// A key that went down, or is held. None, if it is not one of the
    /// page's.
    pub fn key(&mut self, input: &KeyInput) -> Option<Asked> {
        let pressed = input.action == KeyAction::Press;
        let has = |mods| input.mods.contains(mods);
        let (shift, cmd) = (has(Mods::SHIFT), has(Mods::SUPER));
        if self.finding.is_some()
            && let Some(asked) = self.find_key(input)
        {
            return Some(asked);
        }
        let page = i64::from(self.rows.saturating_sub(2).max(1));
        match input.key {
            Key::ArrowDown if cmd => self.scroll_to(usize::MAX),
            Key::ArrowUp if cmd => self.scroll_to(0),
            Key::ArrowDown => self.scroll(1),
            Key::ArrowUp => self.scroll(-1),
            Key::Space if shift && !cmd => self.scroll(-page),
            Key::Space | Key::PageDown if !cmd => self.scroll(page),
            Key::PageUp if !cmd => self.scroll(-page),
            Key::Home if !cmd => self.scroll_to(0),
            Key::End if !cmd => self.scroll_to(usize::MAX),
            Key::C if cmd && pressed => {
                let text = self.picked_text();
                return Some(Asked::Copy(text.unwrap_or_else(|| self.doc.source.clone())));
            }
            Key::A if cmd && pressed => {
                let row = self.height().checked_sub(1)?;
                let (from, to) = ((0, 0, 0), (row, u16::MAX, u16::MAX));
                let spot = |(row, from, to)| Spot { row, from, to };
                self.pick(spot(from), spot(to));
                true
            }
            Key::F if cmd && pressed => {
                self.look_for(search::Input::default());
                true
            }
            Key::R if !cmd && pressed => return Some(Asked::Turn),
            Key::Backspace if !cmd && pressed => return Some(Asked::Back),
            Key::BracketLeft if cmd && pressed => return Some(Asked::Back),
            _ => return None,
        };
        Some(Asked::Nothing)
    }

    // ---- finding ------------------------------------------------------------------------

    /// A row as it is searched, each character with the cell it is in.
    fn view_row(&self, at: usize) -> ViewRow {
        let mut view = ViewRow {
            wrapped: self.laid.rows.get(at + 1).is_some_and(|row| row.joined),
            ..ViewRow::default()
        };
        let text = self.laid.text(&self.doc);
        let mut x: Option<u16> = None;
        for seen in self.seen(&self.laid.rows[at]) {
            // (What is set out in columns is not one word.)
            if x.is_some_and(|x| x < seen.x) {
                view.push(' ', x.unwrap_or(0), 1);
            }
            x = Some(seen.x.saturating_add(seen.cells));
            match seen.said {
                Ok(range) => {
                    for c in text[range].chars() {
                        view.push(c, seen.x, seen.cells as u8);
                    }
                }
                Err(sign) => view.push(sign, seen.x, 1),
            }
        }
        view
    }

    fn look_for(&mut self, input: search::Input) {
        let mut finding = Finding {
            input,
            ..Finding::default()
        };
        for at in 0..self.height() {
            finding.text.push_str(&self.view_row(at).text);
            finding.ends.push(finding.text.len());
        }
        search::fold(&mut finding.text);
        self.finding = Some(finding);
        self.find_again();
    }

    /// What is looked for is another text now.
    fn find_again(&mut self) {
        let Some(finding) = &mut self.finding else {
            return;
        };
        finding.needle = Needle::new(finding.input.text());
        (finding.found, finding.current) = (Vec::new(), None);
        let Some(needle) = &finding.needle else {
            return;
        };
        let mut from = 0;
        let rows = finding.ends.iter().enumerate().map(|(at, end)| {
            let text = &finding.text[std::mem::replace(&mut from, *end)..*end];
            let wrapped = self.laid.rows.get(at + 1).is_some_and(|row| row.joined);
            (text, wrapped)
        });
        finding.found = search::find(needle, rows);
        self.find_step(false);
    }

    /// Go to the match after the one that was gone to last, or before it: at
    /// first, to the first from the top of what is in sight on.
    pub fn find_step(&mut self, back: bool) {
        let (top, rows) = (self.top as u32, u32::from(self.rows));
        let Some(finding) = &mut self.finding else {
            return;
        };
        finding.current = match finding.current {
            Some(at) => Some(search::next_step(finding.found.len(), at, back)),
            None => search::first_step(&finding.found, top, top + rows, back),
        };
        let Some(found) = finding.current.and_then(|at| finding.found.get(at)) else {
            return;
        };
        // (Clear of the first rows, which the bar lies over.)
        let row = found.row as usize;
        let in_sight = self.top + 3..self.top + usize::from(self.rows);
        if !in_sight.contains(&row) && !(row < 3 && self.top == 0) {
            self.scroll_to(row.saturating_sub(usize::from(self.rows) / 3));
        }
    }

    /// Put text in the find bar that came otherwise than by a key: composed,
    /// or pasted. Whether anything is another than it was.
    pub fn find_put(&mut self, text: &str) -> bool {
        let finding = self.finding.as_mut();
        let changed = finding.is_some_and(|finding| finding.input.insert(text));
        if changed {
            self.find_again();
        }
        changed
    }

    pub fn find_close(&mut self) -> bool {
        self.finding.take().is_some()
    }

    /// The find bar: what is typed in it, and what it says beside that. None,
    /// while nothing is looked for.
    pub fn find_bar(&self) -> Option<(&search::Input, search::Status)> {
        let finding = self.finding.as_ref()?;
        let many = finding.needle.as_ref().map(|_| finding.found.len());
        let status = search::Status {
            total: many.map(|many| (many, false)),
            current: finding.current.map(|at| at + 1),
            ..search::Status::default()
        };
        Some((&finding.input, status))
    }

    /// A key while something is looked for. None, if it does what it does
    /// anyway.
    fn find_key(&mut self, input: &KeyInput) -> Option<Asked> {
        let pressed = input.action == KeyAction::Press;
        let has = |mods| input.mods.contains(mods);
        let (shift, cmd) = (has(Mods::SHIFT), has(Mods::SUPER));
        let finding = self.finding.as_mut()?;
        let changed = match input.key {
            Key::Escape if pressed => {
                self.finding = None;
                false
            }
            Key::W if cmd && pressed => {
                self.finding = None;
                false
            }
            Key::F if cmd => {
                finding.input.select_all();
                false
            }
            Key::G if cmd => {
                self.find_step(shift);
                false
            }
            Key::Enter | Key::NumpadEnter if !cmd => {
                self.find_step(shift);
                false
            }
            Key::V if cmd && pressed => return Some(Asked::Paste),
            Key::Backspace if cmd => finding.input.clear(),
            Key::Backspace => finding.input.backspace(),
            Key::ArrowLeft | Key::ArrowRight => false,
            Key::ArrowUp | Key::ArrowDown | Key::PageUp | Key::PageDown => return None,
            Key::Home | Key::End => return None,
            _ if cmd => return None,
            _ => match &input.text {
                Some(text) if !has(Mods::CTRL) => finding.input.insert(text),
                _ => false,
            },
        };
        if changed {
            self.find_again();
        }
        Some(Asked::Nothing)
    }

    /// The cells of what was found on a row in sight, and whether each is of
    /// the match that was gone to last.
    fn found_in_sight(&self) -> Vec<(u16, Range<u16>, bool)> {
        let Some(finding) = &self.finding else {
            return Vec::new();
        };
        let Some(needle) = &finding.needle else {
            return Vec::new();
        };
        // (A match may begin some rows above.)
        let long = needle.chars();
        let first = self.top.saturating_sub(long.min(64));
        let last = (self.top + usize::from(self.rows)).min(self.height());
        let views: Vec<ViewRow> = (first..last).map(|at| self.view_row(at)).collect();
        let from = finding.found.partition_point(|m| (m.row as usize) < first);
        let to = finding.found.partition_point(|m| (m.row as usize) < last);
        let mut out = Vec::new();
        for at in from..to {
            let found = Match {
                row: finding.found[at].row - first as u32,
                ..finding.found[at]
            };
            for span in search::spans(&views, found, long) {
                let Some(row) = (first + usize::from(span.row)).checked_sub(self.top) else {
                    continue;
                };
                let current = finding.current == Some(at);
                out.push((row as u16, span.start..span.end, current));
            }
        }
        out
    }

    // ---- its picture -----------------------------------------------------------------------

    fn canvas(&self, colours: &Colours) -> Canvas {
        let cols = SIDE + self.laid.cols;
        let mut canvas = Canvas::new(cols + SIDE, self.rows);
        let c = &mut canvas;
        for y in 0..self.rows {
            let at = self.top + usize::from(y);
            let Some(row) = self.laid.rows.get(at) else {
                break;
            };
            let behind = match row.ground {
                Ground::Code => Some(colours.block),
                Ground::Title => Some(colours.title),
                Ground::Heads | Ground::None => None,
            };
            if let Some(behind) = behind {
                c.band(SIDE + row.left - 1..cols + 1, y, behind);
            }
            for (_, x, ink) in &self.laid.bars[row.bars as usize] {
                c.put(SIDE + x, y, cols, "\u{258e}", colours.ink(*ink), 0);
            }
            for piece in self.laid.pieces(row) {
                self.draw_piece(c, y, row, piece, colours);
            }
            if let Some(cells) = self.picked_in(at)
                && !row.deco
            {
                let (behind, text) = colours.picked;
                let seen = self.seen(row);
                let end = seen
                    .last()
                    .map_or(row.left, |seen| seen.x.saturating_add(seen.cells));
                let whole = cells.end == u16::MAX;
                // (Of an empty row, a cell to say that it is selected.)
                let end = end.max(row.left + u16::from(whole)).min(cells.end);
                let start = cells.start.max(row.left);
                let across = SIDE.saturating_add(start)..SIDE.saturating_add(end);
                c.band(across.clone(), y, behind);
                if let Some(text) = text {
                    c.ink(across, y, text);
                }
            }
        }
        if self.is_blank() {
            let ink = colours.ink(Ink::Html);
            c.put(SIDE, 0, cols, "there is nothing in it", ink, 0);
        }
        for (y, cells, current) in self.found_in_sight() {
            let behind = match current {
                true => search::CURRENT_BG,
                false => search::MATCH_BG,
            };
            let cells = SIDE.saturating_add(cells.start)..SIDE.saturating_add(cells.end);
            c.band(cells.clone(), y, behind);
            c.ink(cells, y, search::MATCH_FG);
        }
        canvas
    }

    fn is_blank(&self) -> bool {
        self.doc.is_empty()
    }

    fn draw_piece(&self, c: &mut Canvas, y: u16, row: &Row, piece: &Piece, colours: &Colours) {
        // (After spaces without end there may be more that is not seen.)
        let (x, end) = (SIDE.saturating_add(piece.x), SIDE + self.laid.cols);
        if x >= end {
            return;
        }
        let mut face = piece.face & !(DECO | FILL);
        if row.ground == Ground::Heads {
            face |= BOLD;
        }
        if matches!(piece.ink, Ink::Head1 | Ink::Head2 | Ink::Head3 | Ink::Head4) {
            face |= BOLD;
        }
        if piece.face & FILL != 0 {
            let sign = char::from_u32(piece.from).unwrap_or(' ');
            let many = piece.to.min(u32::from(end)) as usize;
            let text: String = std::iter::repeat_n(sign, many).collect();
            c.put(x, y, end, &text, colours.ink(piece.ink), 0);
            return;
        }
        let fg = match piece.ink {
            Ink::Text if face & BOLD != 0 => colours.strong,
            Ink::Link if self.pointed == Some(piece.link) => colours.strong,
            ink => colours.ink(ink),
        };
        let text = self.shown(piece);
        let control = |c: char| c.is_ascii_control();
        let to = match text.contains(control) {
            true => {
                let seen = |c| crate::changes::shown_control(c).unwrap_or(c);
                let text: String = text.chars().map(seen).collect();
                c.put(x, y, end, &text, fg, face)
            }
            false => c.put(x, y, end, text, fg, face),
        };
        match piece.ink {
            Ink::Code => c.band(x..to, y, colours.code),
            Ink::Link => c.underline(x..to, y),
            _ => {}
        }
    }

    /// The rows in sight, to be drawn.
    pub fn frame(&self, colours: &Colours) -> Frame {
        Frame {
            bg: colours.page,
            ..self.canvas(colours).frame(None, None)
        }
    }

    /// What they say, a row at a time.
    pub fn lines(&self) -> Vec<String> {
        let colours = Colours::of(crate::theme::named(None));
        let canvas = self.canvas(&colours);
        (0..self.rows).map(|y| canvas.text(y)).collect()
    }
}
