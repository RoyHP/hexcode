//! The settings' second page: what has been had, for fun. For now one
//! group, the Christmas gifts that have come out of presents (see
//! `santa::gift`), kept in the settings file (see `config::achievements`); other
//! groups would go under it, each with a heading and a count of its own.
//!
//! A page of its own rather than a part of the settings: the settings
//! already fill an ordinary window, and a grid of forty-odd places there
//! would shrink every switch to make room for it. It is reached by its tab
//! at the top of the panel, with a click or with the keys, as anything in
//! the panel is.
//!
//! Every gift has a place in the grid, in the order of `GIFTS`, which new
//! gifts are added to the end of. One not had yet is a question mark,
//! the same for all, saying nothing of what it is. The places themselves
//! are pictures, drawn over the panel's cells by the window (see
//! `Shelf`): the cells only hold their room, and answer the pointer.
//! Pointing at a place, or moving the focus to it, shows it larger below
//! the grid with what is known of it.

use super::*;
use crate::{
    config::achievements::{self, Achievements},
    santa::gift::{GIFTS, TALLEST, WIDEST},
};

/// Which page of the panel is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Settings,
    Achievements,
}

/// Where the grid starts, and how many cells a place takes and how many
/// are left between places, across and down.
const LEFT: u16 = 4;
const PLACE: (u16, u16) = (5, 2);
const BETWEEN: (u16, u16) = (1, 1);
/// How many places there are on a row of the grid.
pub const ACROSS: usize = ((COLS - 2 - LEFT + BETWEEN.0) / (PLACE.0 + BETWEEN.0)) as usize;
/// The row the grid starts on, and the room the gift pointed at is shown
/// larger in, under the grid.
const GRID_TOP: u16 = 5;
const LARGE: (u16, u16) = (16, 8);

/// A stretch of the panel's cells: its first column and row, and how
/// many of each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    pub col: u16,
    pub row: u16,
    pub cols: u16,
    pub rows: u16,
}

/// What the window draws over the page: the grid, with which places are
/// had, which has the focus and which the pointer; and the one shown
/// larger, if one is (a gift, or a question mark for one not had).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shelf {
    pub grid: Spot,
    pub had: Vec<bool>,
    pub focus: Option<usize>,
    pub hover: Option<usize>,
    pub large: Option<(Spot, Option<usize>)>,
}

fn rows_of_places() -> u16 {
    GIFTS.len().div_ceil(ACROSS) as u16
}

/// Where a gift's place is.
fn place(index: usize) -> Spot {
    Spot {
        col: LEFT + (index % ACROSS) as u16 * (PLACE.0 + BETWEEN.0),
        row: GRID_TOP + (index / ACROSS) as u16 * (PLACE.1 + BETWEEN.1),
        cols: PLACE.0,
        rows: PLACE.1,
    }
}

fn grid() -> Spot {
    let across = ACROSS.min(GIFTS.len()) as u16;
    Spot {
        col: LEFT,
        row: GRID_TOP,
        cols: across * (PLACE.0 + BETWEEN.0) - BETWEEN.0,
        rows: rows_of_places() * (PLACE.1 + BETWEEN.1) - BETWEEN.1,
    }
}

fn large() -> Spot {
    Spot {
        col: LEFT,
        row: GRID_TOP + grid().rows + 2,
        cols: LARGE.0,
        rows: LARGE.1,
    }
}

/// A gift's name as a heading: "Jigsaw puzzle".
fn titled(name: &str) -> String {
    let mut letters = name.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

impl Settings {
    /// Whether a gift has been had, as the file says.
    fn had(&self, index: usize) -> bool {
        GIFTS
            .get(index)
            .is_some_and(|gift| self.config.achievements.has(u64::from(gift.number)))
    }

    /// How many of the gifts there are have been had.
    fn had_count(&self) -> usize {
        (0..GIFTS.len()).filter(|index| self.had(*index)).count()
    }

    /// The gift shown larger: the one pointed at, or failing that the one
    /// with the focus; but the one with the focus first when the keys have
    /// moved it since the pointer last moved.
    fn shown_large(&self) -> Option<usize> {
        let gift = |item: Option<Item>| match item {
            Some(Item::Gift(index)) => Some(index),
            _ => None,
        };
        let (pointed, focused) = (gift(self.hover), gift(Some(self.focus)));
        if self.keyed {
            focused.or(pointed)
        } else {
            pointed.or(focused)
        }
    }

    /// Turn to a page. The focus goes to the tab of the page left, so the
    /// same key turns back.
    pub(super) fn turn_to(&mut self, page: Page) {
        self.page = page;
        self.hover = None;
        self.focus = match page {
            Page::Settings => Item::Page(Page::Achievements),
            Page::Achievements => Item::Page(Page::Settings),
        };
    }

    /// What has been had, as the file says now.
    pub fn achieved(&mut self, had: Achievements) {
        self.config.achievements = had;
    }

    /// Open at the gifts (for a test): the page, with nothing pointed at.
    pub fn show_gifts(&mut self) {
        self.turn_to(Page::Achievements);
    }

    /// The tabs, on the panel's first line; returns the column after them.
    pub(super) fn tabs(&self, c: &mut Canvas) -> u16 {
        let open = self.form.is_none();
        let mut x = 2;
        for (page, name) in [
            (Page::Settings, " Settings "),
            (Page::Achievements, " Achievements "),
        ] {
            let here = page == self.page;
            let start = x;
            x = c.put(x + 1, name.trim_end(), if here { FG } else { DIM }, {
                if here { cell_flags::BOLD } else { 0 }
            }) + 1;
            if open && !here {
                let item = Item::Page(page);
                if let Some(bg) = self.face(item) {
                    c.band(start, x, bg);
                }
                c.hit(start..x, item);
            }
        }
        x
    }

    /// Every stop on this page, in the order Tab takes.
    pub(super) fn gift_order(&self) -> Vec<Item> {
        std::iter::once(Item::Page(Page::Settings))
            .chain((0..GIFTS.len()).map(Item::Gift))
            .collect()
    }

    /// Up or down: from row to row of the grid, the tab above it all.
    pub(super) fn step_gifts(&mut self, down: bool) {
        let last = GIFTS.len() - 1;
        self.focus = match (self.focus, down) {
            (Item::Gift(index), true) if index + ACROSS <= last => Item::Gift(index + ACROSS),
            // (From a row above the last, short one, to its end.)
            (Item::Gift(index), true) if index / ACROSS < last / ACROSS => Item::Gift(last),
            (Item::Gift(index), false) if index >= ACROSS => Item::Gift(index - ACROSS),
            (Item::Gift(_), _) => Item::Page(Page::Settings),
            (_, true) => Item::Gift(0),
            (_, false) => Item::Gift(last - last % ACROSS),
        };
    }

    /// Along a row of the grid.
    pub(super) fn beside(&self, index: usize, right: bool) -> Item {
        Item::Gift(if right {
            (index + 1).min(GIFTS.len() - 1)
        } else {
            index.saturating_sub(1)
        })
    }

    /// The page with the gifts: under the tabs a heading for them with a
    /// count, the grid, and the one pointed at shown larger. It is as long
    /// as it needs to be.
    pub(super) fn achievements(&self) -> Canvas {
        let mut c = Canvas {
            rows: Vec::new(),
            hits: Vec::new(),
            pads: Vec::new(),
        };
        let right = COLS - 2;
        c.row();
        c.row();
        let end = self.tabs(&mut c);
        c.put(
            end + 2,
            &shorten(
                &format!("kept in {}", self.file),
                usize::from(right - end - 2),
            ),
            DIM,
            cell_flags::ITALIC,
        );
        c.row();
        c.row();
        let end = c.put(3, "Christmas gifts", DIM, 0);
        let end = c.put(
            end + 2,
            &format!("{} of {}", self.had_count(), GIFTS.len()),
            FG,
            cell_flags::BOLD,
        );
        c.put(
            end + 2,
            "what has come out of the presents the sleigh leaves",
            DIM,
            cell_flags::ITALIC,
        );
        c.row();
        // The grid's room, and its places to point at.
        let grid = grid();
        while c.rows.len() < usize::from(grid.row + grid.rows) {
            c.row();
        }
        for index in 0..GIFTS.len() {
            let spot = place(index);
            for row in spot.row..spot.row + spot.rows {
                c.hits.push(Hit {
                    row,
                    cols: spot.col..spot.col + spot.cols,
                    item: Item::Gift(index),
                });
            }
        }
        c.row();
        // The one pointed at, larger, with what is known of it beside it.
        let large = large();
        let mut lines: Vec<(u16, String, [u8; 3], u8)> = Vec::new();
        match self.shown_large() {
            Some(index) if self.had(index) => {
                let gift = &GIFTS[index];
                lines.push((2, titled(gift.name), FG, cell_flags::BOLD));
                if let Some(had) = self.config.achievements.get(u64::from(gift.number)) {
                    let first = format!("first opened {}", achievements::day(had.first));
                    lines.push((4, first, DIM, 0));
                    let times = match had.count {
                        1 => "opened once".to_owned(),
                        2 => "opened twice".to_owned(),
                        count => format!("opened {count} times"),
                    };
                    lines.push((5, times, DIM, 0));
                }
            }
            Some(_) => {
                lines.push((2, "?".to_owned(), FG, cell_flags::BOLD));
                lines.push((4, "not opened yet".to_owned(), DIM, 0));
            }
            None => lines.push((
                2,
                "point at one to see it larger".to_owned(),
                DIM,
                cell_flags::ITALIC,
            )),
        }
        let at = large.col + large.cols + 3;
        while c.rows.len() < usize::from(large.row) {
            c.row();
        }
        for row in 0..large.rows {
            c.row();
            for (_, text, fg, flags) in lines.iter().filter(|line| line.0 == row) {
                c.put(at, &shorten(text, usize::from(right - at)), *fg, *flags);
            }
        }
        c.row();
        c.row();
        c.put(3, "↑↓←→ move · tab next · esc close", DIM, 0);
        c.row();
        c
    }

    /// What the window draws over the page, while it is shown.
    pub fn shelf(&self) -> Option<Shelf> {
        if self.page != Page::Achievements {
            return None;
        }
        let gift = |item: Option<Item>| match item {
            Some(Item::Gift(index)) => Some(index),
            _ => None,
        };
        Some(Shelf {
            grid: grid(),
            had: (0..GIFTS.len()).map(|index| self.had(index)).collect(),
            focus: gift(Some(self.focus)),
            hover: gift(self.hover),
            large: self
                .shown_large()
                .map(|index| (large(), self.had(index).then_some(index))),
        })
    }

    /// The middle of a gift's place, in the panel's cells (for a test, to
    /// point at it): while the page is shown.
    pub fn place_of(&self, index: usize) -> Option<(u16, u16)> {
        (self.page == Page::Achievements && index < GIFTS.len()).then(|| {
            let spot = place(index);
            (spot.col + spot.cols / 2, spot.row)
        })
    }

    /// The gifts, for diagnostics: how many have been had and which (by
    /// id), and on the page, which place is pointed at and what it shows,
    /// giving away nothing of one not had.
    pub fn describe_gifts(&self) -> String {
        let mut line = describe(&self.config.achievements);
        if self.page == Page::Achievements {
            line.push_str("; page shown");
            if let Some(index) = self.shown_large() {
                let what = if self.had(index) {
                    GIFTS[index].name
                } else {
                    "not opened yet"
                };
                line.push_str(&format!(", showing place {} ({what})", index + 1));
            }
        }
        line
    }
}

/// The gifts had, as the file says, for diagnostics: how many of all
/// there are, and which by name, in their order; and how many other
/// things had this version has no name for.
pub fn describe(had: &Achievements) -> String {
    let names: Vec<&str> = GIFTS
        .iter()
        .filter(|gift| had.has(u64::from(gift.number)))
        .map(|gift| gift.name)
        .collect();
    let unknown = had
        .records()
        .iter()
        .filter(|record| {
            GIFTS
                .iter()
                .all(|gift| u64::from(gift.number) != record.number)
        })
        .count();
    let mut line = format!("gifts: {} of {}", names.len(), GIFTS.len());
    if !names.is_empty() {
        line.push_str(&format!(" opened: {}", names.join(", ")));
    }
    if unknown > 0 {
        line.push_str(&format!(" (and {unknown} this version does not know)"));
    }
    line
}

/// The colours of the places.
const PLACE_BG: [u8; 3] = [0x23, 0x27, 0x30];
const HAD_BG: [u8; 3] = [0x2b, 0x31, 0x3d];
const POINTED_BG: [u8; 3] = [0x36, 0x3d, 0x4b];
const MARK: [u8; 3] = [0x55, 0x5c, 0x6b];

/// A question mark, the same for every place not had.
const QUESTION: [&str; 7] = [
    ".###.", "#...#", "....#", "..##.", "..#..", ".....", "..#..",
];

/// A picture in RGBA, `wide` by `high`.
pub struct Picture {
    pub wide: u32,
    pub high: u32,
    pub rgba: Vec<u8>,
}

impl Picture {
    fn new(wide: u32, high: u32) -> Self {
        Self {
            wide,
            high,
            rgba: vec![0; (wide * high * 4) as usize],
        }
    }

    fn put(&mut self, x: i64, y: i64, [r, g, b]: [u8; 3]) {
        if (0..i64::from(self.wide)).contains(&x) && (0..i64::from(self.high)).contains(&y) {
            let at = ((y as u32 * self.wide + x as u32) * 4) as usize;
            self.rgba[at..at + 4].copy_from_slice(&[r, g, b, 0xff]);
        }
    }

    /// A box with round corners, `round` across, filled.
    fn rounded(&mut self, (x, y, w, h): (i64, i64, i64, i64), round: i64, fill: [u8; 3]) {
        for dy in 0..h {
            for dx in 0..w {
                // (How far into a corner's curve it is, each way: the
                // corners are cut off beyond `round` from its middle.)
                let cx = (round - dx).max(dx - (w - 1 - round)).max(0);
                let cy = (round - dy).max(dy - (h - 1 - round)).max(0);
                if cx * cx + cy * cy <= round * round {
                    self.put(x + dx, y + dy, fill);
                }
            }
        }
    }

    /// A box with round corners, filled, with an edge in `rim` so thick
    /// if given.
    fn tile(
        &mut self,
        (x, y, w, h): (i64, i64, i64, i64),
        fill: [u8; 3],
        rim: Option<([u8; 3], i64)>,
    ) {
        let round = (w.min(h) / 8).max(2);
        match rim {
            Some((rgb, thick)) => {
                self.rounded((x, y, w, h), round, rgb);
                let inner = (x + thick, y + thick, w - 2 * thick, h - 2 * thick);
                self.rounded(inner, (round - thick).max(1), fill);
            }
            None => self.rounded((x, y, w, h), round, fill),
        }
    }

    /// Rows of characters drawn `size` to a pixel, their middle at `mid`.
    /// Drawn at a size that is not a whole number, a pixel of this picture
    /// that takes in several of theirs has the mean of them.
    fn art(
        &mut self,
        rows: &[&str],
        colour: impl Fn(char) -> Option<[u8; 3]>,
        size: f64,
        mid: (i64, i64),
    ) {
        let art: Vec<Vec<Option<[u8; 3]>>> = rows
            .iter()
            .map(|row| row.chars().map(&colour).collect())
            .collect();
        let long = |pixels: usize| (pixels as f64 * size).round() as i64;
        let (wide, high) = (long(art.first().map_or(0, Vec::len)), long(art.len()));
        let (left, top) = (mid.0 - wide / 2, mid.1 - high / 2);
        // (Which of theirs one of these takes in, and how much of each.)
        let taken = |at: i64| {
            let (from, to) = (at as f64 / size, (at + 1) as f64 / size);
            (from as usize..to.ceil() as usize)
                .map(move |own| (own, to.min(own as f64 + 1.0) - from.max(own as f64)))
                .filter(|(_, share)| *share > 1e-6)
        };
        for (x, y) in (0..high).flat_map(|y| (0..wide).map(move |x| (x, y))) {
            let (mut sum, mut all) = ([0.0; 3], 0.0);
            for (row, down) in taken(y) {
                for (column, across) in taken(x) {
                    let own = art.get(row).and_then(|row| row.get(column));
                    if let Some(Some(rgb)) = own {
                        let share = down * across * size * size;
                        all += share;
                        for (sum, part) in sum.iter_mut().zip(rgb) {
                            *sum += f64::from(*part) * share;
                        }
                    }
                }
            }
            if all > 0.0 {
                self.blend(left + x, top + y, sum, all);
            }
        }
    }

    /// Lay a colour over a pixel: so much of it (`all`, up to 1), its parts
    /// times that already.
    fn blend(&mut self, x: i64, y: i64, sum: [f64; 3], all: f64) {
        if !((0..i64::from(self.wide)).contains(&x) && (0..i64::from(self.high)).contains(&y)) {
            return;
        }
        let at = ((y as u32 * self.wide + x as u32) * 4) as usize;
        let behind: [u8; 3] = self.rgba[at..at + 3].try_into().unwrap_or_default();
        let over = |part: usize| (sum[part] + f64::from(behind[part]) * (1.0 - all)).round() as u8;
        self.put(x, y, [over(0), over(1), over(2)]);
    }
}

/// How large the pixels of a picture so many across and down are drawn to
/// fill a room at most: a whole number, so that they are crisp, unless that
/// would leave it much smaller than there is room for (which it is with
/// small letters), and then what fits. The outermost pixels, so many on
/// each side (`edge`), may be out of the room.
fn fitted((wide, high): (usize, usize), edge: usize, room: (i64, i64)) -> f64 {
    let fits = |edge: usize| {
        let across = |long: i64, of: usize| long as f64 / of.saturating_sub(2 * edge).max(1) as f64;
        across(room.0, wide).min(across(room.1, high))
    };
    let whole = fits(edge).floor();
    if whole >= fits(edge) * 0.62 {
        whole
    } else {
        fits(0)
    }
}

/// A place's picture, its middle at `mid`: the gift, or for one not had a
/// question mark half as high as the room. All the gifts are drawn with
/// pixels of one size, the largest at which any of them would fit but for
/// its dark outline.
fn in_place(picture: &mut Picture, gift: Option<usize>, room: (i64, i64), mid: (i64, i64)) {
    match gift.and_then(|index| GIFTS.get(index)) {
        Some(gift) => {
            let size = fitted((WIDEST, TALLEST), 1, room);
            picture.art(gift.rows, crate::santa::gift::colour, size, mid);
        }
        None => {
            let half = (room.0 / 2, room.1 / 2);
            let size = fitted((QUESTION[0].len(), QUESTION.len()), 0, half);
            picture.art(&QUESTION, question, size, mid);
        }
    }
}

fn question(key: char) -> Option<[u8; 3]> {
    (key == '#').then_some(MARK)
}

/// The grid of places, as the shelf has it, for cells `cell` pixels large
/// (across and down): a box for each place, the gift in it if it has been
/// had and a question mark if not, lighter where the pointer is and
/// edged in green where the focus is.
pub fn grid_picture(shelf: &Shelf, cell: (u32, u32)) -> Picture {
    let (cw, ch) = (i64::from(cell.0), i64::from(cell.1));
    let grid = shelf.grid;
    let mut picture = Picture::new(u32::from(grid.cols) * cell.0, u32::from(grid.rows) * cell.1);
    let thick = (cw / 8).max(1);
    for (index, had) in shelf.had.iter().enumerate() {
        let spot = place(index);
        let (x, y) = (
            i64::from(spot.col - grid.col) * cw,
            i64::from(spot.row - grid.row) * ch,
        );
        let (w, h) = (i64::from(spot.cols) * cw, i64::from(spot.rows) * ch);
        let fill = if shelf.hover == Some(index) {
            POINTED_BG
        } else if *had {
            HAD_BG
        } else {
            PLACE_BG
        };
        let rim = (shelf.focus == Some(index)).then_some((ACCENT, thick));
        picture.tile((x, y, w, h), fill, rim);
        let mid = (x + w / 2, y + h / 2);
        in_place(&mut picture, had.then_some(index), (w, h), mid);
    }
    picture
}

/// The gift shown larger (`None` for one not had), in a box `spot` large
/// in cells `cell` pixels large.
pub fn large_picture(spot: Spot, gift: Option<usize>, cell: (u32, u32)) -> Picture {
    let (w, h) = (
        i64::from(spot.cols) * i64::from(cell.0),
        i64::from(spot.rows) * i64::from(cell.1),
    );
    let mut picture = Picture::new(w as u32, h as u32);
    let thick = (i64::from(cell.0) / 8).max(1);
    picture.tile((0, 0, w, h), HAD_BG, Some((EDGE, thick)));
    let mid = (w / 2, h / 2);
    // (With room about it in the box.)
    in_place(&mut picture, gift, (w * 3 / 4, h * 3 / 4), mid);
    picture
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn with(ids: &[&str]) -> Settings {
        let mut config = Config::default();
        for id in ids {
            let index = crate::santa::gift::named(id).unwrap();
            config
                .achievements
                .had(u64::from(GIFTS[index].number), 1_764_950_400);
        }
        Settings::new(config, "~/.config/hexcode/config.json".into())
    }

    fn press(key: Key) -> KeyInput {
        KeyInput {
            key,
            mods: Mods::empty(),
            action: KeyAction::Press,
            text: None,
            unshifted: None,
            consumed_mods: Mods::empty(),
        }
    }

    fn enter(s: &mut Settings) -> Action {
        s.key(&press(Key::Enter))
    }

    /// The page's text, a line to a row.
    fn text_of(s: &mut Settings) -> String {
        s.frame()
            .changed
            .iter()
            .map(|(_, cells)| {
                let mut line = String::new();
                for cell in cells {
                    while line.chars().count() < usize::from(cell.x) {
                        line.push(' ');
                    }
                    if let CellText::Char(ch) = cell.text {
                        line.push(ch);
                    }
                }
                line
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn the_gifts_have_a_page_of_their_own_with_a_place_for_each_in_a_fixed_order() {
        let mut s = with(&["kite", "bone"]);
        // One a later version has, which this one has no name for.
        s.config.achievements.had(200, 0);
        assert!(s.shelf().is_none());
        let settings = text_of(&mut s);
        assert!(settings.contains("Settings") && settings.contains("Achievements"));
        assert!(!settings.contains("Christmas gifts"));
        // The tab is the first stop; Enter turns to the page.
        assert_eq!(s.order()[0], Item::Page(Page::Achievements));
        s.focus = Item::Page(Page::Achievements);
        assert_eq!(enter(&mut s), Action::None);
        let page = text_of(&mut s);
        assert!(page.contains("Christmas gifts"), "{page}");
        assert!(page.contains(&format!("2 of {}", GIFTS.len())), "{page}");
        let shelf = s.shelf().unwrap();
        assert_eq!(shelf.had.len(), GIFTS.len());
        let had: Vec<usize> = (0..GIFTS.len()).filter(|i| shelf.had[*i]).collect();
        let expected: Vec<usize> = ["kite", "bone"]
            .iter()
            .map(|name| crate::santa::gift::named(name).unwrap())
            .collect();
        assert_eq!(had, expected);
        // Each place is where the gift's place in the list says, and a
        // click there is on it.
        for index in [0, ACROSS - 1, ACROSS, GIFTS.len() - 1] {
            let (col, row) = s.place_of(index).unwrap();
            assert_eq!(s.item_at(col, row), Some(Item::Gift(index)));
            assert_eq!(place(index).col, LEFT + (index % ACROSS) as u16 * 6);
        }
        assert!(s.describe_gifts().starts_with("gifts: 2 of"));
        // The tab back is a stop, and turns back.
        assert_eq!(s.focus, Item::Page(Page::Settings));
        assert_eq!(enter(&mut s), Action::None);
        assert!(s.shelf().is_none());
    }

    #[test]
    fn a_gift_fills_its_place_and_is_wholly_in_it_whatever_the_letters_size() {
        // (A place is five cells by two. Cells from those of small letters
        // on a plain display to those of large ones on a fine one.)
        for cell in [
            (6, 11),
            (7, 13),
            (8, 15),
            (12, 24),
            (13, 26),
            (16, 30),
            (17, 32),
            (24, 46),
        ] {
            let room = (5 * cell.0, 2 * cell.1);
            let size = fitted((WIDEST, TALLEST), 1, room);
            let (wide, high) = (WIDEST as f64 * size, TALLEST as f64 * size);
            // Nothing of it but its outline is out of the place, and it is
            // more than half as large as the place would hold.
            let edge = 2.0 * size + 1e-6;
            assert!(wide <= room.0 as f64 + edge && high <= room.1 as f64 + edge);
            assert!(
                wide >= room.0 as f64 * 0.55 || high >= room.1 as f64 * 0.55,
                "{cell:?}"
            );
            for gift in 0..GIFTS.len() {
                let mut picture = Picture::new(room.0 as u32 + 40, room.1 as u32 + 40);
                let mid = (room.0 / 2 + 20, room.1 / 2 + 20);
                in_place(&mut picture, Some(gift), room, mid);
                let mut any = false;
                for (at, px) in picture.rgba.as_chunks::<4>().0.iter().enumerate() {
                    if px[3] != 0 {
                        any = true;
                        let (x, y) = (at as i64 % (room.0 + 40), at as i64 / (room.0 + 40));
                        let over = 21.0 - size - 1.0;
                        assert!(x as f64 >= over && y as f64 >= over);
                        assert!((room.0 + 40 - x) as f64 >= over);
                        assert!((room.1 + 40 - y) as f64 >= over);
                    }
                }
                assert!(any);
            }
        }
        // At the usual size its pixels are whole, two and one to a point.
        assert_eq!(fitted((WIDEST, TALLEST), 1, (80, 60)), 2.0);
        assert_eq!(fitted((WIDEST, TALLEST), 1, (40, 30)), 1.0);
        // Drawn so, it is its picture to the pixel.
        for gift in GIFTS {
            let (wide, high) = gift.size();
            let mut picture = Picture::new(wide as u32, high as u32);
            let mid = (wide as i64 / 2, high as i64 / 2);
            picture.art(gift.rows, crate::santa::gift::colour, 1.0, mid);
            assert!(picture.rgba == gift.picture(), "{}", gift.name);
        }
    }

    #[test]
    fn a_question_mark_gives_nothing_away() {
        let mut s = with(&["kite"]);
        s.show_gifts();
        let _ = s.frame();
        let bicycle = 0;
        let (col, row) = s.place_of(bicycle).unwrap();
        assert!(s.hover(Some((col, row))));
        let page = text_of(&mut s);
        assert!(page.contains("not opened yet"), "{page}");
        let said = s.describe_gifts();
        assert!(said.contains("showing place 1 (not opened yet)"), "{said}");
        for gift in GIFTS {
            let name = gift.name.to_lowercase();
            assert!(!page.to_lowercase().contains(&name), "{}", gift.name);
            if gift.name != "kite" {
                assert!(!said.contains(gift.name), "{said}");
            }
        }
        assert_eq!(s.shelf().unwrap().large.map(|(_, gift)| gift), Some(None));
        // Every place not had is drawn alike.
        let shelf = s.shelf().unwrap();
        let cell = (16, 34);
        let picture = grid_picture(&shelf, cell);
        let at = |index: usize| {
            let spot = place(index);
            let (x0, y0) = (
                u32::from(spot.col - LEFT) * cell.0,
                u32::from(spot.row - GRID_TOP) * cell.1,
            );
            let mut pixels = Vec::new();
            for y in y0..y0 + u32::from(spot.rows) * cell.1 {
                for x in x0..x0 + u32::from(spot.cols) * cell.0 {
                    let i = ((y * picture.wide + x) * 4) as usize;
                    pixels.extend_from_slice(&picture.rgba[i..i + 4]);
                }
            }
            pixels
        };
        let kite = crate::santa::gift::named("kite").unwrap();
        let first_not_had = (1..GIFTS.len()).find(|i| *i != kite).unwrap();
        for index in (1..GIFTS.len()).filter(|i| *i != kite) {
            assert_eq!(at(index), at(first_not_had), "{index}");
        }
        assert_ne!(at(kite), at(first_not_had));
        // Pointing at one had shows it, with its day and how often.
        let (col, row) = s.place_of(kite).unwrap();
        s.hover(Some((col, row)));
        let page = text_of(&mut s);
        assert!(page.contains("Kite"), "{page}");
        assert!(!page.contains("not opened yet"), "{page}");
        assert!(page.contains("first opened"), "{page}");
        assert!(page.contains("opened once"), "{page}");
    }

    #[test]
    fn the_keys_move_about_the_grid_as_about_the_rest() {
        let mut s = with(&[]);
        s.show_gifts();
        let key = |s: &mut Settings, key: Key| s.key(&press(key));
        key(&mut s, Key::ArrowDown);
        assert_eq!(s.focus, Item::Gift(0));
        key(&mut s, Key::ArrowRight);
        assert_eq!(s.focus, Item::Gift(1));
        key(&mut s, Key::ArrowDown);
        assert_eq!(s.focus, Item::Gift(1 + ACROSS));
        key(&mut s, Key::ArrowLeft);
        key(&mut s, Key::ArrowLeft);
        assert_eq!(s.focus, Item::Gift(ACROSS - 1));
        key(&mut s, Key::ArrowDown);
        assert_eq!(s.focus, Item::Gift(2 * ACROSS - 1));
        key(&mut s, Key::ArrowUp);
        key(&mut s, Key::ArrowUp);
        assert_eq!(s.focus, Item::Page(Page::Settings));
        // Up from the tab is the last row's first place.
        key(&mut s, Key::ArrowUp);
        let last = GIFTS.len() - 1;
        assert_eq!(s.focus, Item::Gift(last - last % ACROSS));
        key(&mut s, Key::ArrowDown);
        assert_eq!(s.focus, Item::Page(Page::Settings));
        // Down from a place over the end of the last row: its last place.
        s.focus = Item::Gift(last - ACROSS + 2);
        key(&mut s, Key::ArrowDown);
        assert_eq!(s.focus, Item::Gift(last));
        // Tab goes through every place, and round.
        s.focus = Item::Page(Page::Settings);
        for _ in 0..=GIFTS.len() {
            key(&mut s, Key::Tab);
        }
        assert_eq!(s.focus, Item::Page(Page::Settings));
        // The focus on a place shows it larger.
        key(&mut s, Key::Tab);
        assert!(text_of(&mut s).contains("not opened yet"));
        assert_eq!(key(&mut s, Key::Escape), Action::Close);
    }

    #[test]
    fn the_keys_lead_what_is_shown_larger_until_the_pointer_moves_again() {
        let kite = crate::santa::gift::named("kite").unwrap();
        let bone = crate::santa::gift::named("bone").unwrap();
        let mut s = with(&["kite", "bone"]);
        s.show_gifts();
        let _ = s.frame();
        let key = |s: &mut Settings, key: Key| s.key(&press(key));
        // The pointer rests on the kite.
        let (col, row) = s.place_of(kite).unwrap();
        s.hover(Some((col, row)));
        assert!(text_of(&mut s).contains("Kite"));
        // The keys move the focus to the bone: it is the one shown.
        s.focus = Item::Gift(bone - 1);
        key(&mut s, Key::ArrowRight);
        assert_eq!(s.focus, Item::Gift(bone));
        let page = text_of(&mut s);
        assert!(page.contains("Bone") && !page.contains("Kite"), "{page}");
        assert!(s.describe_gifts().contains("(bone)"));
        // A key that moves nothing changes nothing; the pointer moving
        // again, even within the same place, shows what it is on.
        key(&mut s, Key::Space);
        assert!(text_of(&mut s).contains("Bone"));
        assert!(s.hover(Some((col, row))));
        let page = text_of(&mut s);
        assert!(page.contains("Kite") && !page.contains("Bone"), "{page}");
    }
}
