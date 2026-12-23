//! Cells to draw a panel on, in any order, and the colours of this one.

use std::ops::Range;

use super::page::{Glyph, glyphs};
use crate::session::{
    Cell, CellText, Composing, Cursor, Frame, UnderlineStyle, cell_flags, char_cells,
};

pub type Rgb = [u8; 3];

/// The colours the app's panels have (each panel has them by itself: see
/// `picker`), and those that only this one needs.
pub const BG: Rgb = [0x1b, 0x1e, 0x25];
pub const FG: Rgb = [0xe6, 0xe8, 0xec];
pub const SOFT: Rgb = [0xb4, 0xba, 0xc6];
pub const DIM: Rgb = [0x7f, 0x87, 0x96];
/// Dimmer than what is to be read: numbers of lines, what git ignores.
pub const FAINT: Rgb = [0x5e, 0x65, 0x74];
pub const ACCENT: Rgb = [0x4c, 0xe0, 0x82];
pub const WARN: Rgb = [0xff, 0x7a, 0x5c];
pub const AMBER: Rgb = [0xf0, 0xa8, 0x4a];
pub const VIOLET: Rgb = [0xc0, 0x9b, 0xf5];
pub const TEAL: Rgb = [0x5f, 0xc9, 0xc4];
pub const FOCUS_BG: Rgb = [0x33, 0x3a, 0x48];
pub const HOVER_BG: Rgb = [0x27, 0x2c, 0x37];
pub const FIELD_BG: Rgb = [0x12, 0x14, 0x19];
pub const CHIP_BG: Rgb = [0x7a, 0xb0, 0xff];
pub const CHIP_FG: Rgb = [0x0c, 0x10, 0x18];
/// Behind a file's text, behind the line that names it, and behind a fold.
pub const PAGE_BG: Rgb = [0x14, 0x16, 0x1c];
pub const NAME_BG: Rgb = [0x23, 0x27, 0x31];
pub const FOLD_BG: Rgb = [0x1a, 0x1d, 0x25];
/// What was put in and what was taken out: a count of it, a line of it, a
/// word of it, and the number of such a line.
pub const ADDED: Rgb = [0x62, 0xc4, 0x8a];
pub const GONE: Rgb = [0xe0, 0x7d, 0x6c];
pub const ADDED_BG: Rgb = [0x17, 0x2b, 0x24];
pub const ADDED_WORD: Rgb = [0x22, 0x5a, 0x3e];
pub const ADDED_NEAR: Rgb = [0x5d, 0x86, 0x70];
pub const GONE_BG: Rgb = [0x32, 0x1e, 0x22];
pub const GONE_WORD: Rgb = [0x71, 0x30, 0x33];
pub const GONE_NEAR: Rgb = [0x93, 0x66, 0x66];
pub const PICKED_BG: Rgb = [0x2b, 0x40, 0x66];
pub const THUMB: Rgb = [0x4a, 0x52, 0x63];
/// The text of a file, and what is set apart in it.
pub const TEXT: Rgb = [0xd6, 0xd9, 0xe0];
pub const WORD: Rgb = [0xa9, 0xb9, 0xe0];
pub const QUOTED: Rgb = [0xd2, 0xc1, 0x9c];
pub const NUMBER: Rgb = [0xc5, 0xb8, 0xd8];

#[derive(Clone, Debug)]
struct Px {
    text: CellText,
    fg: Rgb,
    bg: Option<Rgb>,
    flags: u8,
    under: bool,
}

pub struct Canvas {
    cols: u16,
    rows: u16,
    px: Vec<Px>,
}

/// How many cells some text takes. (A letter and the accents that have no
/// letter of their own with it are one glyph.)
pub fn width(text: &str) -> u16 {
    if text.is_ascii() {
        return text.len().min(usize::from(u16::MAX)) as u16;
    }
    let glyphs = glyphs(text);
    let cells = glyphs.iter().map(|(_, glyph)| usize::from(glyph.cells()));
    cells.sum::<usize>().min(usize::from(u16::MAX)) as u16
}

/// The start of it, with an ellipsis if there is more.
pub fn cut(text: &str, room: u16) -> String {
    if width(text) <= room {
        return text.to_owned();
    }
    let mut kept = String::new();
    let mut used = 1;
    for (place, glyph) in glyphs(text) {
        used += glyph.cells();
        if used > room {
            break;
        }
        kept.push_str(&text[place]);
    }
    if room > 0 {
        kept.push('…');
    }
    kept
}

/// The end of it, which of a path says more than its start.
pub fn cut_front(text: &str, room: u16) -> String {
    if width(text) <= room {
        return text.to_owned();
    }
    let mut from = text.len();
    let mut used = 1;
    for (place, glyph) in glyphs(text).into_iter().rev() {
        used += glyph.cells();
        if used > room {
            break;
        }
        from = place.start;
    }
    if room == 0 {
        return String::new();
    }
    format!("…{}", &text[from..])
}

impl Canvas {
    pub fn new(cols: u16, rows: u16) -> Self {
        let blank = Px {
            text: CellText::None,
            fg: FG,
            bg: None,
            flags: 0,
            under: false,
        };
        Self {
            cols,
            rows,
            px: vec![blank; usize::from(cols) * usize::from(rows)],
        }
    }

    pub fn cols(&self) -> u16 {
        self.cols
    }

    fn at(&mut self, x: u16, y: u16) -> Option<&mut Px> {
        (x < self.cols && y < self.rows)
            .then(|| &mut self.px[usize::from(y) * usize::from(self.cols) + usize::from(x)])
    }

    /// Something in the cell at `x`, and the one after it if it takes two.
    fn set(&mut self, (x, y): (u16, u16), text: CellText, cells: u16, fg: Rgb, flags: u8) {
        for next in 1..cells {
            if let Some(px) = self.at(x + next, y) {
                (px.text, px.flags) = (CellText::None, 0);
            }
        }
        if let Some(px) = self.at(x, y) {
            let wide = if cells == 2 { cell_flags::WIDE } else { 0 };
            (px.text, px.fg, px.flags) = (text, fg, flags | wide);
        }
    }

    /// Text from `x`, kept short of `end`. Returns the column after it.
    pub fn put(&mut self, x: u16, y: u16, end: u16, text: &str, fg: Rgb, flags: u8) -> u16 {
        if !text.is_ascii() {
            return self.put_glyphs(x, y, end, text, fg, flags);
        }
        let end = end.min(self.cols);
        let mut at = x;
        for c in text.chars() {
            let cells = char_cells(c);
            if at + cells > end {
                break;
            }
            // (A space is struck through and underlined with the rest.)
            let glyph = match c {
                ' ' if flags & cell_flags::STRIKE == 0 => CellText::None,
                c => CellText::Char(c),
            };
            self.set((at, y), glyph, cells, fg, flags);
            at += cells;
        }
        at
    }

    /// The same, of text in which a glyph may be several characters.
    fn put_glyphs(&mut self, x: u16, y: u16, end: u16, text: &str, fg: Rgb, flags: u8) -> u16 {
        let end = end.min(self.cols);
        let mut at = x;
        for (_, glyph) in glyphs(text) {
            let cells = glyph.cells();
            if at + cells > end {
                break;
            }
            let text = match glyph {
                Glyph::Char(' ') if flags & cell_flags::STRIKE == 0 => CellText::None,
                Glyph::Char(c) => CellText::Char(c),
                Glyph::Cluster(text) => CellText::Cluster(text.as_str().into()),
                Glyph::Tab(_) => CellText::None,
                // (What would hide was made to be seen before it came here:
                // `shown`. This is what joins, with nothing before it.)
                Glyph::Hidden(said) => {
                    for c in said.chars() {
                        self.set((at, y), CellText::Char(c), char_cells(c), fg, flags);
                        at += char_cells(c);
                    }
                    continue;
                }
            };
            self.set((at, y), text, cells, fg, flags);
            at += cells;
        }
        at
    }

    /// A glyph of a line of a file. Returns the column after it.
    pub fn glyph(&mut self, x: u16, y: u16, end: u16, glyph: &Glyph, fg: Rgb) -> u16 {
        let cells = glyph.cells();
        if x + cells > end.min(self.cols) {
            return x + cells;
        }
        match glyph {
            Glyph::Char(' ') | Glyph::Tab(_) => {}
            Glyph::Char(c) => self.set((x, y), CellText::Char(*c), cells, fg, 0),
            Glyph::Cluster(text) => {
                self.set(
                    (x, y),
                    CellText::Cluster(text.as_str().into()),
                    cells,
                    fg,
                    0,
                );
            }
            Glyph::Hidden(text) => {
                self.put(x, y, end, text, WARN, 0);
            }
        }
        x + cells
    }

    /// Text that ends before `end`. Returns the column it begins at.
    pub fn put_right(&mut self, end: u16, y: u16, text: &str, fg: Rgb, flags: u8) -> u16 {
        let x = end.saturating_sub(width(text));
        self.put(x, y, end, text, fg, flags);
        x
    }

    pub fn band(&mut self, across: Range<u16>, y: u16, bg: Rgb) {
        for x in across.start..across.end.min(self.cols) {
            if let Some(px) = self.at(x, y) {
                px.bg = Some(bg);
            }
        }
    }

    /// Have what is there written in this colour.
    pub fn ink(&mut self, across: Range<u16>, y: u16, fg: Rgb) {
        for x in across.start..across.end.min(self.cols) {
            if let Some(px) = self.at(x, y) {
                px.fg = fg;
            }
        }
    }

    /// Draw a line under what is there, and under the room between.
    pub fn underline(&mut self, across: Range<u16>, y: u16) {
        for x in across.start..across.end.min(self.cols) {
            if let Some(px) = self.at(x, y) {
                px.under = true;
            }
        }
    }

    /// Text on a ground of its own.
    pub fn chip(&mut self, x: u16, y: u16, end: u16, text: &str, (fg, bg): (Rgb, Rgb)) -> u16 {
        let to = self.put(x, y, end, text, fg, cell_flags::BOLD);
        self.band(x..to, y, bg);
        to
    }

    /// What a row says, for a test and for `dump`.
    pub fn text(&self, y: u16) -> String {
        let from = usize::from(y) * usize::from(self.cols);
        let mut out = String::new();
        let mut skip = false;
        for px in self.px.iter().skip(from).take(usize::from(self.cols)) {
            if std::mem::take(&mut skip) {
                continue;
            }
            match &px.text {
                CellText::None => out.push(' '),
                CellText::Char(c) => out.push(*c),
                CellText::Cluster(text) => out.push_str(text),
            }
            skip = px.flags & cell_flags::WIDE != 0;
        }
        out.truncate(out.trim_end().len());
        out
    }

    pub fn frame(self, cursor: Option<Cursor>, composing: Option<Composing>) -> Frame {
        let cols = usize::from(self.cols).max(1);
        let mut px = self.px.into_iter();
        let changed = (0..self.rows)
            .map(|y| {
                let row = px.by_ref().take(cols).zip(0u16..);
                let cells = row
                    .filter(|(px, _)| px.text != CellText::None || px.bg.is_some() || px.under)
                    .map(|(px, x)| Cell {
                        x,
                        text: px.text,
                        fg: px.fg,
                        bg: px.bg,
                        flags: px.flags,
                        underline: match px.under {
                            true => UnderlineStyle::Single,
                            false => UnderlineStyle::None,
                        },
                        underline_color: px.fg,
                    })
                    .collect();
                (y, cells)
            })
            .collect();
        Frame {
            rows: self.rows,
            full: true,
            changed,
            bg: BG,
            cursor,
            composing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_cut_to_its_room_from_either_end() {
        assert_eq!(cut("totals.ts", 9), "totals.ts");
        assert_eq!(cut("totals.ts", 5), "tota…");
        assert_eq!(cut("工作区", 5), "工作…");
        assert_eq!(cut("工作区", 4), "工…");
        assert_eq!((cut("ab", 1), cut("ab", 0)), ("…".into(), String::new()));
        assert_eq!(cut_front("src/cart/totals.ts", 10), "…totals.ts");
        assert_eq!(cut_front("工作区", 4), "…区");
        assert_eq!(
            (cut_front("ab", 1), cut_front("ab", 0)),
            ("…".into(), String::new())
        );
    }

    #[test]
    fn a_letter_and_its_accents_are_in_one_cell() {
        // One that there is no letter of its own for.
        let name = "q\u{303}a.txt";
        assert_eq!(width(name), 6);
        assert_eq!(
            (cut(name, 3), cut_front("aq\u{303}", 1)),
            ("q\u{303}a…".into(), "…".into())
        );
        let mut c = Canvas::new(8, 1);
        assert_eq!(c.put(1, 0, 8, name, FG, 0), 7);
        assert_eq!(c.text(0), format!(" {name}"));
        // And what joins, with nothing before it to join, takes the room it
        // is said to.
        let mut c = Canvas::new(20, 1);
        assert_eq!(c.put(0, 0, 20, "\u{301}", FG, 0), width("\u{301}"));
    }

    #[test]
    fn nothing_is_drawn_past_an_edge() {
        let mut c = Canvas::new(6, 2);
        assert_eq!(c.put(4, 0, 100, "abc", FG, 0), 6);
        assert_eq!(c.put(5, 1, 100, "工", FG, 0), 5);
        c.put(0, 9, 100, "nowhere", FG, 0);
        c.band(3..50, 1, BG);
        c.band(Range { start: 5, end: 2 }, 1, BG);
        c.put_right(3, 1, "a long one", FG, 0);
        c.glyph(5, 1, 6, &Glyph::Hidden("‹202E›".into()), FG);
        assert_eq!((c.text(0), c.text(1)), ("    ab".into(), "a l".into()));
        // Half of a wide character written over leaves none of it.
        let mut c = Canvas::new(4, 1);
        c.put(0, 0, 4, "工", FG, 0);
        assert_eq!(c.text(0), "工");
        let frame = c.frame(None, None);
        assert_eq!(
            (frame.rows, frame.changed.len(), frame.changed[0].1.len()),
            (1, 1, 1)
        );
    }
}
