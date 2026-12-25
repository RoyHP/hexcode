//! The settings' second page: what has been had, for fun, kept in the
//! settings file (see `config::achievements`). It is in groups, one under the
//! other, each with a heading and a count of its own: the Christmas gifts that
//! have come out of presents (see `santa::gift`), the Christmas cookies
//! eaten (see `santa::cookie`), and Valentine's sweets (see
//! `valentine::sweets`). `GROUPS` is all there is of each: another
//! goes at the end of that. Valentine's is not shown until it has come once.
//!
//! Each begins again every year, with its season (see `achievements::year_of`):
//! its heading says of which year it is, this one's at first, and where there is
//! anything of another, the arrows beside that go there and back. The groups of
//! one season, the gifts and the cookies, turn together.
//!
//! A page of its own rather than a part of the settings: the settings
//! already fill an ordinary window, and a grid of forty-odd places there
//! would shrink every switch to make room for it. It is reached by its tab
//! at the top of the panel, with a click or with the keys, as anything in
//! the panel is.
//!
//! Everything has a place in its group's grid, in an order that new ones are
//! only added to the end of. One not had yet is a question mark,
//! the same for all, saying nothing of what it is. The places themselves
//! are pictures, drawn over the panel's cells by the window (see
//! `Shelf`): the cells only hold their room, and answer the pointer.
//! Pointing at a place, or moving the focus to it, shows it larger below
//! the grids with what is known of it. A thing is known here by its number
//! through all the groups, one after another, from naught.
//!
//! One group alone can be shown in small, by the same drawing (`Shelf::small`):
//! that is the card that comes up beside a gift had for the first time, on which
//! its place is filled in (see `workspace::collected`).

use super::*;
use crate::{
    config::achievements::{self, Achievements},
    santa::{
        cookie::{self, COOKIES},
        gift::{self, GIFTS},
    },
    valentine::{self, sweets::SWEETS},
};

/// One group of things that can be had.
pub struct Group {
    /// As which it is kept in the settings file.
    kept: achievements::Group,
    /// Its heading, and what is said after its count.
    title: &'static str,
    about: &'static str,
    /// What is done to have one, for what is said of each.
    done: &'static str,
    /// What `dump` calls it.
    told: &'static str,
    /// The things in it, in the order they are shown.
    count: usize,
    thing: fn(usize) -> Thing,
    /// The colours their pictures are in.
    colour: fn(char) -> Option<[u8; 3]>,
    /// How large the picture of any of them is at the most.
    largest: (usize, usize),
    /// Whether a card comes up on which one had for the first time is filled in
    /// (see `workspace::collected`).
    filled_in: bool,
}

/// One thing that can be had: its number in its group, its name, and its
/// picture, from Pixel and from the shepherd (they are the same but for the
/// pet's own valentine).
pub struct Thing {
    number: u16,
    pub name: [&'static str; 2],
    pub rows: [&'static [&'static str]; 2],
}

pub const GROUPS: &[Group] = &[
    Group {
        kept: achievements::Group::Gifts,
        title: "Christmas gifts",
        about: "what has come out of the presents the sleigh leaves",
        done: "opened",
        told: "gifts",
        count: GIFTS.len(),
        thing: |index| Thing {
            number: GIFTS[index].number,
            name: [GIFTS[index].name; 2],
            rows: [GIFTS[index].rows; 2],
        },
        colour: gift::colour,
        largest: (gift::WIDEST, gift::TALLEST),
        filled_in: true,
    },
    Group {
        kept: achievements::Group::Cookies,
        title: "Christmas cookies",
        about: "the sleigh lets one go now and then",
        done: "eaten",
        told: "cookies had",
        count: COOKIES.len(),
        thing: |index| Thing {
            number: COOKIES[index].number,
            name: [COOKIES[index].name; 2],
            rows: [COOKIES[index].rows; 2],
        },
        colour: gift::colour,
        largest: (cookie::WIDEST, cookie::TALLEST),
        filled_in: true,
    },
    Group {
        kept: achievements::Group::Valentines,
        title: "Valentine’s sweets",
        about: "Cupid and others leave them, 1 to 15 February",
        done: "opened",
        told: "valentines",
        count: SWEETS.len(),
        thing: |index| Thing {
            number: SWEETS[index].number,
            name: [false, true].map(|dog| SWEETS[index].called(dog)),
            rows: [false, true].map(|dog| SWEETS[index].rows(dog)),
        },
        colour: |key| valentine::colour(key as u8),
        largest: (gift::WIDEST, gift::TALLEST),
        filled_in: false,
    },
];

/// How many things there are in all, in so many of the groups.
fn things(groups: usize) -> usize {
    GROUPS[..groups].iter().map(|group| group.count).sum()
}

/// Which group a thing is in, and where in that.
fn grouped(index: usize) -> Option<(usize, usize)> {
    let mut left = index;
    for (at, group) in GROUPS.iter().enumerate() {
        if left < group.count {
            return Some((at, left));
        }
        left -= group.count;
    }
    None
}

/// The first thing of a group, among them all.
fn first_of(group: usize) -> usize {
    GROUPS[..group].iter().map(|group| group.count).sum()
}

fn thing(index: usize) -> Option<(&'static Group, Thing)> {
    let (group, within) = grouped(index)?;
    Some((&GROUPS[group], (GROUPS[group].thing)(within)))
}

/// A group, by what it is kept as in the settings file.
fn group_of(kept: achievements::Group) -> Option<usize> {
    GROUPS.iter().position(|group| group.kept == kept)
}

/// Whether one of a group had for the first time is filled in on a card, and
/// if so which of the group it is, by its number.
pub fn filled_in(kept: achievements::Group, number: u64) -> Option<usize> {
    GROUPS[group_of(kept)?].filled_in_at(number)
}

impl Group {
    fn filled_in_at(&self, number: u64) -> Option<usize> {
        let mut all = (0..self.count).filter(|_| self.filled_in);
        all.find(|index| u64::from((self.thing)(*index).number) == number)
    }
}

/// The picture of one of a group, in the gifts' colours, and what it is called.
pub fn pictured(kept: achievements::Group, within: usize) -> Option<Thing> {
    let group = &GROUPS[group_of(kept)?];
    (within < group.count).then(|| (group.thing)(within))
}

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
/// The row the first grid starts on, how far over a grid its heading is, and
/// how far under one grid the next begins; and the room the one pointed at is
/// shown larger in, under them all.
const GRID_TOP: u16 = 5;
const HEADED: u16 = 2;
const NEXT: u16 = 1 + HEADED;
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

/// What the window draws over the page: the grids, as one, with which places are
/// had, which has the focus and which the pointer; and the one shown
/// larger, if one is (a thing, or a question mark for one not had).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shelf {
    pub grid: Spot,
    /// The first thing whose place there is: with one group alone, the first
    /// of that.
    first: usize,
    pub had: Vec<bool>,
    /// The place being filled in, on a card (counted from `first`), and how far
    /// that is.
    pub lit: Option<(usize, Lit)>,
    pub focus: Option<usize>,
    pub hover: Option<usize>,
    pub large: Option<(Spot, Option<usize>)>,
    /// Whether the pet's own valentine is the shepherd's.
    pub dog: bool,
    /// The year it is of, of the first group there is on it.
    pub year: u64,
}

/// How far the filling in of a place on a card is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lit {
    /// It is still a question mark, and what is to be there on its way.
    Missing,
    /// That is just coming down on it.
    Empty,
    /// It is there.
    Filled,
}

impl Shelf {
    /// One group alone, with all in it that has been had in the year being filled
    /// at `now` but those `missing` (which of the group they are): the ones still
    /// on their way to it.
    pub fn small(
        kept: achievements::Group,
        had: &Achievements,
        now: u64,
        missing: &[usize],
        lit: Option<(usize, Lit)>,
    ) -> Option<Shelf> {
        let nth = group_of(kept)?;
        let group = &GROUPS[nth];
        let year = achievements::year_of(kept.season(), now);
        let has = |index: usize| {
            let number = u64::from((group.thing)(index).number);
            had.has_in(kept, year, number) && !missing.contains(&index)
        };
        Some(Shelf {
            grid: Spot {
                col: LEFT,
                row: top_of(nth),
                cols: ACROSS.min(group.count) as u16 * (PLACE.0 + BETWEEN.0) - BETWEEN.0,
                rows: rows_of(group),
            },
            first: first_of(nth),
            had: (0..group.count).map(has).collect(),
            lit,
            focus: None,
            hover: None,
            large: None,
            dog: had.by_the_shepherd(year).unwrap_or_default(),
            year,
        })
    }

    /// What its group is called, with the year, how many of it have been had, and
    /// how many there are.
    pub fn heading(&self) -> (String, usize, usize) {
        let had = self.had.iter().filter(|had| **had).count();
        let title = thing(self.first).map_or("", |(group, _)| group.title);
        (format!("{title} {}", self.year), had, self.had.len())
    }

    /// Where the place of one is in the picture of the grid (counted from
    /// `first`): its corner and how large it is, for cells of that size; and how
    /// large a pixel of what is in it is drawn there.
    pub fn place_in(&self, within: usize, cell: (u32, u32)) -> ((i64, i64, i64, i64), f64) {
        let spot = place(self.first + within);
        let (cw, ch) = (i64::from(cell.0), i64::from(cell.1));
        let (w, h) = (i64::from(spot.cols) * cw, i64::from(spot.rows) * ch);
        let at = (
            i64::from(spot.col - self.grid.col) * cw,
            i64::from(spot.row - self.grid.row) * ch,
        );
        let largest = thing(self.first).map_or((1, 1), |(group, _)| group.largest);
        ((at.0, at.1, w, h), fitted(largest, 1, (w, h)))
    }
}

/// How many rows of cells a group's grid takes, and the row it starts on.
fn rows_of(group: &Group) -> u16 {
    group.count.div_ceil(ACROSS) as u16 * (PLACE.1 + BETWEEN.1) - BETWEEN.1
}

fn top_of(group: usize) -> u16 {
    let over = GROUPS[..group].iter().map(|group| rows_of(group) + NEXT);
    GRID_TOP + over.sum::<u16>()
}

/// Where a thing's place is.
fn place(index: usize) -> Spot {
    let (group, within) = grouped(index).unwrap_or((0, index));
    Spot {
        col: LEFT + (within % ACROSS) as u16 * (PLACE.0 + BETWEEN.0),
        row: top_of(group) + (within / ACROSS) as u16 * (PLACE.1 + BETWEEN.1),
        cols: PLACE.0,
        rows: PLACE.1,
    }
}

/// All the grids, from the top of the first to the foot of the last. (What is
/// between them shows through the picture of them.)
fn grid(groups: usize) -> Spot {
    let shown = &GROUPS[..groups];
    let most = shown.iter().map(|group| group.count).max().unwrap_or(1);
    let last = groups - 1;
    Spot {
        col: LEFT,
        row: GRID_TOP,
        cols: ACROSS.min(most) as u16 * (PLACE.0 + BETWEEN.0) - BETWEEN.0,
        rows: top_of(last) + rows_of(&GROUPS[last]) - GRID_TOP,
    }
}

fn large_under(groups: usize) -> Spot {
    Spot {
        col: LEFT,
        row: GRID_TOP + grid(groups).rows + 2,
        cols: LARGE.0,
        rows: LARGE.1,
    }
}

/// A thing's name as a heading: "Jigsaw puzzle".
fn titled(name: &str) -> String {
    let mut letters = name.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

impl Settings {
    /// How many of the groups are shown: the last, Valentine's, only once that is
    /// known of (see `Settings::reveal`).
    fn groups(&self) -> usize {
        GROUPS.len() - usize::from(!self.valentines)
    }

    /// The years a season's groups can be shown of: this one's, and any other in
    /// which anything of it was had, the first of them first.
    fn years(&self, season: Season) -> Vec<u64> {
        let mut years = self.config.achievements.years(season);
        let now = achievements::year_of(season, self.today);
        if let Err(at) = years.binary_search(&now) {
            years.insert(at, now);
        }
        years
    }

    /// The year they are shown of: this one's, until another is turned to.
    fn year(&self, season: Season) -> u64 {
        let turned = self.years_shown[season as usize];
        turned.unwrap_or_else(|| achievements::year_of(season, self.today))
    }

    /// The year before the one a season's groups are shown of, or after it, if
    /// they can be shown of one.
    fn other_year(&self, season: Season, later: bool) -> Option<u64> {
        let (now, years) = (self.year(season), self.years(season));
        if later {
            years.into_iter().find(|year| *year > now)
        } else {
            years.into_iter().rfind(|year| *year < now)
        }
    }

    /// Whether what is under one of the arrows can be had: there is a year there.
    pub(super) fn turns(&self, group: usize, later: bool) -> bool {
        self.other_year(GROUPS[group].kept.season(), later)
            .is_some()
    }

    /// Show a season's groups of the year before or after, if there is one.
    pub(super) fn turn_year(&mut self, group: usize, later: bool) {
        let season = GROUPS[group].kept.season();
        if let Some(year) = self.other_year(season, later) {
            // (Turned back to this one's, it goes on to the next when that begins.)
            let now = achievements::year_of(season, self.today);
            self.years_shown[season as usize] = Some(year).filter(|year| *year != now);
            self.hover = None;
        }
        self.focus = Item::Year { group, later };
    }

    /// The arrow beside a group's year the keys come to first, where there are any:
    /// the way back, unless there is none.
    fn year_item(&self, group: usize) -> Option<Item> {
        let later = !self.turns(group, false);
        let any = !later || self.turns(group, true);
        any.then_some(Item::Year { group, later })
    }

    /// What is had of a thing in the year its group is shown of.
    fn record(&self, index: usize) -> Option<&achievements::Record> {
        let (group, thing) = thing(index)?;
        let year = self.year(group.kept.season());
        let had = &self.config.achievements;
        had.get_in(group.kept, year, u64::from(thing.number))
    }

    /// Whether a thing has been had in the year shown, as the file says.
    fn had(&self, index: usize) -> bool {
        self.record(index).is_some()
    }

    /// What is said of a thing not had: not yet, or not in a year gone by.
    fn not_had(&self, group: &Group) -> String {
        let season = group.kept.season();
        let year = self.year(season);
        if year == achievements::year_of(season, self.today) {
            format!("not {} yet", group.done)
        } else {
            format!("not {} in {year}", group.done)
        }
    }

    /// Whether the pet's own valentine is the shepherd's: whose it was in the year
    /// shown, or where the file does not say, whose it would be now.
    fn by_the_shepherd(&self) -> bool {
        let year = self.year(Season::Valentines);
        let given = self.config.achievements.by_the_shepherd(year);
        given.unwrap_or(self.config.shepherd)
    }

    /// How many of the things there are in a group have been had.
    fn had_count(&self, group: usize) -> usize {
        let first = first_of(group);
        let all = first..first + GROUPS[group].count;
        all.filter(|index| self.had(*index)).count()
    }

    /// The thing shown larger: the one pointed at, or failing that the one
    /// with the focus; but the one with the focus first when the keys have
    /// moved it since the pointer last moved.
    fn shown_large(&self) -> Option<usize> {
        let of = |item: Option<Item>| match item {
            Some(Item::Thing(index)) => Some(index),
            _ => None,
        };
        let (pointed, focused) = (of(self.hover), of(Some(self.focus)));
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
        self.years_shown = [None; Season::ALL.len()];
        self.today = achievements::now();
        self.hover = None;
        self.focus = match page {
            Page::Settings => Item::Page(Page::Achievements),
            Page::Achievements => Item::Page(Page::Settings),
        };
    }

    /// What has been had, as the file says now.
    pub fn achieved(&mut self, had: Achievements) {
        self.config.achievements = had;
        self.today = achievements::now();
        self.valentines |= self.config.knows_of_valentines();
    }

    /// Open at the things had (for a test): the page, with nothing pointed at.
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
        let of = |group: usize| {
            let years = [false, true].map(|later| Item::Year { group, later });
            let years = years
                .into_iter()
                .filter(move |_| self.year_item(group).is_some());
            let first = first_of(group);
            years.chain((first..first + GROUPS[group].count).map(Item::Thing))
        };
        std::iter::once(Item::Page(Page::Settings))
            .chain((0..self.groups()).flat_map(of))
            .collect()
    }

    /// Up or down: from row to row of a grid and from one grid to the next, by the
    /// arrows beside its year if there are any, and the tab above them all.
    pub(super) fn step_gifts(&mut self, down: bool) {
        // (The way down into a group from what is over it: its year, or its
        // first row.)
        if let Item::Year { group, .. } = self.focus {
            self.focus = match (down, group) {
                (true, _) => Item::Thing(first_of(group)),
                (false, 0) => Item::Page(Page::Settings),
                (false, _) => {
                    let above = GROUPS[group - 1].count - 1;
                    Item::Thing(first_of(group - 1) + above / ACROSS * ACROSS)
                }
            };
            return;
        }
        // (The place in a row of a group that is under or over one, or the last
        // there is in that row.)
        let in_row = |group: usize, row: usize, column: usize| {
            let last = GROUPS[group].count - 1;
            Item::Thing(first_of(group) + (row * ACROSS + column).min(last))
        };
        let last_row = |group: usize| (GROUPS[group].count - 1) / ACROSS;
        let last = self.groups() - 1;
        let place = match self.focus {
            Item::Thing(index) => grouped(index),
            _ => None,
        };
        let place = place.map(|(group, at)| (group, at / ACROSS, at % ACROSS));
        self.focus = match (place, down) {
            (Some((group, row, column)), true) if row < last_row(group) => {
                in_row(group, row + 1, column)
            }
            (Some((group, _, column)), true) if group < last => {
                let year = self.year_item(group + 1);
                year.unwrap_or_else(|| in_row(group + 1, 0, column))
            }
            (Some((group, row, column)), false) if row > 0 => in_row(group, row - 1, column),
            (Some((group, _, column)), false) => match self.year_item(group) {
                Some(year) => year,
                None if group > 0 => in_row(group - 1, last_row(group - 1), column),
                None => Item::Page(Page::Settings),
            },
            (Some(_), _) => Item::Page(Page::Settings),
            (None, true) => self.year_item(0).unwrap_or_else(|| in_row(0, 0, 0)),
            (None, false) => in_row(last, last_row(last), 0),
        };
    }

    /// Along a row of a grid, and on to the next.
    pub(super) fn beside(&self, index: usize, right: bool) -> Item {
        Item::Thing(if right {
            (index + 1).min(things(self.groups()) - 1)
        } else {
            index.saturating_sub(1)
        })
    }

    /// The page: under the tabs, for each group a heading with a
    /// count and its grid, and the one pointed at shown larger. It is as long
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
        for (nth, group) in GROUPS[..self.groups()].iter().enumerate() {
            let top = top_of(nth);
            while c.rows.len() <= usize::from(top - HEADED) {
                c.row();
            }
            let end = c.put(3, group.title, DIM, 0);
            let end = self.year_shown(&mut c, end + 1, nth);
            let end = c.put(
                end + 2,
                &format!("{} of {}", self.had_count(nth), group.count),
                FG,
                cell_flags::BOLD,
            );
            c.put(end + 2, group.about, DIM, cell_flags::ITALIC);
            // The grid's room.
            while c.rows.len() < usize::from(top + rows_of(group)) {
                c.row();
            }
        }
        // The places to point at.
        for index in 0..things(self.groups()) {
            let spot = place(index);
            for row in spot.row..spot.row + spot.rows {
                c.hits.push(Hit {
                    row,
                    cols: spot.col..spot.col + spot.cols,
                    item: Item::Thing(index),
                });
            }
        }
        c.row();
        // The one pointed at, larger, with what is known of it beside it.
        let large = large_under(self.groups());
        let mut lines: Vec<(u16, String, [u8; 3], u8)> = Vec::new();
        let shown = self.shown_large();
        match shown.and_then(|index| Some((index, thing(index)?))) {
            Some((index, (group, thing))) if self.had(index) => {
                let name = thing.name[usize::from(self.by_the_shepherd())];
                lines.push((2, titled(name), FG, cell_flags::BOLD));
                if let Some(had) = self.record(index) {
                    let done = group.done;
                    let first = format!("first {done} {}", achievements::day(had.first));
                    lines.push((4, first, DIM, 0));
                    let times = match had.count {
                        1 => format!("{done} once"),
                        2 => format!("{done} twice"),
                        count => format!("{done} {count} times"),
                    };
                    lines.push((5, times, DIM, 0));
                }
            }
            Some((_, (group, _))) => {
                lines.push((2, "?".to_owned(), FG, cell_flags::BOLD));
                lines.push((4, self.not_had(group), DIM, 0));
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

    /// The year a group is shown of, after its title, with an arrow either side of
    /// it that goes to another: grey, and nothing to click, where there is none that
    /// way. Returns the column after it.
    fn year_shown(&self, c: &mut Canvas, from: u16, group: usize) -> u16 {
        let year = self.year(GROUPS[group].kept.season()).to_string();
        // (With no other year at all there is no room kept for the arrows.)
        if self.year_item(group).is_none() {
            return c.put(from, &year, FG, 0);
        }
        let arrow = |c: &mut Canvas, x: u16, sign: &str, later: bool| {
            let (item, goes) = (Item::Year { group, later }, self.turns(group, later));
            c.put(x + 1, sign, if goes { ACCENT } else { MARK }, 0);
            // (Where it goes nowhere only the keys can be on it: pressed once too
            // often, they are not to be on the other.)
            if let Some(bg) = self.face(item).filter(|_| goes || self.focus == item) {
                c.band(x, x + 3, bg);
            }
            if goes {
                c.hit(x..x + 3, item);
            }
            x + 3
        };
        let end = arrow(c, from, "◂", false);
        let end = c.put(end, &year, FG, 0);
        // (Its own room after it is part of the space before the count.)
        arrow(c, end, "▸", true) - 1
    }

    /// What the window draws over the page, while it is shown.
    pub fn shelf(&self) -> Option<Shelf> {
        if self.page != Page::Achievements {
            return None;
        }
        let of = |item: Option<Item>| match item {
            Some(Item::Thing(index)) => Some(index),
            _ => None,
        };
        Some(Shelf {
            grid: grid(self.groups()),
            first: 0,
            lit: None,
            had: (0..things(self.groups()))
                .map(|index| self.had(index))
                .collect(),
            focus: of(Some(self.focus)),
            hover: of(self.hover),
            large: self
                .shown_large()
                .map(|index| (large_under(self.groups()), self.had(index).then_some(index))),
            dog: self.by_the_shepherd(),
            year: self.year(GROUPS[0].kept.season()),
        })
    }

    /// The middle of a thing's place, in the panel's cells (for a test, to
    /// point at it): while the page is shown.
    pub fn place_of(&self, index: usize) -> Option<(u16, u16)> {
        (self.page == Page::Achievements && index < things(self.groups())).then(|| {
            let spot = place(index);
            (spot.col + spot.cols / 2, spot.row)
        })
    }

    /// The things had, for diagnostics, a line for each group: how many have been
    /// had and which (by name), and on the page, which place is pointed at and what it shows,
    /// giving away nothing of one not had.
    pub fn describe_gifts(&self) -> String {
        let mut line = describe(&self.config.achievements, self.config.shepherd);
        if self.page == Page::Achievements {
            line.push_str("; page shown");
            for group in &GROUPS[..self.groups()] {
                let year = self.year(group.kept.season());
                line.push_str(&format!(", {} of {year}", group.told));
            }
            let shown = self.shown_large();
            if let Some((index, (group, thing))) =
                shown.and_then(|index| Some((index, thing(index)?)))
            {
                let what = if self.had(index) {
                    thing.name[usize::from(self.by_the_shepherd())].to_owned()
                } else {
                    self.not_had(group)
                };
                line.push_str(&format!(", showing place {} ({what})", index + 1));
            }
        }
        line
    }
}

/// The things had, as the file says, for diagnostics: for each group a line with
/// how many of all there are this year has, and which by name, in their order; how
/// many others were had that this version has no name for; and how many other
/// years had. (`shepherd` is whether that is who the pet is.)
pub fn describe(had: &Achievements, shepherd: bool) -> String {
    let now = achievements::now();
    let each = GROUPS.iter().map(|group| {
        let season = group.kept.season();
        let year = achievements::year_of(season, now);
        let dog = had.by_the_shepherd(year).unwrap_or(shepherd);
        let things: Vec<Thing> = (0..group.count).map(group.thing).collect();
        let names: Vec<&str> = things
            .iter()
            .filter(|thing| had.has_in(group.kept, year, u64::from(thing.number)))
            .map(|thing| thing.name[usize::from(dog)])
            .collect();
        let known = |number: u64| {
            let mut things = things.iter();
            things.any(|thing| u64::from(thing.number) == number)
        };
        let records = had.records_in(group.kept, year).iter();
        let unknown = records.filter(|record| !known(record.number)).count();
        let mut line = format!("{}: {} of {}", group.told, names.len(), group.count);
        if !names.is_empty() {
            line.push_str(&format!(" {}: {}", group.done, names.join(", ")));
        }
        if unknown > 0 {
            line.push_str(&format!(" (and {unknown} this version does not know)"));
        }
        for other in had.years(season) {
            let count = had.records_in(group.kept, other).len();
            if other == year || count == 0 {
                continue;
            }
            line.push_str(&format!("; {other}: {count}"));
        }
        line
    });
    each.collect::<Vec<String>>().join("\n")
}

/// The colours of the places.
const PLACE_BG: [u8; 3] = [0x23, 0x27, 0x30];
const HAD_BG: [u8; 3] = [0x2b, 0x31, 0x3d];
const POINTED_BG: [u8; 3] = [0x36, 0x3d, 0x4b];
const MARK: [u8; 3] = [0x55, 0x5c, 0x6b];
/// Of the one being filled in on a card, and its edge and question mark.
const LIT_BG: [u8; 3] = [0x4c, 0x43, 0x2c];
const LIT_EDGE: [u8; 3] = [0xf3, 0xcb, 0x6b];

/// A question mark, the same for every place not had.
const QUESTION: [&str; 7] = [
    ".###.", "#...#", "....#", "..##.", "..#..", ".....", "..#..",
];

/// A picture in RGBA, `wide` by `high`.
pub struct Picture {
    pub wide: u32,
    pub high: u32,
    pub rgba: Vec<u8>,
    /// Whether the pet's own valentine is the shepherd's.
    dog: bool,
}

impl Picture {
    pub fn new(wide: u32, high: u32) -> Self {
        Self {
            wide,
            high,
            rgba: vec![0; (wide * high * 4) as usize],
            dog: false,
        }
    }

    pub fn put(&mut self, x: i64, y: i64, [r, g, b]: [u8; 3]) {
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

/// A place's picture, its middle at `mid`: the thing, or for one not had a
/// question mark half as high as the room. All of a group are drawn with
/// pixels of one size, the largest at which any of them would fit but for
/// its dark outline.
fn in_place(
    picture: &mut Picture,
    had: Option<usize>,
    room: (i64, i64),
    mid: (i64, i64),
    mark: [u8; 3],
) {
    match had.and_then(thing) {
        Some((group, thing)) => {
            let size = fitted(group.largest, 1, room);
            let rows = thing.rows[usize::from(picture.dog)];
            picture.art(rows, group.colour, size, mid);
        }
        None => {
            let half = (room.0 / 2, room.1 / 2);
            let size = fitted((QUESTION[0].len(), QUESTION.len()), 0, half);
            let question = |key: char| (key == '#').then_some(mark);
            picture.art(&QUESTION, question, size, mid);
        }
    }
}

/// The grid of places, as the shelf has it, for cells `cell` pixels large
/// (across and down): a box for each place, the thing in it if it has been
/// had and a question mark if not, lighter where the pointer is,
/// edged in green where the focus is, and in gold where one is being filled in.
pub fn grid_picture(shelf: &Shelf, cell: (u32, u32)) -> Picture {
    let (cw, ch) = (i64::from(cell.0), i64::from(cell.1));
    let grid = shelf.grid;
    let mut picture = Picture::new(u32::from(grid.cols) * cell.0, u32::from(grid.rows) * cell.1);
    picture.dog = shelf.dog;
    let thick = (cw / 8).max(1);
    for (within, had) in shelf.had.iter().enumerate() {
        let index = shelf.first + within;
        let ((x, y, w, h), _) = shelf.place_in(within, cell);
        let lit = shelf.lit.filter(|(lit, _)| *lit == within);
        let fill = if lit.is_some() {
            LIT_BG
        } else if shelf.hover == Some(index) {
            POINTED_BG
        } else if *had {
            HAD_BG
        } else {
            PLACE_BG
        };
        let rim = match lit {
            Some(_) => Some((LIT_EDGE, thick.max(ch / 7))),
            None => (shelf.focus == Some(index)).then_some((ACCENT, thick)),
        };
        picture.tile((x, y, w, h), fill, rim);
        if matches!(lit, Some((_, Lit::Empty))) {
            continue;
        }
        let mid = (x + w / 2, y + h / 2);
        let mark = if lit.is_some() { LIT_EDGE } else { MARK };
        in_place(&mut picture, had.then_some(index), (w, h), mid, mark);
    }
    picture
}

/// The thing shown larger (`None` for one not had), in a box `spot` large
/// in cells `cell` pixels large.
pub fn large_picture(spot: Spot, had: Option<usize>, dog: bool, cell: (u32, u32)) -> Picture {
    let (w, h) = (
        i64::from(spot.cols) * i64::from(cell.0),
        i64::from(spot.rows) * i64::from(cell.1),
    );
    let mut picture = Picture::new(w as u32, h as u32);
    picture.dog = dog;
    let thick = (i64::from(cell.0) / 8).max(1);
    picture.tile((0, 0, w, h), HAD_BG, Some((EDGE, thick)));
    let mid = (w / 2, h / 2);
    // (With room about it in the box.)
    in_place(&mut picture, had, (w * 3 / 4, h * 3 / 4), mid, MARK);
    picture
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (With the two groups there are before Valentine's is known of.)
    fn large() -> Spot {
        large_under(2)
    }

    use crate::config::Config;

    use crate::config::achievements::Group::{Cookies, Gifts};

    /// The settings with those had: gifts by their names, and cookies.
    fn with(ids: &[&str]) -> Settings {
        let mut config = Config::default();
        for id in ids {
            let (group, number) = match gift::named(id) {
                Some(index) => (Gifts, GIFTS[index].number),
                None => (Cookies, COOKIES[cookie::named(id).unwrap()].number),
            };
            let had = &mut config.achievements;
            had.had(group, u64::from(number), achievements::now());
        }
        Settings::new(config, "~/.config/hexcode/config.json".into())
    }

    /// The year whose things are being had.
    fn this_year(season: Season) -> u64 {
        achievements::year_of(season, achievements::now())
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
        s.config.achievements.had(Gifts, 200, achievements::now());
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
        assert_eq!(shelf.had.len(), GIFTS.len() + COOKIES.len());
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
            assert_eq!(s.item_at(col, row), Some(Item::Thing(index)));
            assert_eq!(place(index).col, LEFT + (index % ACROSS) as u16 * 6);
        }
        assert!(s.describe_gifts().starts_with("gifts: 2 of"));
        // The tab back is a stop, and turns back.
        assert_eq!(s.focus, Item::Page(Page::Settings));
        assert_eq!(enter(&mut s), Action::None);
        assert!(s.shelf().is_none());
    }

    #[test]
    fn each_group_has_its_heading_its_count_and_its_places_under_the_one_before_it() {
        // (A cookie of the number of the kite is no kite.)
        let mut s = with(&["kite", "snowflake", "bell", "Santa hat"]);
        s.show_gifts();
        let page = text_of(&mut s);
        let lines: Vec<&str> = page.lines().collect();
        let row = |text: &str| {
            let found = lines.iter().position(|line| line.contains(text));
            found.unwrap_or_else(|| panic!("{text}: {page}"))
        };
        let year = this_year(Season::Winter);
        let gifts = row(&format!("Christmas gifts {year}  1 of {}", GIFTS.len()));
        let cookies = row(&format!("Christmas cookies {year}  3 of {}", COOKIES.len()));
        let shelf = s.shelf().unwrap();
        assert_eq!(shelf.had.iter().filter(|had| **had).count(), 4);
        // Every place is under its own heading and over the next, none is on
        // another, and a click on it is on it.
        let mut rows = Vec::new();
        for index in 0..GIFTS.len() + COOKIES.len() {
            let spot = place(index);
            let (top, foot) = (usize::from(spot.row), usize::from(spot.row + spot.rows));
            if index < GIFTS.len() {
                assert!(top > gifts && foot < cookies, "{index}");
            } else {
                assert!(top > cookies, "{index}");
            }
            assert!(foot <= usize::from(large().row), "{index}");
            assert!(!rows.contains(&(spot.col, spot.row)), "{index}");
            rows.push((spot.col, spot.row));
            let (col, row) = s.place_of(index).unwrap();
            assert_eq!(s.item_at(col, row), Some(Item::Thing(index)));
            assert_eq!(s.item_at(spot.col, spot.row + 1), Some(Item::Thing(index)));
        }
        assert_eq!(s.place_of(GIFTS.len() + COOKIES.len()), None);
        // Pointed at, a cookie is shown larger with what is known of it, and one
        // not had is a question mark, as a gift is.
        let hat = GIFTS.len() + cookie::named("Santa hat").unwrap();
        assert!(s.hover(s.place_of(hat)));
        let page = text_of(&mut s);
        assert!(
            page.contains("Santa hat") && page.contains("eaten once"),
            "{page}"
        );
        assert!(
            page.contains("first eaten") && !page.contains("opened"),
            "{page}"
        );
        assert_eq!(
            s.shelf().unwrap().large.map(|(_, had)| had),
            Some(Some(hat))
        );
        assert!(s.hover(s.place_of(GIFTS.len())));
        let page = text_of(&mut s);
        assert!(
            page.contains("not eaten yet") && !page.contains("ingerbread"),
            "{page}"
        );
        let said = s.describe_gifts();
        let place = format!("showing place {} (not eaten yet)", GIFTS.len() + 1);
        assert!(said.contains(&place), "{said}");
        assert!(said.contains("cookies had: 3 of 24 eaten: snowflake, bell, Santa hat"));
        assert!(!said.contains("gingerbread"), "{said}");
    }

    #[test]
    fn one_group_in_small_is_the_pages_own_drawing_of_it() {
        let s = with(&["kite", "bone", "snowflake", "bell"]);
        let mut page = with(&["kite", "bone", "snowflake", "bell"]);
        page.show_gifts();
        page.focus = Item::Page(Page::Settings);
        let cell = (8, 14);
        let page = page.shelf().unwrap();
        let whole = grid_picture(&page, cell);
        let now = achievements::now();
        for (kept, count) in [(Gifts, GIFTS.len()), (Cookies, COOKIES.len())] {
            let small = Shelf::small(kept, &s.config.achievements, now, &[], None).unwrap();
            assert_eq!(small.heading().1, 2);
            assert_eq!(small.heading().2, count);
            // To the pixel what the page has there.
            let picture = grid_picture(&small, cell);
            let down = u32::from(small.grid.row - page.grid.row) * cell.1;
            for y in 0..picture.high {
                let row = |picture: &Picture, y: u32| {
                    let from = (y * picture.wide * 4) as usize;
                    let long = (small.grid.cols as u32 * cell.0 * 4) as usize;
                    picture.rgba[from..from + long].to_vec()
                };
                assert_eq!(row(&picture, y), row(&whole, y + down), "{kept:?} {y}");
            }
        }
        // One that is still on its way is a question mark like the rest, and is
        // not counted; its place is lit, and none but that.
        let kite = gift::named("kite").unwrap();
        let had = &s.config.achievements;
        let lit = Some((kite, Lit::Missing));
        let without = Shelf::small(Gifts, had, now, &[kite], lit).unwrap();
        assert_eq!(without.heading().1, 1);
        let all = Shelf::small(Gifts, had, now, &[], None).unwrap();
        let (one, two) = (grid_picture(&without, cell), grid_picture(&all, cell));
        let ((x, y, w, h), _) = all.place_in(kite, cell);
        for (at, (a, b)) in one.rgba.chunks(4).zip(two.rgba.chunks(4)).enumerate() {
            let own = (
                at as i64 % i64::from(one.wide),
                at as i64 / i64::from(one.wide),
            );
            // (A thing may be a pixel larger than its place, by rounding.)
            let inside = (x - 1..=x + w).contains(&own.0) && (y - 1..=y + h).contains(&own.1);
            assert!(a == b || inside, "{own:?}");
        }
        assert!(one.rgba != two.rgba);
        // (Lit, and not only a question mark where the kite was.)
        let unlit = Shelf::small(Gifts, had, now, &[kite], None).unwrap();
        assert!(one.rgba != grid_picture(&unlit, cell).rgba);
    }

    #[test]
    fn a_group_has_a_card_or_none_by_a_word_and_one_is_known_by_its_number() {
        for (index, gift) in GIFTS.iter().enumerate() {
            assert_eq!(filled_in(Gifts, u64::from(gift.number)), Some(index));
        }
        for (index, cookie) in COOKIES.iter().enumerate() {
            assert_eq!(filled_in(Cookies, u64::from(cookie.number)), Some(index));
        }
        assert_eq!((filled_in(Gifts, 200), filled_in(Cookies, 0)), (None, None));
        let off = Group {
            filled_in: false,
            ..GROUPS[0]
        };
        assert!((0..60).all(|number| off.filled_in_at(number).is_none()));
        assert_eq!(GROUPS[0].filled_in_at(6), Some(5));
        // (Valentine's sweets have none.)
        let sweets = SWEETS.iter().map(|sweet| u64::from(sweet.number));
        assert!(
            { sweets }.all(|number| filled_in(achievements::Group::Valentines, number).is_none())
        );
    }

    #[test]
    fn the_pets_valentine_is_named_after_the_pet_that_gave_it_and_else_after_the_one_there_is() {
        use crate::valentine::sweets;
        let card = first_of(2) + sweets::card();
        let number = u64::from(SWEETS[sweets::card()].number);
        // Not had, it says nothing of whose it would be.
        let mut s = with(&["kite"]);
        s.reveal(true);
        s.show_gifts();
        let _ = s.frame();
        assert!(s.hover(s.place_of(card)));
        let page = text_of(&mut s);
        assert!(page.contains("not opened yet"), "{page}");
        assert!(
            !page.contains("Pixel’s") && !page.contains("Cosmo’s"),
            "{page}"
        );
        assert!(!s.describe_gifts().contains("’s valentine"));
        // (Who gave it, who the pet is now, and whose it is said to be.)
        for (given, shepherd, name) in [
            (None, false, "Pixel’s valentine"),
            (None, true, "Cosmo’s valentine"),
            (Some(false), true, "Pixel’s valentine"),
            (Some(true), false, "Cosmo’s valentine"),
            (Some(true), true, "Cosmo’s valentine"),
        ] {
            let mut s = with(&[]);
            s.config.shepherd = shepherd;
            let had = &mut s.config.achievements;
            match given {
                Some(by) => had.given(number, achievements::now(), by),
                None => had.had(achievements::Group::Valentines, number, achievements::now()),
            };
            s.reveal(true);
            s.show_gifts();
            let _ = s.frame();
            assert!(s.hover(s.place_of(card)));
            let page = text_of(&mut s);
            assert!(page.contains(name), "{given:?} {shepherd}: {page}");
            assert!(s.describe_gifts().contains(&format!("opened: {name}")));
            // And its picture is of the same pet.
            let shelf = s.shelf().unwrap();
            assert_eq!(shelf.dog, name.starts_with("Cosmo"), "{given:?} {shepherd}");
        }
    }

    #[test]
    fn valentines_sweets_are_the_third_group_once_that_has_come_and_not_before() {
        // Before it has, nothing says that there will be any.
        let mut s = with(&["kite", "bell"]);
        s.show_gifts();
        assert!(!s.reveal(false));
        let page = text_of(&mut s);
        assert!(!page.contains("Valentine"), "{page}");
        let two = GIFTS.len() + COOKIES.len();
        assert_eq!(s.shelf().unwrap().had.len(), two);
        assert_eq!(s.place_of(two), None);
        assert_eq!(s.gift_order().len(), 1 + two);
        // Then it is there, and stays.
        assert!(s.reveal(true) && !s.reveal(true) && !s.reveal(false));
        let page = text_of(&mut s);
        let lines: Vec<&str> = page.lines().collect();
        let row = |text: &str| lines.iter().position(|line| line.contains(text));
        let year = this_year(Season::Valentines);
        let heading = format!("Valentine’s sweets {year}  0 of {}", SWEETS.len());
        let (cookies, sweets) = (row("Christmas cookies").unwrap(), row(&heading).unwrap());
        assert_eq!(s.shelf().unwrap().had.len(), two + SWEETS.len());
        let mut taken = Vec::new();
        for index in GIFTS.len()..two + SWEETS.len() {
            let spot = place(index);
            let (top, foot) = (usize::from(spot.row), usize::from(spot.row + spot.rows));
            if index < two {
                assert!(top > cookies && foot < sweets, "{index}");
            } else {
                assert!(top > sweets, "{index}");
            }
            assert!(foot <= usize::from(large_under(3).row), "{index}");
            assert!(!taken.contains(&(spot.col, spot.row)), "{index}");
            taken.push((spot.col, spot.row));
            let (col, row) = s.place_of(index).unwrap();
            assert_eq!(s.item_at(col, row), Some(Item::Thing(index)));
        }
        // It fits an ordinary window with that too (see the next).
        assert!(lines.len() <= 42, "{}", lines.len());
        // The keys go on into it from the cookies, and to its last place.
        s.focus = Item::Thing(two - 1);
        s.key(&press(Key::ArrowDown));
        assert_eq!(s.focus, Item::Thing(two + (COOKIES.len() - 1) % ACROSS));
        s.focus = Item::Page(Page::Settings);
        s.key(&press(Key::ArrowUp));
        assert_eq!(
            s.focus,
            Item::Thing(two + ACROSS * ((SWEETS.len() - 1) / ACROSS))
        );
        // A place of its own not had is the question mark the others are.
        assert!(s.hover(s.place_of(two)));
        assert!(text_of(&mut s).contains("not opened yet"));
        assert!(!text_of(&mut s).contains("LGTM"));
        // With anything of it had it is shown whatever the day is.
        let mut config = Config::default();
        config
            .achievements
            .had(achievements::Group::Valentines, 1, achievements::now());
        let mut s = Settings::new(config, String::new());
        s.show_gifts();
        assert!(text_of(&mut s).contains(&format!("1 of {}", SWEETS.len())));
        // And from the moment something is, with the page open.
        let mut s = with(&[]);
        s.show_gifts();
        let mut had = Achievements::default();
        had.had(achievements::Group::Valentines, 1, achievements::now());
        s.achieved(had);
        assert!(text_of(&mut s).contains(&format!("1 of {}", SWEETS.len())));
    }

    #[test]
    fn a_sweet_fills_its_place_as_a_gift_does_and_is_wholly_in_it() {
        for cell in [(6, 11), (8, 15), (13, 26), (16, 30), (24, 46)] {
            let room = (5 * cell.0, 2 * cell.1);
            for index in things(2)..things(3) {
                for dog in [false, true] {
                    let size = fitted(thing(index).unwrap().0.largest, 1, room);
                    let mut picture = Picture::new(room.0 as u32 + 40, room.1 as u32 + 40);
                    picture.dog = dog;
                    let mid = (room.0 / 2 + 20, room.1 / 2 + 20);
                    in_place(&mut picture, Some(index), room, mid, MARK);
                    let over = 21.0 - size - 1.0;
                    let mut drawn = 0;
                    for (at, px) in picture.rgba.as_chunks::<4>().0.iter().enumerate() {
                        if px[3] == 0 {
                            continue;
                        }
                        drawn += 1;
                        let (x, y) = (at as i64 % (room.0 + 40), at as i64 / (room.0 + 40));
                        assert!(x as f64 >= over && y as f64 >= over);
                        assert!((room.0 + 40 - x) as f64 >= over);
                        assert!((room.1 + 40 - y) as f64 >= over);
                    }
                    assert!(drawn > 40, "{index}");
                }
            }
        }
    }

    /// Midday on 24 December 2028, 1 December 2027, 24 December 2026, and 14 February
    /// 2028 and 2027.
    const EVE_2028: u64 = 1_861_272_000;
    const DECEMBER_2027: u64 = 1_827_662_400;
    const EVE_2026: u64 = 1_798_113_600;
    const FEBRUARY_2028: u64 = 1_834_142_400;
    const FEBRUARY_2027: u64 = 1_802_606_400;

    /// The page at Christmas 2028, with a kite and a bell had in 2026, a bone and
    /// the kite twice in 2027, a snowflake now, and two valentines, of 2027 and 2028.
    fn over_years() -> Settings {
        let mut s = with(&[]);
        let had = &mut s.config.achievements;
        let gift = |id: &str| u64::from(GIFTS[gift::named(id).unwrap()].number);
        let cookie = |id: &str| u64::from(COOKIES[cookie::named(id).unwrap()].number);
        had.had(Gifts, gift("kite"), EVE_2026);
        had.had(Cookies, cookie("bell"), EVE_2026);
        had.had(Gifts, gift("bone"), DECEMBER_2027);
        had.had(Gifts, gift("kite"), DECEMBER_2027);
        had.had(Gifts, gift("kite"), DECEMBER_2027);
        had.had(Cookies, cookie("snowflake"), EVE_2028);
        let card = u64::from(SWEETS[valentine::sweets::card()].number);
        had.given(card, FEBRUARY_2027, true);
        had.given(card, FEBRUARY_2028, false);
        s.achieved(s.config.achievements.clone());
        s.show_gifts();
        s.today = EVE_2028;
        s
    }

    #[test]
    fn each_year_begins_empty_and_the_ones_before_are_turned_back_to() {
        let mut s = over_years();
        let headed = |s: &mut Settings| {
            let page = text_of(s);
            let lines = page.lines().filter(|line| line.contains(" of "));
            let lines = lines.map(|line| line.split("  ").collect::<Vec<_>>()[..4].join("  "));
            lines.map(|line| line.trim().to_owned()).collect::<Vec<_>>()
        };
        let had = |s: &Settings| {
            let shelf = s.shelf().unwrap();
            let had = shelf.had.iter().enumerate().filter(|(_, had)| **had);
            let names = had.map(|(index, _)| thing(index).unwrap().1.name[usize::from(shelf.dog)]);
            names.collect::<Vec<_>>()
        };
        // It opens at this year, in which there is a way back and none on.
        let page = text_of(&mut s);
        assert!(page.contains("Christmas gifts  ◂ 2028 "), "{page}");
        assert!(page.contains("Christmas cookies  ◂ 2028 "), "{page}");
        assert!(page.contains("Valentine’s sweets  ◂ 2028 "), "{page}");
        // (The way there is not is grey, and nothing to click.)
        let goes = |s: &Settings| {
            let years = s.hits.iter().filter_map(|hit| match hit.item {
                Item::Year { group, later } => Some((group, later)),
                _ => None,
            });
            years.collect::<Vec<_>>()
        };
        assert_eq!(goes(&s), [(0, false), (1, false), (2, false)]);
        assert_eq!(headed(&mut s).len(), 3);
        assert_eq!(had(&s), ["snowflake", "Pixel’s valentine"]);
        let kite = gift::named("kite").unwrap();
        assert!(s.hover(s.place_of(kite)));
        assert!(text_of(&mut s).contains("not opened yet"));
        // A click on the arrow by the cookies turns the gifts back with them, and
        // not Valentine's.
        let at = |s: &mut Settings, sign: char, group: usize| {
            let page = text_of(s);
            let row = usize::from(top_of(group) - HEADED);
            let line = page.lines().nth(row).unwrap();
            let col = line.chars().position(|ch| ch == sign);
            (
                col.unwrap_or_else(|| panic!("{sign}: {line}")) as u16,
                row as u16,
            )
        };
        let back = at(&mut s, '◂', 1);
        let item = Item::Year {
            group: 1,
            later: false,
        };
        assert_eq!(s.item_at(back.0, back.1), Some(item));
        assert_eq!(s.activate(item), Action::None);
        let page = text_of(&mut s);
        assert!(page.contains("Christmas gifts  ◂ 2027 ▸  2 of"), "{page}");
        assert!(page.contains("Christmas cookies  ◂ 2027 ▸  0 of"), "{page}");
        assert!(page.contains("Valentine’s sweets  ◂ 2028 "), "{page}");
        assert_eq!(had(&s), ["kite", "bone", "Pixel’s valentine"]);
        // What is said of a thing is of that year alone.
        assert!(s.hover(s.place_of(kite)));
        assert!(text_of(&mut s).contains("opened twice"));
        assert!(s.hover(s.place_of(kite + 1)));
        assert!(text_of(&mut s).contains("not opened in 2027"));
        // Once more, to the first there is: the way back is grey, and pressed again
        // does nothing.
        assert_eq!(s.activate(item), Action::None);
        assert_eq!(s.year(Season::Winter), 2026);
        assert_eq!(s.activate(item), Action::None);
        assert_eq!(s.year(Season::Winter), 2026);
        let page = text_of(&mut s);
        assert!(page.contains("Christmas gifts  ◂ 2026 ▸  1 of"), "{page}");
        assert_eq!(goes(&s), [(0, true), (1, true), (2, false)]);
        assert_eq!(s.focus, item);
        assert_eq!(had(&s), ["kite", "bell", "Pixel’s valentine"]);
        // Valentine's own, in which the shepherd gave it.
        assert_eq!(
            s.activate(Item::Year {
                group: 2,
                later: false
            }),
            Action::None
        );
        assert_eq!(had(&s), ["kite", "bell", "Cosmo’s valentine"]);
        assert!(text_of(&mut s).contains("Valentine’s sweets  ◂ 2027 ▸"));
        // Turned away from the page and back to it, it is this year's again.
        s.turn_to(Page::Settings);
        s.show_gifts();
        assert_eq!(s.years_shown, [None; Season::ALL.len()]);
    }

    #[test]
    fn with_no_other_year_there_are_no_arrows_and_the_year_is_said() {
        let mut s = with(&["kite"]);
        s.show_gifts();
        s.reveal(true);
        let page = text_of(&mut s);
        let (winter, valentines) = (this_year(Season::Winter), this_year(Season::Valentines));
        assert!(
            page.contains(&format!("Christmas gifts {winter}  1 of")),
            "{page}"
        );
        assert!(
            page.contains(&format!("Valentine’s sweets {valentines}  0 of")),
            "{page}"
        );
        assert!(!page.contains('◂') && !page.contains('▸'), "{page}");
        // Nothing to stop at, either.
        assert!(
            !s.gift_order()
                .iter()
                .any(|item| matches!(item, Item::Year { .. }))
        );
        // Had last winter and not yet in this one: empty now, and there to go back
        // to, though this one's is not begun in the file.
        let next = achievements::now() + 366 * 86_400;
        s.today = next;
        let page = text_of(&mut s);
        let year = achievements::year_of(Season::Winter, next);
        assert!(
            page.contains(&format!("Christmas gifts  ◂ {year}")),
            "{page}"
        );
        assert!(!s.shelf().unwrap().had.iter().any(|had| *had), "{page}");
    }

    #[test]
    fn the_keys_reach_the_years_and_turn_them() {
        let mut s = over_years();
        let year = |s: &Settings, season: Season| s.year(season);
        // Down from the tab is the first group's year, and on into its places; up
        // the same way back.
        assert_eq!(s.focus, Item::Page(Page::Settings));
        s.key(&press(Key::ArrowDown));
        let back = |group| Item::Year {
            group,
            later: false,
        };
        let on = |group| Item::Year { group, later: true };
        assert_eq!(s.focus, back(0));
        s.key(&press(Key::ArrowDown));
        assert_eq!(s.focus, Item::Thing(0));
        s.key(&press(Key::ArrowUp));
        assert_eq!(s.focus, back(0));
        // The arrows go through the years there are and stop at either end.
        for (key, wanted, focus) in [
            (Key::ArrowRight, 2028, back(0)),
            (Key::ArrowLeft, 2027, back(0)),
            (Key::ArrowRight, 2028, on(0)),
            (Key::ArrowLeft, 2027, back(0)),
            (Key::ArrowLeft, 2026, back(0)),
            (Key::ArrowLeft, 2026, back(0)),
            (Key::ArrowRight, 2027, on(0)),
            (Key::ArrowRight, 2028, on(0)),
        ] {
            s.key(&press(key));
            assert_eq!((year(&s, Season::Winter), s.focus), (wanted, focus));
            assert_eq!(year(&s, Season::Valentines), 2028);
        }
        // Enter does what the arrow it is on says: this is the last there is.
        assert_eq!(enter(&mut s), Action::None);
        assert_eq!((year(&s, Season::Winter), s.focus), (2028, on(0)));
        // Turned back to, this year's is not kept to: it goes on to the next.
        assert_eq!(s.years_shown, [None; Season::ALL.len()]);
        s.focus = back(0);
        assert_eq!(enter(&mut s), Action::None);
        assert_eq!((year(&s, Season::Winter), s.focus), (2027, back(0)));
        // Tab stops at both, before the places.
        s.key(&press(Key::Tab));
        assert_eq!(s.focus, on(0));
        s.key(&press(Key::Tab));
        assert_eq!(s.focus, Item::Thing(0));
        // From group to group, the year is on the way, both ways.
        s.focus = Item::Thing(GIFTS.len() - 1);
        s.key(&press(Key::ArrowDown));
        assert_eq!(s.focus, back(1));
        s.key(&press(Key::ArrowDown));
        assert_eq!(s.focus, Item::Thing(GIFTS.len()));
        s.key(&press(Key::ArrowUp));
        s.key(&press(Key::ArrowUp));
        assert_eq!(s.focus, Item::Thing((GIFTS.len() - 1) / ACROSS * ACROSS));
        // Every stop there is can be reached and is somewhere on the page.
        let order = s.gift_order();
        let _ = s.frame();
        for item in order.iter().skip(1) {
            let grey = matches!(*item, Item::Year { group, later } if !s.turns(group, later));
            let there = s.hits.iter().any(|hit| hit.item == *item);
            assert_ne!(there, grey, "{item:?}");
        }
    }

    #[test]
    fn a_heading_with_its_year_and_arrows_has_room_on_its_line() {
        let mut s = over_years();
        s.years_shown = [Some(2027); Season::ALL.len()];
        let had = &mut s.config.achievements;
        for index in 0..things(3) {
            let (group, thing) = thing(index).unwrap();
            let at = if group.kept.season() == Season::Winter {
                DECEMBER_2027
            } else {
                FEBRUARY_2028
            };
            had.had(group.kept, u64::from(thing.number), at);
        }
        s.years_shown[Season::Valentines as usize] = Some(2028);
        s.today = FEBRUARY_2028 + 366 * 86_400;
        s.config
            .achievements
            .had(achievements::Group::Valentines, 1, s.today);
        let page = text_of(&mut s);
        for (nth, group) in GROUPS.iter().enumerate() {
            let line = page.lines().nth(usize::from(top_of(nth) - HEADED)).unwrap();
            let count = format!("{} of {}", group.count, group.count);
            assert!(line.contains('◂') && line.contains('▸'), "{line}");
            assert!(
                line.contains(&count) && line.ends_with(group.about),
                "{line}"
            );
            assert!(line.chars().count() <= usize::from(COLS - 2), "{line}");
        }
    }

    #[test]
    fn the_page_fits_an_ordinary_window() {
        let mut s = with(&[]);
        s.show_gifts();
        let rows = text_of(&mut s).lines().count();
        // (At the usual size of letters 800 points are some fifty rows, of
        // which a panel has nine in ten.)
        assert!(rows <= 42, "{rows}");
        // The headings are seen between the grids, through their picture.
        let cell = (4, 8);
        let picture = grid_picture(&s.shelf().unwrap(), cell);
        let heading = u32::from(top_of(1) - HEADED - GRID_TOP) * cell.1;
        let row = &picture.rgba[(heading * picture.wide * 4) as usize..];
        let row = &row[..(cell.1 * picture.wide * 4) as usize];
        assert!(row.iter().all(|part| *part == 0));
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
            let size = fitted((gift::WIDEST, gift::TALLEST), 1, room);
            let (wide, high) = (gift::WIDEST as f64 * size, gift::TALLEST as f64 * size);
            // Nothing of it but its outline is out of the place, and it is
            // more than half as large as the place would hold.
            let edge = 2.0 * size + 1e-6;
            assert!(wide <= room.0 as f64 + edge && high <= room.1 as f64 + edge);
            assert!(
                wide >= room.0 as f64 * 0.55 || high >= room.1 as f64 * 0.55,
                "{cell:?}"
            );
            for gift in 0..GIFTS.len() + COOKIES.len() {
                let size = fitted(thing(gift).unwrap().0.largest, 1, room);
                let mut picture = Picture::new(room.0 as u32 + 40, room.1 as u32 + 40);
                let mid = (room.0 / 2 + 20, room.1 / 2 + 20);
                in_place(&mut picture, Some(gift), room, mid, MARK);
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
        assert_eq!(fitted((gift::WIDEST, gift::TALLEST), 1, (80, 60)), 2.0);
        assert_eq!(fitted((gift::WIDEST, gift::TALLEST), 1, (40, 30)), 1.0);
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
        let all = 1..GIFTS.len() + COOKIES.len();
        let first_not_had = (all.clone()).find(|i| *i != kite).unwrap();
        for index in all.filter(|i| *i != kite) {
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
        assert_eq!(s.focus, Item::Thing(0));
        key(&mut s, Key::ArrowRight);
        assert_eq!(s.focus, Item::Thing(1));
        key(&mut s, Key::ArrowDown);
        assert_eq!(s.focus, Item::Thing(1 + ACROSS));
        key(&mut s, Key::ArrowLeft);
        key(&mut s, Key::ArrowLeft);
        assert_eq!(s.focus, Item::Thing(ACROSS - 1));
        key(&mut s, Key::ArrowDown);
        assert_eq!(s.focus, Item::Thing(2 * ACROSS - 1));
        key(&mut s, Key::ArrowUp);
        key(&mut s, Key::ArrowUp);
        assert_eq!(s.focus, Item::Page(Page::Settings));
        // Up from the tab is the first place of the last row there is.
        key(&mut s, Key::ArrowUp);
        let (gifts, all) = (GIFTS.len(), GIFTS.len() + COOKIES.len());
        let row = (COOKIES.len() - 1) % ACROSS;
        assert_eq!(s.focus, Item::Thing(all - 1 - row));
        key(&mut s, Key::ArrowDown);
        assert_eq!(s.focus, Item::Page(Page::Settings));
        // Down from a place over the end of a group's last row: its last place;
        // and from there into the next group, in the same column, and back.
        s.focus = Item::Thing(gifts - ACROSS + 1);
        key(&mut s, Key::ArrowDown);
        assert_eq!(s.focus, Item::Thing(gifts - 1));
        key(&mut s, Key::ArrowDown);
        let column = (gifts - 1) % ACROSS;
        assert_eq!(s.focus, Item::Thing(gifts + column));
        key(&mut s, Key::ArrowUp);
        assert_eq!(s.focus, Item::Thing(gifts - 1));
        // (From a column the last row over it has not, to its last place.)
        s.focus = Item::Thing(gifts + ACROSS - 1);
        key(&mut s, Key::ArrowUp);
        assert_eq!(s.focus, Item::Thing(gifts - 1));
        // Along a row it goes on into the next group, and stops at the end.
        key(&mut s, Key::ArrowRight);
        assert_eq!(s.focus, Item::Thing(gifts));
        key(&mut s, Key::ArrowLeft);
        assert_eq!(s.focus, Item::Thing(gifts - 1));
        s.focus = Item::Thing(all - 1);
        key(&mut s, Key::ArrowRight);
        assert_eq!(s.focus, Item::Thing(all - 1));
        // Tab goes through every place, and round.
        s.focus = Item::Page(Page::Settings);
        for _ in 0..=all {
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
        s.focus = Item::Thing(bone - 1);
        key(&mut s, Key::ArrowRight);
        assert_eq!(s.focus, Item::Thing(bone));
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
