//! What a preview in the stack says of its session along its own bottom
//! edge, so that the line under it can be the title's alone.
//!
//! There are up to three things there. In the bottom-left corner, for a
//! session on another machine, the machine's name (`Named`), on the
//! colour of the chip that names it above a full-size session: the line
//! over the machine's projects names the machine too (see `sections`), but
//! that may be far up the stack, or scrolled out of sight. Beside the
//! name, or in the corner where there is none, the marker of running
//! subagents (`AgentsMark`: ` 3 agents `, ` 3 `, or a dot). In the
//! bottom-right corner, the badge: a green `RC` while remote control is
//! on, how full the context window is, and what that is a percentage of
//! (`RC 37%·500k`), in the colours they have above a full-size window.
//! They are written alike (the same size of text, the same plate with
//! rounded ends, the same distance from the preview's edge and from one
//! another) and are decided together, by one rule, so that they never
//! touch.
//!
//! As a preview gets narrower, things go in the order of `ORDER`: the
//! marker's words, what the percentage is of, the marker's number, its
//! dot, the mark of remote control, the percentage, and the machine's name
//! last. Everything on the badge can go back to the line under the
//! preview, where it was said before there were badges; the name has
//! nowhere else on the preview to go, and saying it is what it is there
//! for. But it never puts the percentage out of sight: where the line
//! under the preview has no room for the percentage, the name goes
//! before the percentage does. Nor does it take a marker of subagents off
//! a preview that had one: where the two do not fit, the name goes. Where
//! the name has no room even by itself (a preview too narrow for it, or a
//! name too long for any preview), it is not there at all, and the rest
//! is shared as for a session on this Mac: the machine's line over its
//! projects still names the machine, as far as it has room to. Nothing is
//! ever cut short: a thing is there whole or not at all.
//!
//! Nothing is lost by any of it. Before there were badges, all of this
//! was said at the right end of the line under the preview, and the marker
//! had the preview's bottom edge to itself. So:
//!
//! - what the badge has no room for is still said under the preview,
//!   wherever that line had room for it before;
//! - the marker is never taken off a preview that had one, whatever the
//!   order says of its dot: where the name leaves it no room, the name
//!   goes first;
//! - a preview with the name and no badge has its line exactly as it was,
//!   and that line says the percentage, if there is one;
//! - and a preview with no room for either (one that is very small, or
//!   has a sign in the middle of it that they would reach) has neither,
//!   and it and its line are exactly as they were: the percentage at the
//!   right end of the line, the marker as it is alone.
//!
//! The badge and the name keep out of the way of what else is on a
//! preview. A sign in the middle of one (a session in a window of its
//! own, a connection that is down) is never touched, nor is the band
//! across the top of a preview whose session is billed per token, which
//! only a very low preview brings that near. And while the pointer is
//! over a preview, buttons appear in its top-right corner: where one of
//! them would reach the badge or the name, that one is not drawn until
//! the pointer has gone (see `Room::makes_way`). The marker at an edge of
//! a scrolled stack that says what is out of sight is another matter: it
//! stays, so a preview it lies over has no badge, or no name, as if there
//! were no room for it, and its line says all of it.

use super::*;

/// The edge of the badge's plate: faint, since what is written on it is in
/// several colours and the edge can take none of them.
const BADGE_EDGE: [f32; 4] = [1.0, 1.0, 1.0, 0.2];

/// How much the marker of subagents says, the more the higher: nothing,
/// a dot, their number, their number in words.
fn fullness(mark: &AgentsMark) -> u8 {
    match mark {
        AgentsMark::None => NOTHING,
        AgentsMark::Dot => DOT,
        AgentsMark::Count(text) if text.trim().chars().all(|c| c.is_ascii_digit()) => NUMBER,
        AgentsMark::Count(_) => WORDS,
    }
}

const NOTHING: u8 = 0;
const DOT: u8 = 1;
const NUMBER: u8 = 2;
const WORDS: u8 = 3;

/// What the badge says, in one of the ways a preview's bottom edge can
/// be shared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Says {
    /// The mark of remote control, the percentage and what it is of.
    Whole,
    /// The mark and the percentage.
    Mark,
    /// The percentage alone.
    Meter,
    /// Nothing: there is no badge, and the line under the preview says
    /// all of it, as it did before there were badges.
    Nothing,
}

/// One way of sharing the edge: what the badge says, the most and the
/// least the marker of subagents says beside it, and whether the name of
/// the machine the session is on is in the left corner.
struct Form(Says, u8, u8, bool);

/// The name of the machine is in the left corner, or not.
const NAMED: bool = true;
const UNNAMED: bool = false;

/// What goes as a preview narrows, in the order it goes: the first of
/// these that fits is how the edge is shared. (To change the order,
/// change the lines.)
const ORDER: [Form; 11] = [
    // For a session on another machine, the name of the machine and
    // everything else; the marker's words are the first thing to go.
    Form(Says::Whole, WORDS, NUMBER, NAMED),
    // Then what the percentage is of, and the marker's number after it.
    Form(Says::Mark, NUMBER, DOT, NAMED),
    // Then the dot: the mark of remote control outlasts it.
    Form(Says::Mark, NOTHING, NOTHING, NAMED),
    // (A preview that had a marker before there were badges keeps its
    // dot, and gives up the mark instead: see `Row::fitting`.)
    Form(Says::Meter, DOT, DOT, NAMED),
    Form(Says::Meter, NOTHING, NOTHING, NAMED),
    // Then the percentage, and with it the badge: the line under the
    // preview says all of that again, as it did before there were
    // badges. The name is the last thing there, with the marker beside
    // it as full as the room allows. (A preview that had a marker keeps
    // it: where the two do not fit, the name goes. And where the line
    // has no room for the percentage, the name goes before the
    // percentage does: see `Row::fitting`.)
    Form(Says::Nothing, WORDS, NOTHING, NAMED),
    // With no room for the name, or no name, the edge is shared as it is
    // for a session on this Mac, in the same order.
    Form(Says::Whole, WORDS, NUMBER, UNNAMED),
    Form(Says::Mark, NUMBER, DOT, UNNAMED),
    Form(Says::Mark, NOTHING, NOTHING, UNNAMED),
    Form(Says::Meter, DOT, DOT, UNNAMED),
    // The percentage is the last thing there.
    Form(Says::Meter, NOTHING, NOTHING, UNNAMED),
];

/// How the state of a connection that is down is said on a line with no
/// room for the word: on the chip, in place of `connecting`.
const SHORT: &str = "…";

/// What the line under a preview is there to say first: what sets the
/// session apart and its title, or failing a title its name (as
/// `label_rows` has it under a preview).
fn titled(text: &LabelText) -> String {
    match (&text.title, text.lead.is_empty()) {
        (Some(title), true) => title.clone(),
        (Some(title), false) => format!("{} · {title}", text.lead),
        (None, true) => text.name.clone(),
        (None, false) => text.lead.clone(),
    }
}

/// What the line under a preview says: how much of the title, and of
/// the things that can be said on the preview instead (the percentage,
/// the mark of remote control, what the percentage is of, the number of
/// subagents in words), which.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Line {
    /// How many characters of the title it shows, from the first.
    title: usize,
    /// The state of a connection that is down is on its chip without the
    /// word for it: the line had no room for the word.
    short: bool,
    meter: bool,
    rc: bool,
    cap: bool,
    agents: bool,
}

impl Line {
    /// What a line of `cols` cells drawn from `text` says. (The things
    /// that can go on the preview are each in a colour of their own
    /// there; the percentage, when it warns, shares the subagents', but
    /// has no letters in it.)
    fn of(text: &LabelText, cols: usize) -> Self {
        use crate::session::char_cells;
        let rows = label_rows(text, cols, true);
        let any = |is: fn(&Cell) -> bool| rows.iter().flatten().any(is);
        let at = |x: usize| rows.iter().flatten().find(|cell| usize::from(cell.x) == x);
        // The title starts after the chip that says a connection is
        // down, if there is one: the cells from the first that are
        // written on a colour, and one more.
        let down = matches!(text.chip, Some((_, Some(_), _)));
        let chip = (0..cols)
            .take_while(|x| down && at(*x).is_some_and(|cell| cell.bg.is_some()))
            .count();
        let mut x = chip + usize::from(down);
        let mut title = 0;
        for c in titled(text).chars() {
            let written = at(x).filter(|cell| cell.bg.is_none());
            let shown = match written {
                Some(cell) => {
                    cell.text == CellText::Char(c)
                        && [LABEL_COLOR, TITLE_COLOR, PROBLEM_COLOR].contains(&cell.fg)
                }
                // (A space is a cell with nothing written in it, before
                // the end of the line.)
                None => c == ' ' && x < cols && at(x).is_none_or(|cell| cell.bg.is_none()),
            };
            if !shown {
                break;
            }
            title += 1;
            x += usize::from(char_cells(c));
        }
        // The percentage is the last thing on the line, where it is on it
        // at all, in its own colour, with a cell clear before it: the
        // last but for what it is a percentage of, which follows it in a
        // colour of its own.
        let meter = text.meter().is_some_and(|(meter, color)| {
            let cells = || rows.iter().flatten();
            let of = |cell: &&Cell| cell.fg == CAP_COLOR;
            let last = cells().filter(|cell| !of(cell)).map(|cell| cell.x).max();
            let width = meter.chars().count();
            last.is_some_and(|last| {
                let last = usize::from(last);
                let from = (last + 1).saturating_sub(width);
                from > 0
                    && cells().filter(of).all(|cell| usize::from(cell.x) > last)
                    && at(from - 1).is_none()
                    && meter.chars().enumerate().all(|(i, c)| {
                        at(from + i)
                            .is_some_and(|cell| cell.text == CellText::Char(c) && cell.fg == color)
                    })
            })
        });
        Self {
            title,
            short: down && at(1).is_some_and(|cell| cell.text == CellText::Char('…')),
            meter,
            rc: any(|cell| cell.fg == RC_COLOR),
            cap: any(|cell| cell.fg == CAP_COLOR),
            agents: any(|cell| {
                cell.fg == AGENTS_COLOR
                    && matches!(cell.text, CellText::Char(c) if c.is_alphabetic())
            }),
        }
    }
}

/// What the badge in a preview's bottom-right corner says. Nothing at
/// all, when none of it is there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Badge {
    pub rc: bool,
    pub meter: Option<(String, [u8; 3])>,
    pub cap: Option<String>,
}

impl Badge {
    pub(super) fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// What it is drawn from, to tell when its picture is out of date.
    pub(super) fn key(&self) -> String {
        format!("{self:?}")
    }

    /// Its words, left to right, each with its colour and whether it is
    /// in bold: the mark of remote control, the percentage and what it is
    /// of. What the percentage is of is said more quietly, as above a
    /// window: not in bold either.
    fn words(&self) -> Vec<(&str, [u8; 3], u8)> {
        let mut words = Vec::new();
        if self.rc {
            words.push((RC_MARK, RC_COLOR, cell_flags::BOLD));
        }
        if let Some((meter, color)) = &self.meter {
            if self.rc {
                words.push((" ", TITLE_COLOR, 0));
            }
            words.push((meter, *color, cell_flags::BOLD));
            if let Some(cap) = &self.cap {
                words.push((cap, CAP_COLOR, 0));
            }
        }
        words
    }

    /// Its cells: the words alone, with nothing behind them. The plate
    /// they are read on is drawn under them (see `Room::plate`).
    pub(super) fn cells(&self) -> Vec<Cell> {
        let mut cells = Vec::new();
        let mut x = 0;
        for (text, fg, flags) in self.words() {
            for c in text.chars() {
                if c != ' ' {
                    cells.push(Cell {
                        x,
                        text: CellText::Char(c),
                        fg,
                        bg: None,
                        flags,
                        underline: UnderlineStyle::None,
                        underline_color: fg,
                    });
                }
                x += 1;
            }
        }
        cells
    }

    /// How many cells wide its words are. (Counted without writing them
    /// out: this is asked for every preview in every frame.)
    pub(super) fn cols(&self) -> usize {
        let cells = |text: &str| text.chars().count();
        let rc = if self.rc { cells(RC_MARK) } else { 0 };
        let meter = self.meter.as_ref().map_or(0, |(meter, _)| {
            usize::from(self.rc) + cells(meter) + self.cap.as_deref().map_or(0, cells)
        });
        rc + meter
    }

    /// What it says, as it reads.
    pub(super) fn said(&self) -> String {
        self.words().iter().map(|(text, ..)| *text).collect()
    }
}

/// The name of the machine a session on another machine is on, as its
/// preview says it in the bottom-left corner: on the colour of the chip
/// that names the machine above a full-size session (that of a machine
/// that is reached, or of one whose connection is down), in the chip's
/// own colour of text, so that it reads as the same thing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Named {
    pub name: String,
    pub color: [u8; 3],
}

impl Named {
    /// The machine `text`'s chip names, if it has one: if its session is
    /// on another machine.
    fn of(text: &LabelText) -> Option<Self> {
        let (name, _, color) = text.chip.as_ref()?;
        (!name.is_empty()).then(|| Self {
            name: name.clone(),
            color: *color,
        })
    }

    /// How many cells wide the name is. (Some characters take two.)
    pub(super) fn cols(&self) -> usize {
        let cells = self.name.chars().map(crate::session::char_cells);
        cells.map(usize::from).sum()
    }

    /// Its cells: the name alone, in bold, with nothing behind it. The
    /// plate it is read on is drawn under it (see `Room::plate`).
    pub(super) fn cells(&self) -> Vec<Cell> {
        let mut cells = Vec::new();
        let mut x = 0;
        for c in self.name.chars() {
            let width = crate::session::char_cells(c);
            if c != ' ' {
                let wide = if width == 2 { cell_flags::WIDE } else { 0 };
                cells.push(Cell {
                    x,
                    text: CellText::Char(c),
                    fg: CHIP_TEXT,
                    bg: None,
                    flags: cell_flags::BOLD | wide,
                    underline: UnderlineStyle::None,
                    underline_color: CHIP_TEXT,
                });
            }
            x += width;
        }
        cells
    }

    /// What it is drawn from, to tell when its picture is out of date.
    pub(super) fn key(&self) -> String {
        format!("{self:?}")
    }
}

/// A rectangle on a preview, in pixels from the preview's top-left
/// corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Rect {
    pub min: Vec2,
    pub max: Vec2,
}

impl Rect {
    /// The same, larger by `by` pixels on every side.
    fn grown(self, by: f32) -> Self {
        Self {
            min: self.min - Vec2::splat(by),
            max: self.max + Vec2::splat(by),
        }
    }

    /// Whether the two have any pixel in common.
    fn meets(self, other: Self) -> bool {
        self.min.x < other.max.x
            && other.min.x < self.max.x
            && self.min.y < other.max.y
            && other.min.y < self.max.y
    }
}

/// The room a preview has for what is said along its bottom edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Room {
    /// The preview's size, in pixels, and how much of it shows, measured
    /// up from its bottom edge.
    pub preview: Vec2,
    pub showing: f32,
    /// The size of a cell of what is written there.
    pub cell: Vec2,
    /// How far into the preview, from its top-right corner, the close
    /// button reaches: the marker of subagents keeps clear of that.
    pub button: f32,
    pub scale: f32,
    /// How large the sign in the middle of the preview is, if there is
    /// one: nothing, if not.
    pub middle: f32,
    /// How far down from the top of the preview the band across it
    /// reaches, that says how its session is billed: nothing, with none.
    pub band: f32,
    /// The part of the preview that a marker at an edge of a scrolled
    /// stack lies over (see `Workspace::hint_over`): nothing, where none
    /// does.
    pub hint: Option<Rect>,
}

impl Room {
    /// How far inside its corner the badge sits, and the least the
    /// marker and the badge keep between them: what the marker keeps
    /// from its own corner.
    pub(super) fn margin(&self) -> f32 {
        AgentsMark::margin(self.preview, self.scale)
    }

    /// The least the badge keeps clear of what else lies over its
    /// preview.
    fn pad(&self) -> f32 {
        AgentsMark::pad(self.preview, self.scale)
    }

    /// How wide the plate of a badge of `cols` cells is: its words, and
    /// half a cell clear at each end of them. (The marker has a whole
    /// cell at each end. Half of one is as much as the plate's rounded
    /// ends need, and a small preview has none to spare.)
    pub(super) fn plate(&self, cols: usize) -> f32 {
        (cols as f32 + 1.0) * self.cell.x
    }

    /// Where the top of the badge is, down from the top of the preview.
    fn top(&self) -> f32 {
        self.preview.y - self.margin() - self.cell.y
    }

    /// Whether there is room for a badge of `cols` cells: inside the
    /// preview by the margin at both ends, in its lower half, and within
    /// what shows of it. (The same goes for the machine's name.)
    fn holds(&self, cols: usize) -> bool {
        self.holds_across(self.plate(cols))
    }

    /// Whether there is room along the bottom edge for things `width`
    /// pixels across between them, by the same rule: the machine's name,
    /// the badge and the margin they keep between them, say.
    fn holds_across(&self, width: f32) -> bool {
        width + 2.0 * self.margin() <= self.preview.x
            && self.cell.y <= self.preview.y * 0.5
            && self.cell.y + 2.0 * self.pad() <= self.showing
    }

    /// Whether a sign in the middle of the preview, or the band across
    /// the top of a small one, reaches down to where the badge would be.
    fn signed_over(&self) -> bool {
        let sign = (self.preview.y + self.middle) / 2.0;
        (self.middle > 0.0 && self.top() < sign + self.pad())
            || (self.band > 0.0 && self.top() < self.band + self.pad())
    }

    /// Whether the close button, when it appears, is clear of a marker
    /// of `size` pixels in the bottom-left corner, `lead` pixels to the
    /// right of where it would be by itself (beside the machine's name):
    /// the marker is under the button's reach or to the left of it (the
    /// marker's own rule).
    fn off_button(&self, lead: f32, size: Vec2) -> bool {
        let margin = self.margin();
        self.preview.y - margin - size.y >= self.button
            || margin + lead + size.x <= self.preview.x - self.button
    }

    /// How far the machine's name, `cols` cells of it, puts the marker
    /// of subagents to the right: the name's plate, and the margin the
    /// two keep between them.
    pub(super) fn lead(&self, cols: usize) -> f32 {
        self.plate(cols) + self.margin()
    }

    /// The marker of `count` subagents with the edge to itself: what it
    /// was before there were badges.
    pub(super) fn alone(&self, count: usize) -> AgentsMark {
        let (cell, scale) = (self.cell, self.scale);
        AgentsMark::fitting(count, self.preview, self.showing, cell, self.button, scale)
    }

    /// The marker there is room for beside a badge of `cols` cells (or
    /// none, with none) and `lead` pixels to the right of its corner
    /// (beside the machine's name), each of them as far from the next as
    /// from its corner, and the marker no fuller than `most`.
    fn beside(&self, count: usize, lead: f32, cols: Option<usize>, most: u8) -> AgentsMark {
        let (cell, scale) = (self.cell, self.scale);
        // The fullest that goes into the width the badge and the name
        // leave. (The close button is a matter of the whole preview's
        // width, not of what is left of it: it is seen to below.)
        let taken = cols.map_or(0.0, |cols| self.plate(cols) + self.margin());
        let left = Vec2::new(self.preview.x - taken - lead, self.preview.y);
        let fullest = AgentsMark::fitting(count, left, self.showing, cell, 0.0, scale);
        let number = format!(" {count} ");
        let dot = AgentsMark::dot(self.preview, self.showing, scale);
        let width = |text: &str| text.chars().count() as f32 * cell.x;
        // From that, or from the most it may say, down to the first the
        // button is clear of. Where a fuller one fits, so does the number
        // alone, which is narrower and no higher; and so does a dot that
        // is no higher than that and no wider.
        (DOT..=fullness(&fullest).min(most))
            .rev()
            .find_map(|full| {
                let (mark, size) = match (full, &fullest) {
                    (WORDS, AgentsMark::Count(words)) => {
                        (fullest.clone(), Vec2::new(width(words), cell.y))
                    }
                    (NUMBER, _) => (
                        AgentsMark::Count(number.clone()),
                        Vec2::new(width(&number), cell.y),
                    ),
                    (DOT, AgentsMark::Dot) => (AgentsMark::Dot, Vec2::splat(dot)),
                    (DOT, _) if dot >= 4.0 * scale && dot <= cell.y.min(3.0 * cell.x) => {
                        (AgentsMark::Dot, Vec2::splat(dot))
                    }
                    _ => return None,
                };
                self.off_button(lead, size).then_some(mark)
            })
            .unwrap_or(AgentsMark::None)
    }

    /// Where the plate of a badge of `cols` cells is on the preview.
    pub(super) fn badge_rect(&self, cols: usize) -> Rect {
        let size = Vec2::new(self.plate(cols), self.cell.y);
        let centre = AgentsMark::offset(self.preview, self.showing, size, self.scale);
        let max = self.preview - centre + size / 2.0;
        Rect {
            min: max - size,
            max,
        }
    }

    /// Where the plate of the machine's name, `cols` cells of it, is on
    /// the preview: in the bottom-left corner, as far in as the badge is
    /// in the other.
    pub(super) fn name_rect(&self, cols: usize) -> Rect {
        let size = Vec2::new(self.plate(cols), self.cell.y);
        let centre = AgentsMark::offset(self.preview, self.showing, size, self.scale);
        let min = Vec2::new(centre.x, self.preview.y - centre.y) - size / 2.0;
        Rect {
            min,
            max: min + size,
        }
    }

    /// Whether a badge of `cols` cells is not to be drawn while `buttons`
    /// are up on its preview: one of them would reach it, or come nearer
    /// to it than the badge lets anything.
    pub(super) fn makes_way(&self, cols: usize, buttons: &[Rect]) -> bool {
        self.crowded(self.badge_rect(cols), buttons)
    }

    /// The same for the machine's name, `cols` cells of it.
    pub(super) fn name_makes_way(&self, cols: usize, buttons: &[Rect]) -> bool {
        self.crowded(self.name_rect(cols), buttons)
    }

    /// Whether any of `others` reaches `rect`, or comes nearer to it than
    /// the badge and the name let anything.
    fn crowded(&self, rect: Rect, others: &[Rect]) -> bool {
        others
            .iter()
            .any(|other| other.grown(self.pad()).meets(rect))
    }

    /// Whether a marker at an edge of the stack lies over a badge of
    /// `cols` cells, or nearer to it than the badge lets anything. Unlike
    /// a button, that marker is there for as long as the preview is under
    /// it, so the badge has to give way to it as to a lack of room.
    fn hinted(&self, cols: usize) -> bool {
        self.hint.is_some_and(|hint| self.makes_way(cols, &[hint]))
    }

    /// The same for the machine's name, `cols` cells of it.
    fn name_hinted(&self, cols: usize) -> bool {
        self.hint
            .is_some_and(|hint| self.name_makes_way(cols, &[hint]))
    }
}

/// What is along a preview's bottom edge: the name of the machine its
/// session is on and the marker of running subagents in the left corner,
/// in that order, and the badge in the right.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Row {
    pub machine: Option<Named>,
    pub agents: AgentsMark,
    pub badge: Badge,
    /// What the line under the preview is drawn from, where that is not
    /// all the session has to say: with a badge on the preview, the line
    /// is left what the preview does not say.
    pub line: Option<LabelText>,
}

impl Default for Row {
    fn default() -> Self {
        Self {
            machine: None,
            agents: AgentsMark::None,
            badge: Badge::default(),
            line: None,
        }
    }
}

impl Row {
    /// How the bottom edge of a preview with `room` is shared, for a
    /// session with `text` to say and a line of `cols` cells under its
    /// preview: the first form in `ORDER` that fits and loses nothing,
    /// and failing them all no badge and no name, and the marker as it is
    /// alone.
    pub(super) fn fitting(text: &LabelText, cols: usize, room: &Room) -> Self {
        let bare = Self {
            agents: room.alone(text.agents),
            ..Self::default()
        };
        if room.signed_over() {
            return bare;
        }
        // The name of the machine, where it has room by itself.
        let named = Named::of(text)
            .filter(|named| room.holds(named.cols()) && !room.name_hinted(named.cols()));
        let (meter, cap) = (text.meter(), text.cap_words());
        if named.is_none() && !text.rc && meter.is_none() {
            return bare;
        }
        let was = fullness(&bare.agents);
        // What the line said before there were badges (worked out when
        // first asked).
        let mut said = None;
        for Form(says, most, least, name) in &ORDER {
            let machine = match (name, &named) {
                (&NAMED, None) => continue,
                (&NAMED, Some(named)) => Some(named.clone()),
                (_, _) => None,
            };
            let lead = machine
                .as_ref()
                .map_or(0.0, |named| room.lead(named.cols()));
            let whole = *says == Says::Whole && meter.is_some();
            let badge = match says {
                Says::Nothing => Badge::default(),
                _ => Badge {
                    rc: text.rc && *says != Says::Meter,
                    meter: meter.clone(),
                    cap: cap.clone().filter(|_| whole),
                },
            };
            let cols_of_badge = (*says != Says::Nothing).then(|| badge.cols());
            if let Some(wide) = cols_of_badge
                && (badge.is_empty()
                    || !room.holds_across(lead + room.plate(wide))
                    || room.hinted(wide))
            {
                continue;
            }
            let agents = room.beside(text.agents, lead, cols_of_badge, (*most).min(was));
            // A preview that had a marker keeps one.
            let least = if was == NOTHING {
                NOTHING
            } else {
                (*least).max(DOT)
            };
            if fullness(&agents) < least {
                continue;
            }
            let mut row = Self {
                machine,
                agents,
                badge,
                line: None,
            };
            let said = *said.get_or_insert_with(|| Line::of(text, cols));
            // With the name and no badge, the line is what it was. The
            // name takes the badge's place only where that line says the
            // percentage: it is never put out of sight for the name.
            if cols_of_badge.is_none() {
                if meter.is_some() && !said.meter {
                    continue;
                }
                return row;
            }
            let left = row.left(text, said.short);
            if row.keeps(said, Line::of(&left, cols)) {
                row.line = Some(left);
                return row;
            }
        }
        bare
    }

    /// How far the name of the machine, where there is one, puts the
    /// marker of subagents to the right on a preview with `room`.
    pub(super) fn lead(&self, room: &Room) -> f32 {
        self.machine
            .as_ref()
            .map_or(0.0, |named| room.lead(named.cols()))
    }

    /// Whether nothing is lost with the edge shared like this, where the
    /// line under the preview `said` so much before there were badges
    /// and has so much `left` on it now.
    ///
    /// The title is the first of it: a badge is there to leave the title
    /// more room, and a form that leaves it less is no form at all. Then
    /// everything the line said and the preview does not say must still
    /// be on the line. (What the percentage is of cannot be said there
    /// without the percentage.) Neither goes without saying: a line with
    /// less on it is not always one with more room for the rest.
    fn keeps(&self, said: Line, left: Line) -> bool {
        left.title >= said.title
            && (!said.rc || self.badge.rc || left.rc)
            && (!said.cap || self.badge.cap.is_some())
            && (!said.agents || matches!(self.agents, AgentsMark::Count(_)) || left.agents)
    }

    /// What the line under the preview is drawn from with the edge
    /// shared like this: the session's label, less what the preview
    /// says. (The number of subagents stays on it beside a marker that
    /// is only a dot.)
    ///
    /// `short` says that the line, as it was, had the state of a
    /// connection that is down on its chip without the word for it. It
    /// keeps that: the cells the badge frees are the title's, not for
    /// writing the word out.
    fn left(&self, text: &LabelText, short: bool) -> LabelText {
        let mut left = text.clone();
        if self.badge.rc {
            left.rc = false;
        }
        if self.badge.meter.is_some() {
            left.context = None;
            left.cap = None;
        }
        if matches!(self.agents, AgentsMark::Count(_)) {
            left.agents = 0;
        }
        if short && let Some((_, Some(doing), _)) = &mut left.chip {
            *doing = SHORT;
        }
        left
    }
}

/// What a session keeps of its preview's bottom edge from one frame to
/// the next: how the edge is shared, what that was worked out from (so
/// that it is worked out again only when that changes), and the badge's
/// picture.
#[derive(Default)]
pub(super) struct Kept {
    from: Option<(LabelText, Room, u16)>,
    row: Row,
    /// The badge's words and the plate under them, the same for the
    /// machine's name, and the size of cell the words were drawn in.
    drawn: Option<(Label, TileGpu)>,
    named: Option<(Label, TileGpu)>,
    cell: (u32, u32),
    /// The badge or the name may not be the one that is drawn.
    stale: bool,
}

impl Kept {
    /// See that the edge is shared as it should be for a session that
    /// has `text` to say, on a preview with `room` and a line of `cols`
    /// cells under it. Returns whether that had to be worked out again.
    pub(super) fn settle(&mut self, text: &LabelText, room: Room, cols: u16) -> bool {
        let same = |(was, in_room, wide): &(LabelText, Room, u16)| {
            was == text && *in_room == room && *wide == cols
        };
        if self.from.as_ref().is_some_and(same) {
            return false;
        }
        self.row = Row::fitting(text, usize::from(cols), &room);
        self.from = Some((text.clone(), room, cols));
        self.stale = true;
        true
    }

    /// How the edge is shared.
    pub(super) fn row(&self) -> &Row {
        &self.row
    }

    /// What the line under the preview is drawn from: `text`, the
    /// session's own, less what its preview says instead.
    pub(super) fn under<'a>(&'a self, text: &'a LabelText) -> &'a LabelText {
        self.row.line.as_ref().unwrap_or(text)
    }

    /// The room the edge was shared for.
    fn room(&self) -> Option<Room> {
        self.from.as_ref().map(|(_, room, _)| *room)
    }

    /// How far the name of the machine, where there is one, puts the
    /// marker of subagents to the right, in pixels of a settled preview.
    pub(super) fn lead(&self) -> f32 {
        self.room().map_or(0.0, |room| self.row.lead(&room))
    }

    /// Draw the badge's words and the machine's name, if they are not
    /// drawn as they are now, in cells the size of `grid`'s.
    pub(super) fn draw(
        &mut self,
        term: &mut TermRenderer,
        gpu: &Gpu,
        scene: &Scene,
        encoder: &mut wgpu::CommandEncoder,
        grid: Grid,
    ) {
        let cell = (grid.cell_w, grid.cell_h);
        if !self.stale && self.cell == cell {
            return;
        }
        (self.stale, self.cell) = (false, cell);
        let mut draw = |drawn: &mut Option<(Label, TileGpu)>,
                        said: Option<(Vec<Cell>, String, usize)>| {
            let Some((cells, key, cols)) = said else {
                *drawn = None;
                return;
            };
            let grid = Grid {
                cols: cols as u16,
                ..grid
            };
            let current =
                |(words, _): &(Label, TileGpu)| words.text == key && words.surface.grid() == grid;
            if !drawn.as_ref().is_some_and(current) {
                let words = note_label(term, gpu, scene, encoder, vec![cells], key, grid);
                *drawn = Some((words, scene.create_button(gpu)));
            }
        };
        let badge = &self.row.badge;
        let said = (!badge.is_empty()).then(|| (badge.cells(), badge.key(), badge.cols()));
        draw(&mut self.drawn, said);
        let named = self.row.machine.as_ref();
        draw(
            &mut self.named,
            named.map(|named| (named.cells(), named.key(), named.cols())),
        );
    }

    /// The pictures of the badge and the name have to be drawn again.
    pub(super) fn redraw(&mut self) {
        self.drawn = None;
        self.named = None;
        self.stale = true;
    }
}

impl Workspace {
    /// The room a session's preview has along its bottom edge, at the
    /// size the stack's previews are (or are about to be).
    pub(super) fn preview_room(&self, slot: &Slot) -> Room {
        let l = &self.layout;
        let cell = self.term.cell_metrics();
        let preview = Vec2::new(l.tile.0, l.tile.1) * l.stack_scale;
        let settled = Pose {
            scale: l.stack_scale,
            ..slot.motion.pose()
        };
        let popped = self
            .popped_sign_params(slot, settled)
            .map_or(0.0, |(_, sign)| sign.size.y);
        let unlinked = slot
            .unlinked()
            .map_or(0.0, |_| unlinked_place(preview, None, self.scale).1);
        let text = Vec2::new(cell.width as f32, cell.height as f32) * AGENTS_MARK_SCALE;
        // (The band is a line of the same text, as far from the top of
        // the preview as the badge is from its bottom.)
        let band = slot
            .billed()
            .filter(|billed| !billed.mark().is_empty())
            .map_or(0.0, |_| AgentsMark::margin(preview, self.scale) + text.y);
        Room {
            preview,
            showing: self.preview_showing(slot.session.id),
            cell: text,
            button: self.close_reach(),
            scale: self.scale,
            middle: popped.max(unlinked),
            band,
            hint: self.hint_over(slot, preview),
        }
    }

    /// The part of a preview of `preview` pixels that the markers at the
    /// edges of a scrolled stack lie over, on the preview's own terms.
    ///
    /// Each marker is taken to go on past its edge, over all that is out
    /// of sight there: a preview that comes into view under it gets its
    /// badge once it is clear, and not on its way in as well. And it is
    /// where the preview is now and where it is going, together: a preview
    /// that slides out from under a marker is not given its badge until it
    /// is out, and one that slides under it gives the badge up at once.
    /// So while the stack scrolls one way, a preview's badge comes or goes
    /// once at most. (What lies over the whole preview is the same from
    /// one frame to the next, and its edge is worked out again only for
    /// the few that a marker's edge crosses.)
    fn hint_over(&self, slot: &Slot, preview: Vec2) -> Option<Rect> {
        let l = &self.layout;
        let poses = [slot.motion.pose(), slot.motion.target()];
        let mut over: Option<Rect> = None;
        for edge in 0..self.scroll.marks.len() {
            let Some((_, params)) = self.edge_mark_params(edge) else {
                continue;
            };
            let half = params.size / 2.0;
            let (mut min, mut max) = (
                params.center.truncate() - half,
                params.center.truncate() + half,
            );
            if edge == 0 {
                min.y = f32::NEG_INFINITY;
            } else {
                max.y = f32::INFINITY;
            }
            for pose in poses {
                // From the window's terms to the preview's, at the size the
                // stack's previews are.
                let by = l.stack_scale / pose.scale.max(0.001);
                let middle = Vec2::new(pose.x, pose.y);
                let at = |point: Vec2| {
                    ((point - middle) * by + preview / 2.0).clamp(Vec2::ZERO, preview)
                };
                let (lo, hi) = (at(min), at(max));
                if lo.x >= hi.x || lo.y >= hi.y {
                    continue;
                }
                over = Some(over.map_or(Rect { min: lo, max: hi }, |was| Rect {
                    min: was.min.min(lo),
                    max: was.max.max(hi),
                }));
            }
        }
        over
    }

    /// The buttons that appear on a preview of `preview` pixels while the
    /// pointer is over it, each as a rectangle on the preview: the close
    /// button and the one that takes the session out, where and as large
    /// as `popout::preview_buttons` puts them for a preview that size
    /// (the rule their drawing and their pressing go by too).
    pub(super) fn preview_buttons(&self, preview: Vec2) -> Vec<Rect> {
        crate::popout::preview_buttons((preview.x, preview.y), self.scale)
            .rects()
            .into_iter()
            .flatten()
            .map(|(left, top, width, height)| Rect {
                min: Vec2::new(left, top),
                max: Vec2::new(left + width, top + height),
            })
            .collect()
    }

    /// How far a preview at `pose` is set back, and with it whatever is
    /// written on it: its marker of subagents and its badge.
    pub(super) fn preview_dim(&self, slot: &Slot, pose: Pose) -> f32 {
        self.tile_params(slot, pose, false).dim
    }

    /// Where a session's badge goes: inside its preview's bottom-right
    /// corner, as far in as the marker of subagents is in the other, and
    /// set back as the preview is. Its plate, and over that its words.
    /// Nothing while the pointer is over a preview whose buttons would
    /// reach it.
    pub(super) fn badge_params<'a>(
        &self,
        slot: &'a Slot,
        pose: Pose,
    ) -> Option<[(&'a TileGpu, TileParams); 2]> {
        let kept = &slot.badge;
        let drawn = kept.drawn.as_ref()?;
        let room = kept.room()?;
        let cols = kept.row.badge.cols();
        if self.pointed_at(slot) && room.makes_way(cols, &self.preview_buttons(room.preview)) {
            return None;
        }
        let (face, edge) = (AGENTS_FACE, BADGE_EDGE);
        Some(self.on_edge(slot, pose, &room, drawn, cols, false, face, edge))
    }

    /// Where the name of the machine a session is on goes, on its
    /// preview: inside the bottom-left corner, as far in as the badge is
    /// in the other, on the colour of the machine's chip (whose edge is
    /// the same colour: the chip has none of its own), and set back as
    /// the preview is. Nothing while the pointer is over a preview whose
    /// buttons would reach it, as with the badge.
    pub(super) fn name_params<'a>(
        &self,
        slot: &'a Slot,
        pose: Pose,
    ) -> Option<[(&'a TileGpu, TileParams); 2]> {
        let kept = &slot.badge;
        let drawn = kept.named.as_ref()?;
        let room = kept.room()?;
        let named = kept.row.machine.as_ref()?;
        if self.name_makes_way(slot) {
            return None;
        }
        let cols = named.cols();
        let [r, g, b] = named.color.map(|c| f32::from(c) / 255.0);
        let edge = [r, g, b, 1.0];
        Some(self.on_edge(slot, pose, &room, drawn, cols, true, named.color, edge))
    }

    /// Whether the name of the machine on a session's preview is out of
    /// sight for now: the pointer is over the preview, and one of the
    /// buttons that brings up would reach the name.
    fn name_makes_way(&self, slot: &Slot) -> bool {
        let kept = &slot.badge;
        let (Some(room), Some(named)) = (kept.room(), kept.row.machine.as_ref()) else {
            return false;
        };
        self.pointed_at(slot)
            && room.name_makes_way(named.cols(), &self.preview_buttons(room.preview))
    }

    /// How far the name of the machine puts the marker of subagents to the
    /// right on a session's preview: nothing while the name is out of
    /// sight for the buttons, so that the marker is not left beside a gap.
    /// (In its corner it is clear of the close button wherever it was
    /// beside the name: the button's rule is only of how far right it
    /// reaches, and how high.)
    pub(super) fn marker_lead(&self, slot: &Slot) -> f32 {
        if self.name_makes_way(slot) {
            0.0
        } else {
            slot.badge.lead()
        }
    }

    /// Whether the pointer is over a session's preview, or over either of
    /// its buttons: the buttons show for all three.
    fn pointed_at(&self, slot: &Slot) -> bool {
        let id = slot.session.id;
        matches!(
            self.hover,
            Hover::Stack(on) | Hover::StackClose(on) | Hover::StackPop(on) if on == id
        )
    }

    /// A plate with words on it, `cols` cells of them, in a bottom
    /// corner of a session's preview at `pose` with `room` (the left
    /// corner, or the right), on `face` with an edge of `edge`: the
    /// plate, and over it the words.
    #[allow(clippy::too_many_arguments)]
    fn on_edge<'a>(
        &self,
        slot: &Slot,
        pose: Pose,
        room: &Room,
        (words, plate): &'a (Label, TileGpu),
        cols: usize,
        left: bool,
        face: [u8; 3],
        edge: [f32; 4],
    ) -> [(&'a TileGpu, TileParams); 2] {
        let l = &self.layout;
        // (Like the marker, it shrinks with a preview on its way to a
        // smaller size.)
        let shrink = (pose.scale / l.stack_scale.max(0.001)).min(1.0);
        let size = Vec2::new(room.plate(cols), room.cell.y);
        let text = Vec2::new(words.surface.width() as f32, words.surface.height() as f32)
            * AGENTS_MARK_SCALE;
        let half = Vec2::new(l.tile.0, l.tile.1) * pose.scale / 2.0;
        let offset = AgentsMark::offset(room.preview, room.showing, size, self.scale) * shrink;
        let centre = if left {
            Vec2::new(pose.x - half.x + offset.x, pose.y + half.y - offset.y)
        } else {
            Vec2::new(pose.x, pose.y) + half - offset
        };
        let centre = centre.round().extend(pose.z);
        let dim = self.preview_dim(slot, pose);
        let [r, g, b] = face.map(|c| f32::from(c) / 255.0);
        [
            (
                plate,
                TileParams {
                    radius: size.y * shrink / 2.0,
                    border_color: edge,
                    border_width: self.scale.max(1.0),
                    icon: Icon::Blank,
                    fill: [r, g, b, 1.0],
                    dim,
                    ..TileParams::plain(centre, size * shrink)
                },
            ),
            (
                &words.tile,
                TileParams {
                    dim,
                    ..TileParams::plain(centre, text * shrink)
                },
            ),
        ]
    }

    /// For a test's dump: how large each preview is, where its middle is,
    /// what it says along its bottom edge (the machine's name, the badge
    /// and the marker) and what the line under it says.
    pub(super) fn describe_badges(&self) -> Vec<String> {
        self.stack
            .iter()
            .filter_map(|&id| self.slot(id))
            .map(|slot| {
                let kept = &slot.badge;
                let agents = match &kept.row.agents {
                    AgentsMark::Count(text) => text.trim().to_owned(),
                    AgentsMark::Dot => "dot".to_owned(),
                    AgentsMark::None => "none".to_owned(),
                };
                let (preview, cols) = kept
                    .from
                    .as_ref()
                    .map_or((Vec2::ZERO, 0), |(_, room, cols)| (room.preview, *cols));
                let text = slot.label_text();
                let under: String = label_rows(kept.under(&text), usize::from(cols), true)
                    .iter()
                    .flatten()
                    .fold(String::new(), |mut line, cell| {
                        while line.chars().count() < usize::from(cell.x) {
                            line.push(' ');
                        }
                        if let CellText::Char(c) = cell.text {
                            line.push(c);
                        }
                        line
                    });
                let at = slot.motion.pose();
                format!(
                    "session {}: preview={:.0}x{:.0} at={:.0},{:.0} name={:?} badge={:?} agents_mark={agents:?} under={under:?}",
                    slot.session.id,
                    preview.x,
                    preview.y,
                    at.x,
                    at.y,
                    kept.row.machine.as_ref().map_or("", |named| named.name.as_str()),
                    kept.row.badge.said(),
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{cap::Cap, font::CellMetrics};

    /// The room of a preview on a screen with two pixels to the point, in
    /// the app's usual text: a cell of the badge is 12.8 pixels by 24.
    fn room(preview: Vec2) -> Room {
        scaled(preview, 2.0)
    }

    /// The same on a screen of another scale.
    fn scaled(preview: Vec2, scale: f32) -> Room {
        let k = scale / 2.0;
        Room {
            preview,
            showing: preview.y,
            cell: Vec2::new(16.0, 30.0) * AGENTS_MARK_SCALE * k,
            button: 50.0 * k,
            scale,
            middle: 0.0,
            band: 0.0,
            hint: None,
        }
    }

    /// The label of a session with this much to say of itself.
    fn label(rc: bool, context: Option<u8>, cap: Option<Cap>, agents: usize) -> LabelText {
        LabelText {
            chip: None,
            name: "storefront".into(),
            lead: String::new(),
            title: Some("Fix cart total rounding".into()),
            problem: false,
            context,
            cap,
            details: vec!["Opus 4.5 · high".into(), "Opus 4.5".into()],
            paid: None,
            unsigned: false,
            rc,
            agents,
            unread: false,
        }
    }

    /// Remote control on, 37% of 500k, and so many subagents.
    fn full(agents: usize) -> LabelText {
        label(true, Some(37), Some(Cap::Exact(500_000)), agents)
    }

    /// How the edge of a preview is shared where the line under it is a
    /// single cell, which has never had room to say any of this: what
    /// fits on the preview is all that decides.
    fn fit(text: &LabelText, room: &Room) -> Row {
        Row::fitting(text, 1, room)
    }

    /// What the marker says.
    fn mark(row: &Row) -> &str {
        match &row.agents {
            AgentsMark::Count(text) => text,
            AgentsMark::Dot => "dot",
            AgentsMark::None => "",
        }
    }

    /// How large the marker is.
    fn mark_size(row: &Row, room: &Room) -> Vec2 {
        match &row.agents {
            AgentsMark::Count(text) => {
                Vec2::new(text.chars().count() as f32 * room.cell.x, room.cell.y)
            }
            AgentsMark::Dot => Vec2::splat(AgentsMark::dot(room.preview, room.showing, room.scale)),
            AgentsMark::None => Vec2::ZERO,
        }
    }

    /// The marker as it was before there were badges: the rule it had.
    fn marker_as_it_was(agents: usize, room: &Room) -> AgentsMark {
        AgentsMark::fitting(
            agents,
            room.preview,
            room.showing,
            room.cell,
            room.button,
            room.scale,
        )
    }

    /// A line of a label as it reads, blank cells as spaces, with no two
    /// cells in one place and none past `cols`.
    fn line(text: &LabelText, cols: usize) -> String {
        let rows = label_rows(text, cols, true);
        assert_eq!(rows.len(), 1);
        let mut cells: Vec<&Cell> = rows[0].iter().collect();
        cells.sort_by_key(|cell| cell.x);
        let mut line = String::new();
        for cell in cells {
            let x = usize::from(cell.x);
            assert!(x < cols && x >= line.chars().count(), "{cols}: {line:?}");
            while line.chars().count() < x {
                line.push(' ');
            }
            line.push(match cell.text {
                CellText::Char(c) => c,
                _ => ' ',
            });
        }
        line.trim_end().to_owned()
    }

    /// How many characters of a session's title the line under its
    /// preview shows, from the first, where that line is drawn from
    /// `under` in `cols` cells. Read off the line as it reads (after the
    /// chip of a connection that is down, the longest beginning of the
    /// title that is there), not as the badge works it out.
    fn title_shown(text: &LabelText, under: &LabelText, cols: usize) -> usize {
        let line = line(under, cols);
        let mut rest = line.as_str();
        if matches!(text.chip, Some((_, Some(_), _))) {
            let chip = [" reconnecting ", " connecting ", " … "]
                .into_iter()
                .find_map(|chip| rest.strip_prefix(chip));
            rest = chip.map_or("", |rest| rest.strip_prefix(' ').unwrap_or(rest));
        }
        let title: Vec<char> = match &text.title {
            Some(title) => title.chars().collect(),
            None => text.name.chars().collect(),
        };
        (0..=title.len())
            .rev()
            .find(|n| rest.starts_with(&title[..*n].iter().collect::<String>()))
            .unwrap_or(0)
    }

    /// What a preview and the line under it say between them: the
    /// percentage, the mark of remote control, what the percentage is of,
    /// the marker of subagents, and their number.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct Shown {
        meter: bool,
        rc: bool,
        cap: bool,
        marker: bool,
        count: bool,
    }

    impl Shown {
        /// What `row` and a line of `cols` cells drawn from `under` show
        /// of the session `text` is of.
        fn of(text: &LabelText, row: &Row, under: &LabelText, cols: usize) -> Self {
            let cells = label_rows(under, cols, true).remove(0);
            let line = line(under, cols);
            let meter = text.meter().map(|(meter, _)| meter);
            Self {
                meter: row.badge.meter.is_some() || meter.is_some_and(|m| line.contains(&m)),
                rc: row.badge.rc || cells.iter().any(|cell| cell.fg == RC_COLOR),
                cap: row.badge.cap.is_some() || cells.iter().any(|cell| cell.fg == CAP_COLOR),
                marker: row.agents != AgentsMark::None,
                count: matches!(row.agents, AgentsMark::Count(_)) || line.contains("agent"),
            }
        }

        /// What was shown before there were badges: the marker by its own
        /// rule, and the session's whole label under the preview.
        fn as_it_was(text: &LabelText, room: &Room, cols: usize) -> Self {
            let row = Row {
                agents: marker_as_it_was(text.agents, room),
                ..Row::default()
            };
            Self::of(text, &row, text, cols)
        }

        /// Whether this leaves out nothing that `was` shown. (A marker
        /// that has become a dot beside a badge no longer says how many:
        /// that is how the two share the edge, and is not counted.)
        fn loses_nothing_of(self, was: Self) -> bool {
            (self.meter || !was.meter)
                && (self.rc || !was.rc)
                && (self.cap || !was.cap)
                && (self.marker || !was.marker)
        }
    }

    /// What a preview `height` pixels high says along its bottom edge as
    /// it narrows from 400 pixels to one: each thing it says in turn (the
    /// marker, the badge), with the narrowest preview that says it.
    fn narrowing(text: &LabelText, height: f32) -> Vec<(String, String, u32)> {
        let mut steps: Vec<(String, String, u32)> = Vec::new();
        for width in (1..=400).rev() {
            let row = fit(text, &room(Vec2::new(width as f32, height)));
            let now = (mark(&row).to_owned(), row.badge.said());
            match steps.last_mut() {
                Some(step) if (&step.0, &step.1) == (&now.0, &now.1) => step.2 = width,
                _ => steps.push((now.0, now.1, width)),
            }
        }
        steps
    }

    fn steps(expected: &[(&str, &str, u32)]) -> Vec<(String, String, u32)> {
        expected
            .iter()
            .map(|(mark, badge, width)| ((*mark).to_owned(), (*badge).to_owned(), *width))
            .collect()
    }

    const CAPS: [Option<Cap>; 4] = [
        None,
        Some(Cap::Exact(200_000)),
        Some(Cap::Exact(1_000_000)),
        Some(Cap::About(970_000)),
    ];

    #[test]
    fn the_badge_says_remote_control_the_percentage_and_what_it_is_of_in_their_colours() {
        let wide = room(Vec2::new(312.0, 208.0));
        let row = fit(&full(0), &wide);
        assert_eq!(row.badge.said(), "RC 37%·500k");
        assert_eq!(row.agents, AgentsMark::None);
        let cells = row.badge.cells();
        let color = |c: char| {
            let cell = cells.iter().find(|cell| cell.text == CellText::Char(c));
            cell.map(|cell| (cell.fg, cell.flags & cell_flags::BOLD != 0))
        };
        // The mark is green, as above a window, and the percentage in the
        // colour it has there; what it is of is quieter, and not in bold.
        assert_eq!(color('R'), Some((RC_COLOR, true)));
        assert_eq!(color('C'), Some((RC_COLOR, true)));
        assert_eq!(color('3'), Some((TITLE_COLOR, true)));
        assert_eq!(color('%'), Some((TITLE_COLOR, true)));
        assert_eq!(color('·'), Some((CAP_COLOR, false)));
        assert_eq!(color('k'), Some((CAP_COLOR, false)));
        // The words alone, each in its place and none twice: the plate
        // they are read on is under them, half a cell wider at each end.
        assert!(cells.iter().all(|cell| cell.bg.is_none()));
        let places: Vec<u16> = cells.iter().map(|cell| cell.x).collect();
        assert_eq!(places, [0, 1, 3, 4, 5, 6, 7, 8, 9, 10]);
        assert_eq!(row.badge.cols(), 11);
        for (rc, context, cap) in [
            (true, Some(100), Some(Cap::About(1_250_000))),
            (true, Some(5), None),
            (true, None, Some(Cap::Exact(200_000))),
            (false, Some(37), Some(Cap::Exact(1_000_000))),
            (false, Some(37), None),
            (false, None, None),
        ] {
            let badge = fit(&label(rc, context, cap, 0), &wide).badge;
            assert_eq!(badge.cols(), badge.said().chars().count(), "{badge:?}");
        }
        assert_eq!(wide.plate(11), 12.0 * 12.8);
        // Getting full, and nearly full: the percentage warns as it does
        // above a window, and nothing else changes colour.
        for (used, warns) in [
            (69, TITLE_COLOR),
            (70, METER_HIGH),
            (89, METER_HIGH),
            (90, METER_FULL),
        ] {
            let reading = label(true, Some(used), Some(Cap::Exact(500_000)), 0);
            let cells = fit(&reading, &wide).badge.cells();
            let fg = |c: char| {
                let cell = cells.iter().find(|cell| cell.text == CellText::Char(c));
                cell.map(|cell| cell.fg)
            };
            assert_eq!(fg('%'), Some(warns), "{used}");
            assert_eq!((fg('R'), fg('k')), (Some(RC_COLOR), Some(CAP_COLOR)));
        }
        // A cap that was worked out keeps its mark; one that is not known
        // is not said; and with remote control off there is no mark of it.
        let about = label(false, Some(74), Some(Cap::About(970_000)), 0);
        assert_eq!(fit(&about, &wide).badge.said(), "74%·~970k");
        let unknown = label(true, Some(5), None, 0);
        assert_eq!(fit(&unknown, &wide).badge.said(), "RC 5%");
        // Before the first report there is no percentage: the mark alone.
        let unmeasured = label(true, None, Some(Cap::Exact(500_000)), 0);
        assert_eq!(fit(&unmeasured, &wide).badge.said(), "RC");
    }

    #[test]
    fn a_session_with_nothing_to_say_on_its_preview_is_as_it_was() {
        // A plain shell, or Claude Code before its first report.
        let shell = LabelText {
            lead: "shell".into(),
            title: None,
            details: Vec::new(),
            ..label(false, None, None, 0)
        };
        for cols in 1..=40 {
            let row = Row::fitting(&shell, cols, &room(Vec2::new(312.0, 208.0)));
            assert_eq!((row.clone(), row.line.clone()), (Row::default(), None));
        }
        for agents in [0, 1, 3, 12, 64] {
            let text = label(false, None, None, agents);
            for step in 1..=200 {
                let room = room(Vec2::new(312.0, 208.0) * (step as f32 / 200.0));
                let row = Row::fitting(&text, 19, &room);
                assert!(row.badge.is_empty() && row.badge.cells().is_empty());
                assert_eq!(row.agents, marker_as_it_was(agents, &room), "{room:?}");
                assert_eq!(row.line.clone(), None);
            }
        }
    }

    #[test]
    fn a_narrowing_preview_gives_up_the_size_then_remote_control_and_the_percentage_last() {
        // With no subagents: the badge alone, at the preview's own width.
        // Its plate is its words and a cell more, ten pixels from each
        // side of the preview.
        assert_eq!(
            narrowing(&full(0), 150.0),
            steps(&[
                ("", "RC 37%·500k", 174),
                ("", "RC 37%", 110),
                ("", "37%", 72),
                ("", "", 1),
            ])
        );
        // A cap that takes more cells goes sooner, and a short one later.
        let about = label(true, Some(37), Some(Cap::About(970_000)), 0);
        assert_eq!(
            narrowing(&about, 150.0)[0],
            (String::new(), "RC 37%·~970k".into(), 187)
        );
        let million = label(true, Some(37), Some(Cap::Exact(1_000_000)), 0);
        assert_eq!(
            narrowing(&million, 150.0)[0],
            (String::new(), "RC 37%·1M".into(), 148)
        );
        // With remote control off there is one thing fewer to give up.
        assert_eq!(
            narrowing(
                &label(false, Some(100), Some(Cap::Exact(200_000)), 0),
                150.0
            ),
            steps(&[("", "100%·200k", 148), ("", "100%", 84), ("", "", 1)])
        );
        // And the mark by itself, before the first report, is there or not.
        assert_eq!(
            narrowing(&label(true, None, None, 0), 150.0),
            steps(&[("", "RC", 59), ("", "", 1)])
        );
    }

    #[test]
    fn the_marker_and_the_badge_give_way_to_each_other_in_turn() {
        // The marker says the number alone before the badge gives up what
        // the percentage is of; the badge gives that up before the marker
        // becomes a dot. A preview with a marker had one before there
        // were badges, so its dot stays, and it is the mark of remote
        // control that goes. Under 98 pixels there is no room for a badge
        // and a dot: the preview has no badge, and its marker is what it
        // is alone (and its line what it was: see the tests below).
        assert_eq!(
            narrowing(&full(3), 150.0),
            steps(&[
                (" 3 agents ", "RC 37%·500k", 312),
                (" 3 ", "RC 37%·500k", 223),
                (" 3 ", "RC 37%", 158),
                ("dot", "RC 37%", 136),
                ("dot", "37%", 98),
                (" 3 ", "", 59),
                ("dot", "", 36),
                ("", "", 1),
            ])
        );
        // With no cap to say, the marker keeps its words as long as they
        // fit beside the rest.
        assert_eq!(
            narrowing(&label(true, Some(37), None, 3), 150.0),
            steps(&[
                (" 3 agents ", "RC 37%", 248),
                (" 3 ", "RC 37%", 158),
                ("dot", "RC 37%", 136),
                ("dot", "37%", 98),
                (" 3 ", "", 59),
                ("dot", "", 36),
                ("", "", 1),
            ])
        );
        // The mark of remote control with nothing else to say.
        assert_eq!(
            narrowing(&label(true, None, None, 3), 150.0),
            steps(&[
                (" 3 agents ", "RC", 197),
                (" 3 ", "RC", 107),
                ("dot", "RC", 85),
                (" 3 ", "", 59),
                ("dot", "", 36),
                ("", "", 1),
            ])
        );
    }

    #[test]
    fn remote_control_outlasts_the_dot_on_a_preview_that_had_no_marker() {
        // The order: the dot goes before the mark of remote control. A
        // marker is never taken off a preview that had one, though, and
        // with the buttons the size they are every preview with room for
        // `RC 37%` had at least a dot. So this is a preview whose close
        // button reaches so far that it has never had a marker: there,
        // the mark is kept, and nothing is lost.
        let reading = full(3);
        let reached = |width: f32| Room {
            button: 140.0,
            ..room(Vec2::new(width, 150.0))
        };
        for width in [110.0, 120.0, 135.0] {
            let room = reached(width);
            assert_eq!(marker_as_it_was(3, &room), AgentsMark::None);
            let row = fit(&reading, &room);
            assert_eq!((mark(&row), row.badge.said().as_str()), ("", "RC 37%"));
        }
        // The same preview with the button as it is has a dot to keep,
        // and gives up the mark for it.
        let row = fit(&reading, &room(Vec2::new(120.0, 150.0)));
        assert_eq!((mark(&row), row.badge.said().as_str()), ("dot", "37%"));
        // In the table, the mark goes only after the dot has.
        let first = |wanted: fn(&Form) -> bool| ORDER.iter().position(wanted);
        let dot_gone = first(|form| form.1 == NOTHING);
        let mark_gone = first(|form| form.0 == Says::Meter);
        assert!(dot_gone < mark_gone, "{dot_gone:?} {mark_gone:?}");
        // And the percentage alone is the last line of it.
        assert_eq!(ORDER[ORDER.len() - 1].0, Says::Meter);
    }

    #[test]
    fn nothing_on_a_preview_is_cut_short_or_touches_anything_else_there() {
        let mut seen = 0;
        for (scale, rc, context, cap, agents) in [2.0f32, 1.0]
            .into_iter()
            .flat_map(|scale| [true, false].map(|rc| (scale, rc)))
            .flat_map(|(scale, rc)| [Some(5u8), Some(37), Some(100), None].map(|c| (scale, rc, c)))
            .flat_map(|(scale, rc, c)| CAPS.map(|cap| (scale, rc, c, cap)))
            .flat_map(|(scale, rc, c, cap)| [0, 1, 3, 12, 64].map(|n| (scale, rc, c, cap, n)))
        {
            let reading = label(rc, context, cap, agents);
            // Every form the badge may take: whole, without what the
            // percentage is of, and without the mark as well.
            let whole = fit(&reading, &scaled(Vec2::new(2000.0, 600.0), scale));
            assert_eq!(
                mark(&whole).trim(),
                if agents > 0 {
                    agents_text(agents)
                } else {
                    String::new()
                }
            );
            let mut forms = vec![whole.badge.clone(), Badge::default()];
            forms.push(Badge {
                cap: None,
                ..whole.badge.clone()
            });
            if context.is_some() {
                forms.push(Badge {
                    cap: None,
                    rc: false,
                    ..whole.badge.clone()
                });
            }
            // As it narrows at one height (as when the stack goes to two
            // in a row), and as it shrinks with its shape kept: as wide
            // as it is high and wider, and tall and narrow, as beside two
            // windows.
            let k = scale / 2.0;
            let shapes: [(f32, f32); 6] = [
                (0.0, 150.0),
                (0.0, 95.0),
                (0.0, 75.0),
                (0.66, 0.0),
                (0.45, 0.0),
                (1.34, 0.0),
            ];
            for (aspect, height) in shapes {
                for width in (1..=440).rev() {
                    let width = width as f32 * k;
                    let preview = Vec2::new(
                        width,
                        if aspect > 0.0 {
                            width * aspect
                        } else {
                            height * k
                        },
                    );
                    let room = scaled(preview, scale);
                    let row = fit(&reading, &room);
                    let what = format!(
                        "{preview} at {scale}: {:?} {:?}",
                        mark(&row),
                        row.badge.said()
                    );
                    seen += 1;
                    // Whole, or not there.
                    assert!(forms.contains(&row.badge), "{what}");
                    // Inside the preview by the margin, in its lower half.
                    let margin = room.margin();
                    let marker = mark_size(&row, &room);
                    assert!(
                        marker.x == 0.0 || marker.x + 2.0 * margin <= preview.x,
                        "{what}"
                    );
                    let badge = (!row.badge.is_empty()).then(|| {
                        let rect = room.badge_rect(row.badge.cols());
                        assert!(rect.min.x >= margin, "{what}");
                        assert!((rect.max.x - (preview.x - margin)).abs() < 0.01, "{what}");
                        assert!(rect.max.y <= preview.y - margin + 0.01, "{what}");
                        assert!(rect.min.y >= preview.y / 2.0 - margin, "{what}");
                        assert!(margin > 0.0 && room.cell.y <= preview.y / 2.0, "{what}");
                        // Its words in the middle of its plate, half a
                        // cell from each end.
                        let words = row.badge.cols() as f32 * room.cell.x;
                        let plate = rect.max.x - rect.min.x;
                        assert!((plate - (words + room.cell.x)).abs() < 0.01, "{what}");
                        rect
                    });
                    // The marker under the close button's reach, or to
                    // the left of it.
                    if marker.x > 0.0 {
                        let below = preview.y - margin - marker.y >= room.button;
                        let beside = margin + marker.x <= preview.x - room.button;
                        assert!(below || beside, "{what}");
                        assert!(marker.y <= preview.y / 2.0, "{what}");
                        // No fuller than it is with the edge to itself.
                        let alone = marker_as_it_was(agents, &room);
                        assert!(fullness(&row.agents) <= fullness(&alone), "{what}");
                    }
                    // The two never nearer each other than that margin.
                    if let Some(badge) = badge
                        && marker.x > 0.0
                    {
                        assert!(badge.min.x - (margin + marker.x) >= margin, "{what}");
                    }
                    // The order things go in.
                    let full = fullness(&row.agents);
                    let b = &row.badge;
                    if agents > 0 && !b.is_empty() {
                        assert!(b.cap.is_none() || full >= NUMBER, "{what}");
                        assert!(full < WORDS || *b == whole.badge, "{what}");
                    }
                    assert!(b.cap.is_none() || b.rc == rc, "{what}");
                    // A badge is never without the percentage, if there
                    // is one.
                    assert!(
                        context.is_none() || b.is_empty() || b.meter.is_some(),
                        "{what}"
                    );
                    // With no badge, the marker is what it is alone.
                    if b.is_empty() {
                        assert_eq!(row.agents, marker_as_it_was(agents, &room), "{what}");
                    }
                }
            }
        }
        assert!(seen > 100_000);
    }

    /// The sizes of preview, the widths of line and the sessions that the
    /// two tests below go through: widths of preview from 440 pixels
    /// to one at several heights and shapes (low and wide, and tall and
    /// narrow as beside two windows), with lines of one cell to forty
    /// under each (a line is as wide as its preview's place in the stack,
    /// which beside two windows is much wider than the preview).
    fn everywhere(step: usize, mut check: impl FnMut(&LabelText, &Room, usize)) {
        let paid = Some((" API $1.25 ".to_owned(), " $1.25 ".to_owned()));
        let mut texts = Vec::new();
        for rc in [true, false] {
            for context in [None, Some(5u8), Some(74), Some(100)] {
                for cap in [None, Some(Cap::Exact(200_000)), Some(Cap::About(970_000))] {
                    for agents in [0, 3, 12] {
                        texts.push(label(rc, context, cap, agents));
                    }
                }
                // Paid for, on another machine with its connection down,
                // with a short title, and with none.
                let text = label(rc, context, Some(Cap::Exact(500_000)), 3);
                texts.push(LabelText {
                    paid: paid.clone(),
                    ..text.clone()
                });
                // On another machine with its connection down, being made
                // for the first time or again: with its own title, and
                // with the reason in the title's place.
                for doing in ["connecting", "reconnecting"] {
                    for agents in [0, 3] {
                        let down = LabelText {
                            chip: Some(("mini".to_owned(), Some(doing), CHIP_OFFLINE)),
                            agents,
                            ..text.clone()
                        };
                        texts.push(LabelText {
                            title: Some("no machine of that name was found".into()),
                            problem: true,
                            ..down.clone()
                        });
                        texts.push(down);
                    }
                }
                // On another machine that is reached: its name on the
                // preview, where there is room, and nothing under it.
                for agents in [0, 3] {
                    texts.push(LabelText {
                        chip: Some(("studio".to_owned(), None, CHIP_REMOTE)),
                        agents,
                        ..text.clone()
                    });
                }
                // The same with a short title, which leaves the line room
                // for the percentage and what it is of, and without the
                // latter.
                for cap in [Some(Cap::Exact(500_000)), None] {
                    texts.push(LabelText {
                        chip: Some(("renderbox".to_owned(), None, CHIP_REMOTE)),
                        title: Some("Fix it".into()),
                        cap,
                        agents: 0,
                        ..text.clone()
                    });
                }
                texts.push(LabelText {
                    title: Some("Fix it".into()),
                    ..text.clone()
                });
                texts.push(LabelText {
                    title: None,
                    ..text
                });
            }
        }
        let shapes: [(f32, f32); 5] = [
            (0.0, 150.0),
            (0.0, 102.0),
            (0.0, 60.0),
            (0.66, 0.0),
            (1.34, 0.0),
        ];
        for text in &texts {
            for (aspect, height) in shapes {
                for width in (1..=440).rev().step_by(step) {
                    let width = width as f32;
                    let high = if aspect > 0.0 { width * aspect } else { height };
                    let room = room(Vec2::new(width, high));
                    for cols in (4..=26).chain([1, 30, 40]) {
                        check(text, &room, cols);
                    }
                }
            }
        }
    }

    #[test]
    fn the_name_is_kept_wherever_it_fits_by_itself_and_the_line_says_the_percentage() {
        let (mut kept, mut with_cap) = (0, 0);
        everywhere(7, |text, room, cols| {
            let Some(named) = Named::of(text) else {
                return;
            };
            // (With no marker to make room for, and no sign or band.)
            if text.agents > 0 || !room.holds(named.cols()) {
                return;
            }
            // Read off the line as it was: the percentage at its end, or
            // followed by what it is of.
            let said = line(text, cols);
            let shows = |end: String| said.ends_with(&format!(" {end}"));
            let meter = text.meter().map(|(meter, _)| meter);
            let cap = meter
                .clone()
                .zip(text.cap_words())
                .is_some_and(|(meter, cap)| shows(format!("{meter}{cap}")));
            if !meter.is_none_or(|meter| cap || shows(meter)) {
                return;
            }
            let row = Row::fitting(text, cols, room);
            assert_eq!(
                row.machine.as_ref(),
                Some(&named),
                "{} in {cols} cells: {said:?}",
                room.preview
            );
            kept += 1;
            with_cap += usize::from(cap);
        });
        assert!(kept > 10_000 && with_cap > 1_000, "{kept} {with_cap}");
    }

    #[test]
    fn nothing_that_was_said_before_there_were_badges_goes_unsaid() {
        let (mut seen, mut badges) = (0, 0);
        everywhere(11, |text, room, cols| {
            let row = Row::fitting(text, cols, room);
            let under = row.line.clone();
            let now = Shown::of(text, &row, under.as_ref().unwrap_or(text), cols);
            let was = Shown::as_it_was(text, room, cols);
            // (Put into words only when something is wrong.)
            let what = || {
                format!(
                    "{} in {cols} cells: {:?} {:?} over {:?}; before, {:?}",
                    room.preview,
                    mark(&row),
                    row.badge.said(),
                    line(under.as_ref().unwrap_or(text), cols),
                    line(text, cols),
                )
            };
            assert!(now.loses_nothing_of(was), "{}\n{now:?}\n{was:?}", what());
            // The title has at least the room it had: as many of its
            // characters are shown as before, or more.
            let titled = title_shown(text, under.as_ref().unwrap_or(text), cols);
            assert!(titled >= title_shown(text, text, cols), "{}", what());
            // The number of subagents, where the line had room for it in
            // words, is still said there or by the marker.
            let said = line(text, cols).contains("agent");
            assert!(!said || now.count, "{}", what());
            // Nothing is said twice: not on the preview and under it.
            if let Some(under) = &under {
                let line = line(under, cols);
                let meter = text.meter().map(|(meter, _)| meter);
                assert!(!meter.is_some_and(|m| line.contains(&m)), "{}", what());
                assert!(!row.badge.rc || !line.contains(RC_MARK), "{}", what());
                badges += 1;
            }
            seen += 1;
        });
        assert!(seen > 800_000 && badges > 200_000, "{seen} {badges}");
    }

    #[test]
    fn with_no_badge_on_its_preview_a_session_is_drawn_as_it_always_was() {
        let (mut seen, mut bare, mut named) = (0, 0, 0);
        everywhere(17, |text, room, cols| {
            let mut kept = Kept::default();
            kept.settle(text, *room, cols as u16);
            seen += 1;
            if !kept.row().badge.is_empty() {
                return;
            }
            // The line under the preview drawn from the session's own
            // label, by the rule that had: cell for cell what it was.
            assert!(std::ptr::eq(kept.under(text), text));
            assert_eq!(
                label_rows(kept.under(text), cols, true),
                label_rows(text, cols, true)
            );
            let alone = marker_as_it_was(text.agents, room);
            if kept.row().machine.is_some() {
                // Beside the name of the machine, the marker is no fuller
                // than it was alone, and is there if it was.
                named += 1;
                let now = fullness(&kept.row().agents);
                assert!(now <= fullness(&alone), "{room:?}");
                assert!(alone == AgentsMark::None || now >= DOT, "{room:?}");
                // And the line says the percentage, if there is one.
                if let Some((meter, _)) = text.meter() {
                    assert!(Line::of(text, cols).meter, "{room:?} {cols}");
                    // (At its end, or followed by what it is of.)
                    let said = line(text, cols);
                    let of = text.cap_words().unwrap_or_default();
                    assert!(
                        said.ends_with(&format!(" {meter}"))
                            || said.ends_with(&format!(" {meter}{of}")),
                        "{said:?}"
                    );
                }
                return;
            }
            // And with neither, the marker by the rule it had.
            bare += 1;
            assert_eq!(kept.row().agents, alone);
        });
        assert!(
            seen > 500_000 && bare > 100_000 && named > 10_000,
            "{seen} {bare} {named}"
        );
    }

    #[test]
    fn a_full_context_window_is_said_even_in_the_least_room() {
        // Under a preview, a line of eight cells or more has always said
        // that the window is full or nearly, whatever else gave way. It
        // is still said, at every size of preview: on the preview where
        // a badge fits, and under it where none does.
        for used in [90u8, 100] {
            for (rc, cap, agents) in [
                (true, Some(Cap::Exact(200_000)), 0),
                (true, Some(Cap::Exact(200_000)), 3),
                (false, None, 12),
                (true, None, 64),
            ] {
                let text = label(rc, Some(used), cap, agents);
                let meter = format!("{used}%");
                for cols in (8..=26).chain([40]) {
                    for height in [150, 102, 75, 60, 48, 30] {
                        for width in (1..=440).step_by(2) {
                            let room = room(Vec2::new(width as f32, height as f32));
                            let row = Row::fitting(&text, cols, &room);
                            let on_preview =
                                row.badge.meter.as_ref().is_some_and(|(said, color)| {
                                    *said == meter && *color == METER_FULL
                                });
                            let under = row.line.clone();
                            let on_line =
                                line(under.as_ref().unwrap_or(&text), cols).contains(&meter);
                            // In one place or the other, never in both.
                            assert_ne!(on_preview, on_line, "{width}x{height} in {cols}: {row:?}");
                            // And the title is no shorter for it.
                            let under = under.as_ref().unwrap_or(&text);
                            assert!(
                                title_shown(&text, under, cols) >= title_shown(&text, &text, cols),
                                "{width}x{height} in {cols}: {row:?}"
                            );
                        }
                    }
                }
            }
        }
        // The least room there is: a preview too small for any badge,
        // over a line of eight cells.
        let full = LabelText {
            context: Some(100),
            ..label(true, Some(100), None, 0)
        };
        let row = Row::fitting(&full, 8, &room(Vec2::new(76.0, 102.0)));
        assert!(row.badge.is_empty() && row.line.clone().is_none());
        assert_eq!(line(&full, 8), "Fi… 100%");
        // And a two-digit one fits on that preview, with nothing beside
        // it: the title has the line.
        let nearly = label(true, Some(93), None, 0);
        let row = Row::fitting(&nearly, 8, &room(Vec2::new(76.0, 102.0)));
        assert_eq!(row.badge.said(), "93%");
        assert_eq!(line(&row.line.clone().unwrap(), 8), "Fix car…");
    }

    #[test]
    fn what_the_badge_has_no_room_for_stays_under_the_preview() {
        // Beside two windows a preview is tall and narrow, and the line
        // under it much wider than it is. The badge has room for the
        // percentage alone; the mark of remote control is where it was,
        // at the end of the line.
        let text = label(true, Some(37), None, 0);
        let narrow = room(Vec2::new(90.0, 121.0));
        let row = Row::fitting(&text, 23, &narrow);
        assert_eq!(row.badge.said(), "37%");
        let under = row.line.clone().unwrap();
        assert_eq!(line(&under, 23), "Fix cart total roun… RC");
        assert_eq!(line(&text, 23), "Fix cart total … RC 37%");
        // What the percentage is of cannot be said without it. Where the
        // line had room for that and the badge has not, there is no
        // badge, and the line is as it was.
        let short = LabelText {
            title: Some("Fix it".into()),
            ..label(true, Some(37), Some(Cap::Exact(500_000)), 0)
        };
        assert_eq!(line(&short, 23), "Fix it      RC 37%·500k");
        assert!(Line::of(&short, 23).cap);
        let row = Row::fitting(&short, 23, &narrow);
        assert!(row.badge.is_empty() && row.line.clone().is_none());
        // On a preview with room for all of it, the badge has it.
        let wide = Row::fitting(&short, 23, &room(Vec2::new(312.0, 208.0)));
        assert_eq!(wide.badge.said(), "RC 37%·500k");
        assert_eq!(line(&wide.line.clone().unwrap(), 23), "Fix it");
        // Where the line had no room for it either, it is given up, as
        // it was there.
        let long = label(true, Some(37), Some(Cap::Exact(500_000)), 0);
        assert_eq!(line(&long, 23), "Fix cart total … RC 37%");
        assert!(!Line::of(&long, 23).cap);
        assert_eq!(Row::fitting(&long, 23, &narrow).badge.said(), "37%");
        // The number of subagents, in words, beside a marker that is
        // only a dot: under the preview as before, where it fits there.
        let busy = LabelText {
            title: Some("Fix it".into()),
            ..label(false, Some(37), None, 3)
        };
        let row = Row::fitting(&busy, 23, &room(Vec2::new(100.0, 134.0)));
        assert_eq!((mark(&row), row.badge.said().as_str()), ("dot", "37%"));
        assert_eq!(line(&row.line.clone().unwrap(), 23), "Fix it · 3 agents");
        // Beside one that says the number, the line leaves it out.
        let row = Row::fitting(&busy, 23, &room(Vec2::new(312.0, 208.0)));
        assert_eq!(
            (mark(&row), row.badge.said().as_str()),
            (" 3 agents ", "37%")
        );
        assert_eq!(line(&row.line.clone().unwrap(), 23), "Fix it");
    }

    #[test]
    fn the_title_under_a_badge_is_never_shorter_than_it_was() {
        // A session on another machine that cannot be reached, remote
        // control on, at 37%, in a window 1380 points across: its preview
        // is 338 pixels wide and its line 22 cells. The line had no room
        // for the word `connecting`, and said it on the chip alone.
        let down = |doing: &'static str| LabelText {
            chip: Some(("mini".into(), Some(doing), CHIP_OFFLINE)),
            title: Some("no machine of that name was found".into()),
            problem: true,
            ..label(true, Some(37), None, 0)
        };
        let preview = room(Vec2::new(338.0, 240.0));
        let text = down("connecting");
        assert_eq!(line(&text, 22), " …  no machine… RC 37%");
        // With the mark and the percentage on the preview, the chip is
        // as it was, and the cells they leave are the title's.
        let row = Row::fitting(&text, 22, &preview);
        assert_eq!(row.badge.said(), "RC 37%");
        let under = row.line.clone().unwrap();
        assert_eq!(line(&under, 22), " …  no machine of tha…");
        assert_eq!(under.chip, Some(("mini".into(), Some("…"), CHIP_OFFLINE)));
        assert_eq!(Line::of(&text, 22).title, 10);
        assert_eq!(Line::of(&under, 22).title, 17);
        // (Its chip is the chip it had, cell for cell.)
        let chip = |text: &LabelText| -> Vec<Cell> {
            let cells = label_rows(text, 22, true).remove(0);
            cells.into_iter().filter(|cell| cell.x < 3).collect()
        };
        assert_eq!(chip(&under), chip(&text));
        // The longer word, and a line as wide as the widest that had no
        // room for it.
        let again = down("reconnecting");
        for cols in 12..=40 {
            let was = line(&again, cols);
            let row = Row::fitting(&again, cols, &preview);
            let now = line(row.line.as_ref().unwrap(), cols);
            assert_eq!(
                was.starts_with(" … "),
                now.starts_with(" … "),
                "{was:?} {now:?}"
            );
            assert!(
                title_shown(&again, row.line.as_ref().unwrap(), cols)
                    > title_shown(&again, &again, cols),
                "{was:?} {now:?}"
            );
        }
        assert_eq!(line(&again, 25), " …  no machine of… RC 37%");
        let row = Row::fitting(&again, 25, &preview);
        assert_eq!(
            line(row.line.as_ref().unwrap(), 25),
            " …  no machine of that n…"
        );
        // A line with room for the word had it, and has it still.
        assert_eq!(line(&text, 30), " connecting  no machin… RC 37%");
        let row = Row::fitting(&text, 30, &preview);
        assert_eq!(
            line(row.line.as_ref().unwrap(), 30),
            " connecting  no machine of th…"
        );

        // That is how the chip is kept. The rule under it holds whatever
        // a line does: a way of sharing the edge that would leave the
        // title fewer characters than it had is not taken. The line with
        // the word written out, as it would be were the chip not kept:
        let said = Line::of(&text, 22);
        let wordy = row.left(&text, false);
        assert_eq!(line(&wordy, 22), " connecting  no machi…");
        let left = Line::of(&wordy, 22);
        assert_eq!((said.title, left.title), (10, 8));
        assert!(!row.keeps(said, left));
        assert!(row.keeps(said, Line::of(&under, 22)));
        // And by a single character.
        let one_less = Line { title: 9, ..said };
        let rc_on_it = Row {
            badge: Badge::default(),
            ..row.clone()
        };
        assert!(!rc_on_it.keeps(said, one_less));
        assert!(rc_on_it.keeps(said, said));
        // How much of a title a line shows is counted from its cells.
        let plain = label(true, Some(37), None, 0);
        assert_eq!(line(&plain, 15), "Fix car… RC 37%");
        assert_eq!(Line::of(&plain, 15).title, 7);
        assert_eq!(Line::of(&plain, 40).title, 23);
        assert_eq!(line(&plain, 5), "Fix …");
        assert_eq!(Line::of(&plain, 5).title, 4);
        assert_eq!(line(&plain, 1), "…");
        assert_eq!(Line::of(&plain, 1).title, 0);
        let apart = LabelText {
            lead: "fix".into(),
            ..plain.clone()
        };
        assert_eq!(line(&apart, 19), "fix · Fix c… RC 37%");
        assert_eq!(Line::of(&apart, 19).title, 11);
    }

    #[test]
    fn the_line_under_a_preview_is_what_it_was_less_what_the_preview_says() {
        // `label_rows` is as it was before there were badges (it is not
        // touched, and its own check, `cap_label_tests`, holds every
        // line it writes to a hash taken then). These are lines it
        // writes for fixed cases, read from it and checked by hand
        // against its rule: with a badge on the preview (the titles, and
        // a cost that has to stay), and with none (everything, as
        // before).
        let rounding = label(true, Some(37), Some(Cap::Exact(500_000)), 3);
        let apart = LabelText {
            lead: "fix".into(),
            ..rounding.clone()
        };
        let unnamed = LabelText {
            title: None,
            ..rounding.clone()
        };
        let paid = LabelText {
            paid: Some((" API $1.25 ".into(), " $1.25 ".into())),
            ..rounding.clone()
        };
        let down = LabelText {
            chip: Some(("mini".into(), Some("reconnecting"), CHIP_OFFLINE)),
            title: Some("no answer: is it awake?".into()),
            problem: true,
            ..rounding.clone()
        };
        let large = room(Vec2::new(312.0, 208.0));
        let small = room(Vec2::new(76.0, 102.0));
        let cases: [(&LabelText, &Room, usize, &str, &str); 14] = [
            // On a preview at its usual size, over a line of its width.
            (&rounding, &large, 19, "RC 37%·500k", "Fix cart total rou…"),
            (
                &rounding,
                &large,
                23,
                "RC 37%·500k",
                "Fix cart total rounding",
            ),
            (
                &rounding,
                &large,
                30,
                "RC 37%·500k",
                "Fix cart total rounding",
            ),
            (&apart, &large, 19, "RC 37%·500k", "fix · Fix cart tot…"),
            (&unnamed, &large, 19, "RC 37%·500k", "storefront"),
            (&paid, &large, 19, "RC 37%·500k", "Fix cart t…  $1.25"),
            (
                &down,
                &large,
                30,
                "RC 37%·500k",
                " reconnecting  no answer: is …",
            ),
            // One of two in a row, with room for the percentage and a
            // dot.
            (
                &rounding,
                &room(Vec2::new(142.0, 95.0)),
                8,
                "RC 37%",
                "Fix car…",
            ),
            (&rounding, &room(Vec2::new(104.0, 70.0)), 6, "37%", "Fix c…"),
            // With no room for a badge: the line as it always was.
            (&rounding, &small, 9, "", "Fix … 37%"),
            (&rounding, &small, 15, "", "Fix car… RC 37%"),
            (&rounding, &small, 30, "", "Fix cart total ro… RC 37%·500k"),
            (&paid, &small, 9, "", "…  $1.25"),
            (&unnamed, &small, 26, "", "storefront     RC 37%·500k"),
        ];
        for (text, room, cols, badge, expected) in cases {
            let row = Row::fitting(text, cols, room);
            assert_eq!(row.badge.said(), badge, "{expected:?}");
            let under = row.line.clone();
            assert_eq!(under.is_none(), badge.is_empty(), "{expected:?}");
            let under = under.as_ref().unwrap_or(text);
            let said = line(under, cols);
            assert_eq!(said, expected.trim_end(), "in {cols} cells");
        }
        // The colours of a line with a badge over it: the title's, and
        // nothing in the colours of what has gone to the preview.
        let row = Row::fitting(&rounding, 19, &large);
        let cells = label_rows(&row.line.clone().unwrap(), 19, true).remove(0);
        assert_eq!(cells.len(), 16);
        assert!(
            cells
                .iter()
                .all(|cell| cell.fg == LABEL_COLOR && cell.bg.is_none())
        );
        // And of one with none: as before, the mark green, the
        // percentage in its own colour and what it is of more quietly,
        // at the right end.
        let cells = label_rows(&rounding, 30, true).remove(0);
        let at = |x: u16| cells.iter().find(|cell| cell.x == x).map(|cell| cell.fg);
        assert_eq!((at(19), at(20)), (Some(RC_COLOR), Some(RC_COLOR)));
        assert_eq!((at(22), at(24)), (Some(TITLE_COLOR), Some(TITLE_COLOR)));
        assert_eq!((at(25), at(29)), (Some(CAP_COLOR), Some(CAP_COLOR)));
    }

    #[test]
    fn the_previews_of_a_real_window_say_what_they_have_room_for() {
        let metrics = CellMetrics {
            width: 16,
            height: 30,
            baseline: 23.0,
            underline_y: 26.0,
            strike_y: 16.0,
            stroke: 2.0,
        };
        // What the fullest bottom edge there is says, and the line under
        // it, in a window so many points across (on a screen with two
        // pixels to the point) with one window up or two, and so many
        // sessions in the stack.
        let says = |points: (u32, u32), windows: usize, sessions: usize| {
            let l = Layout::new((points.0 * 2, points.1 * 2), 2.0, 56.0, metrics, windows);
            let rows = l.stack_rows(&[sessions]);
            let cell_w = metrics.width as f32 * l.label_scale;
            let least = if rows.columns > 1 { 1.0 } else { 4.0 };
            let cols = (rows.cell_w / cell_w).floor().clamp(least, 200.0) as usize;
            let room = room(Vec2::new(l.tile.0, l.tile.1) * rows.scale);
            let text = label(true, Some(93), Some(Cap::Exact(500_000)), 3);
            let row = Row::fitting(&text, cols, &room);
            let under = row.line.clone();
            format!(
                "{:.0}x{:.0}: {}|{}|{}",
                room.preview.x,
                room.preview.y,
                mark(&row),
                row.badge.said(),
                line(under.as_ref().unwrap_or(&text), cols)
            )
        };
        // One window up. Three sessions leave the previews their full
        // size; ten or twelve put them two to a row.
        assert_eq!(
            says((1300, 800), 1, 3),
            "312x205:  3 agents |RC 93%·500k|Fix cart total roun…"
        );
        assert_eq!(says((1300, 800), 1, 10), "142x94: dot|RC 93%|Fix cart…");
        assert_eq!(
            says((1728, 1000), 1, 3),
            "449x287:  3 agents |RC 93%·500k|Fix cart total rounding"
        );
        assert_eq!(
            says((1728, 1000), 1, 12),
            "210x134:  3 |RC 93%|Fix cart tot…"
        );
        // The narrowest window there is has the narrowest previews.
        assert_eq!(
            says((1000, 700), 1, 3),
            "225x170:  3 |RC 93%·500k|Fix cart total…"
        );
        assert_eq!(says((1000, 700), 1, 10), "99x75: dot|93%|Fix c…");
        // Beside two windows the previews are tall and narrow, and a
        // line is as wide as its preview's place. Three of them have
        // room for a badge. Ten, two to a row, have not, with a marker to
        // keep: they have no badge, and the percentage is at the end of
        // the line, as it always was.
        assert_eq!(
            says((1300, 800), 2, 3),
            "168x225:  3 |RC 93%|Fix cart total roun…"
        );
        assert_eq!(says((1300, 800), 2, 10), "76x102:  3 ||Fix … 93%");
        assert_eq!(
            says((1512, 982), 2, 3),
            "190x274:  3 |RC 93%|Fix cart total rounding"
        );
        assert_eq!(says((1512, 982), 2, 10), "88x127:  3 ||Fix ca… 93%");
        // In the narrowest window there is, such a preview is 49 pixels
        // across and its line six cells: neither has ever had room for
        // any of it.
        assert_eq!(says((1000, 700), 2, 10), "49x75: ||Fix c…");
    }

    #[test]
    fn a_sign_in_the_middle_of_a_preview_is_never_reached() {
        let text = label(true, Some(37), Some(Cap::Exact(500_000)), 3);
        let reading = &text;
        // A preview at its usual size has room for both: the sign of a
        // session in a window of its own is 52 pixels across.
        let large = Room {
            middle: 52.0,
            ..room(Vec2::new(312.0, 208.0))
        };
        assert_eq!(Row::fitting(reading, 8, &large).badge.said(), "RC 37%·500k");
        // One of two in a row has not: the sign stays, and there is no
        // badge. The marker is then what it is alone, and the line under
        // the preview says the rest, as it did.
        let small = Room {
            middle: 48.0,
            ..room(Vec2::new(142.0, 95.0))
        };
        let row = Row::fitting(reading, 8, &small);
        assert!(row.badge.is_empty() && row.line.clone().is_none());
        assert_eq!(row.agents, AgentsMark::Count(" 3 ".into()));
        assert_eq!(line(&text, 8), "Fix… 37%");
        // The band across the top of a preview that says how its session
        // is billed is a line of the same text: a preview has to be very
        // low for the badge to reach it, and then has no badge.
        let banded = |preview: Vec2| {
            let open = room(preview);
            Room {
                band: open.margin() + open.cell.y,
                ..open
            }
        };
        assert_eq!(
            Row::fitting(reading, 8, &banded(Vec2::new(142.0, 94.0)))
                .badge
                .said(),
            "RC 37%"
        );
        assert_eq!(
            Row::fitting(reading, 8, &banded(Vec2::new(142.0, 70.0)))
                .badge
                .said(),
            "RC 37%"
        );
        let low = Row::fitting(reading, 8, &banded(Vec2::new(142.0, 66.0)));
        assert!(low.badge.is_empty());
        assert_eq!(low.agents, AgentsMark::Count(" 3 ".into()));
        // At every size, with a sign of any size: the badge is under the
        // sign and clear of it, or is not there.
        for step in 20..=200 {
            let preview = Vec2::new(312.0, 208.0) * (step as f32 / 200.0);
            for sign in [0.0, 16.0, 32.0, 48.0, 52.0, 80.0] {
                let room = Room {
                    middle: sign,
                    ..room(preview)
                };
                let row = Row::fitting(reading, 8, &room);
                if row.badge.is_empty() || sign == 0.0 {
                    continue;
                }
                let top = room.badge_rect(row.badge.cols()).min.y;
                assert!(top > preview.y / 2.0 + sign / 2.0, "{preview}: {sign}");
            }
        }
    }

    #[test]
    fn the_badge_makes_way_for_a_button_only_where_one_would_reach_it() {
        // The close button as it is: 44 pixels across, six in from the
        // top and the right of its preview.
        let close = |preview: Vec2| Rect {
            min: Vec2::new(preview.x - 50.0, 6.0),
            max: Vec2::new(preview.x - 6.0, 50.0),
        };
        let under = |button: Rect| Rect {
            min: button.min + Vec2::new(0.0, 50.0),
            max: button.max + Vec2::new(0.0, 50.0),
        };
        let beside = |button: Rect| Rect {
            min: button.min - Vec2::new(50.0, 0.0),
            max: button.max - Vec2::new(50.0, 0.0),
        };
        // A preview at its usual size has the badge well under one
        // button, and under two, whichever way they are put.
        let large = Vec2::new(312.0, 208.0);
        let x = close(large);
        assert_eq!(
            room(large).badge_rect(11),
            Rect {
                min: Vec2::new(148.4, 174.0),
                max: Vec2::new(302.0, 198.0)
            }
        );
        assert!(!room(large).makes_way(11, &[]));
        assert!(!room(large).makes_way(11, &[x]));
        assert!(!room(large).makes_way(11, &[x, under(x)]));
        assert!(!room(large).makes_way(11, &[x, beside(x)]));
        // One of two in a row, 95 pixels high: its badge starts 61 down.
        // The close button ends at 50 and is clear of it; a second
        // button under that one is not; a second beside it is.
        let pair = Vec2::new(142.0, 95.0);
        let x = close(pair);
        assert_eq!(room(pair).badge_rect(3).min.y, 61.0);
        assert!(!room(pair).makes_way(3, &[x]));
        assert!(room(pair).makes_way(3, &[x, under(x)]));
        assert!(room(pair).makes_way(3, &[under(x)]));
        assert!(!room(pair).makes_way(3, &[x, beside(x)]));
        // The smallest pair there is, 70 pixels high: the badge starts
        // 38 down, and the close button as it is comes down onto it.
        let least = Vec2::new(104.0, 70.0);
        let x = close(least);
        assert_eq!(room(least).badge_rect(3).min.y, 38.0);
        assert!(room(least).makes_way(3, &[x]));
        assert!(room(least).makes_way(3, &[x, beside(x)]));
        // Buttons kept to the top half of such a preview, and small,
        // leave the badge where it is: stacked or side by side.
        let small = Rect {
            min: Vec2::new(least.x - 20.0, 4.0),
            max: Vec2::new(least.x - 4.0, 20.0),
        };
        let lower = Rect {
            min: small.min + Vec2::new(0.0, 14.0),
            max: small.max + Vec2::new(0.0, 14.0),
        };
        let left = Rect {
            min: small.min - Vec2::new(18.0, 0.0),
            max: small.max - Vec2::new(18.0, 0.0),
        };
        assert_eq!(lower.max.y, 34.0);
        assert!(!room(least).makes_way(3, &[small, lower]));
        assert!(!room(least).makes_way(3, &[small, left]));
        // It is the distance that counts, to the pixel: a button is let
        // no nearer the badge than four pixels, on any side.
        let near = |gap: f32| Rect {
            min: Vec2::new(60.0, 0.0),
            max: Vec2::new(100.0, 38.0 - gap),
        };
        assert!(!room(least).makes_way(3, &[near(4.0)]));
        assert!(room(least).makes_way(3, &[near(3.0)]));
        // And one that is over another part of the preview is no matter,
        // however low it comes.
        let far = Rect {
            min: Vec2::new(0.0, 0.0),
            max: Vec2::new(40.0, 70.0),
        };
        assert_eq!(room(least).badge_rect(3).min.x, 44.8);
        assert!(!room(least).makes_way(3, &[far]));
    }

    #[test]
    fn a_badge_under_the_marker_at_the_edge_of_the_stack_is_said_under_the_preview_instead() {
        let large = Vec2::new(312.0, 208.0);
        let text = label(true, Some(52), Some(Cap::Exact(500_000)), 0);
        let open = room(large);
        let alone = Row::fitting(&text, 19, &open);
        assert_eq!(alone.badge.said(), "RC 52%·500k");
        // The marker at the bottom of the stack, as wide as " ↓ 2 waiting
        // · 1 working " and taken on past the edge, over the middle of the
        // preview's bottom third: it reaches the badge, so there is none,
        // and the line says it all, as where there is no room for one.
        let bottom = |top: f32, left: f32, right: f32| Room {
            hint: Some(Rect {
                min: Vec2::new(left, top),
                max: Vec2::new(right, large.y),
            }),
            ..open
        };
        let covered = Row::fitting(&text, 19, &bottom(150.0, 60.0, 252.0));
        assert!(covered.badge.is_empty() && covered.line.is_none());
        assert_eq!(
            covered,
            Row::fitting(&text, 19, &room(Vec2::new(40.0, 40.0)))
        );
        // A marker that ends four pixels short of the badge, to one side
        // or above, leaves it where it is.
        let badge = open.badge_rect(alone.badge.cols());
        let beside = bottom(150.0, 0.0, badge.min.x - 4.0);
        assert_eq!(Row::fitting(&text, 19, &beside), alone);
        let below = bottom(badge.max.y + 4.0, 60.0, 252.0);
        assert_eq!(Row::fitting(&text, 19, &below), alone);
        // One pixel nearer, and it gives way: to a narrower badge that
        // is clear of it, where one loses nothing, as for a lack of room.
        let near = bottom(150.0, 0.0, badge.min.x - 3.0);
        let narrower = Row::fitting(&text, 19, &near);
        assert_eq!(narrower.badge.said(), "RC 52%");
        assert!(!near.hinted(narrower.badge.cols()));
        assert!(near.hinted(alone.badge.cols()));
        // The marker at the top reaches no lower than a third of the way
        // down: the badge, at the bottom, is clear of it.
        let top = Room {
            hint: Some(Rect {
                min: Vec2::new(60.0, 0.0),
                max: Vec2::new(252.0, 70.0),
            }),
            ..open
        };
        assert_eq!(Row::fitting(&text, 19, &top), alone);
        // One of two in a row, wholly beyond the bottom edge, is as one
        // with no room for a badge too.
        let pair = Vec2::new(142.0, 95.0);
        let small = room(pair);
        let had = Row::fitting(&text, 8, &small);
        assert!(!had.badge.is_empty());
        let cut = Room {
            hint: Some(Rect {
                min: Vec2::new(0.0, 0.0),
                max: Vec2::new(pair.x, pair.y),
            }),
            ..small
        };
        assert_eq!(
            Row::fitting(&text, 8, &cut),
            Row::fitting(&text, 8, &room(Vec2::new(40.0, 40.0)))
        );
        // And the edge is worked out again when the marker comes or goes.
        let mut kept = Kept::default();
        assert!(kept.settle(&text, open, 19));
        assert!(!kept.settle(&text, open, 19));
        assert!(kept.settle(&text, bottom(150.0, 60.0, 252.0), 19));
        assert!(kept.row().badge.is_empty());
        assert!(!kept.settle(&text, bottom(150.0, 60.0, 252.0), 19));
        assert!(kept.settle(&text, open, 19));
        assert_eq!(kept.row().badge.said(), "RC 52%·500k");
    }

    #[test]
    fn the_edge_is_worked_out_once_and_the_line_redrawn_only_for_what_it_says() {
        let large = room(Vec2::new(312.0, 208.0));
        let text = label(true, Some(37), Some(Cap::Exact(500_000)), 3);
        let mut kept = Kept::default();
        // Before anything is known: nothing on the preview.
        assert_eq!(*kept.row(), Row::default());
        assert!(kept.settle(&text, large, 19));
        assert_eq!(kept.row().badge.said(), "RC 37%·500k");
        // Frame after frame with nothing changed, nothing is worked out.
        for _ in 0..3 {
            assert!(!kept.settle(&text, large, 19));
        }
        let line = kept.under(&text).clone();
        // The percentage moves: the badge is another, and the line under
        // the preview, which does not say it, is drawn from the same as
        // before, so is not drawn again.
        let more = LabelText {
            context: Some(38),
            ..text.clone()
        };
        assert!(kept.settle(&more, large, 19));
        assert_eq!(kept.row().badge.said(), "RC 38%·500k");
        assert_eq!(*kept.under(&more), line);
        // So for remote control going off, and a subagent finishing.
        let off = LabelText {
            rc: false,
            agents: 2,
            ..more.clone()
        };
        assert!(kept.settle(&off, large, 19));
        assert_eq!(*kept.under(&off), line);
        // The title is the line's: that draws it again.
        let renamed = LabelText {
            title: Some("Fix cart totals".into()),
            ..off.clone()
        };
        assert!(kept.settle(&renamed, large, 19));
        assert_ne!(*kept.under(&renamed), line);
        // A preview of another size, or a line of another width, is
        // worked out afresh.
        assert!(kept.settle(&renamed, room(Vec2::new(142.0, 95.0)), 19));
        assert!(kept.settle(&renamed, room(Vec2::new(142.0, 95.0)), 8));
        assert!(!kept.settle(&renamed, room(Vec2::new(142.0, 95.0)), 8));
        // With no badge, the line is drawn from the session's own label,
        // and so again whenever the percentage moves, as it always was.
        let small = room(Vec2::new(60.0, 80.0));
        assert!(kept.settle(&text, small, 8));
        assert!(kept.row().badge.is_empty());
        assert!(std::ptr::eq(kept.under(&text), &text));
        assert!(kept.settle(&more, small, 8));
        assert_ne!(kept.under(&more), &text);
    }

    /// The label of a session on the machine `name`, its connection up,
    /// or down and being made again (`doing`).
    fn on(name: &str, doing: Option<&'static str>, text: LabelText) -> LabelText {
        let color = if doing.is_some() {
            CHIP_OFFLINE
        } else {
            CHIP_REMOTE
        };
        LabelText {
            chip: Some((name.to_owned(), doing, color)),
            ..text
        }
    }

    /// The name on the preview, as it reads: nothing, with none.
    fn name(row: &Row) -> &str {
        row.machine.as_ref().map_or("", |named| named.name.as_str())
    }

    /// What a preview `height` pixels high, with a line of `cols` cells
    /// under it, says along its bottom edge as it narrows from 440 pixels
    /// to one: the name, the marker and the badge, with the narrowest
    /// preview that says them.
    fn named_narrowing(
        text: &LabelText,
        height: f32,
        cols: usize,
    ) -> Vec<(String, String, String, u32)> {
        let mut steps: Vec<(String, String, String, u32)> = Vec::new();
        for width in (1..=440).rev() {
            let row = Row::fitting(text, cols, &room(Vec2::new(width as f32, height)));
            let now = (
                name(&row).to_owned(),
                mark(&row).to_owned(),
                row.badge.said(),
            );
            match steps.last_mut() {
                Some(step) if (&step.0, &step.1, &step.2) == (&now.0, &now.1, &now.2) => {
                    step.3 = width;
                }
                _ => steps.push((now.0, now.1, now.2, width)),
            }
        }
        steps
    }

    fn named_steps(expected: &[(&str, &str, &str, u32)]) -> Vec<(String, String, String, u32)> {
        expected
            .iter()
            .map(|(name, mark, badge, width)| {
                (
                    (*name).to_owned(),
                    (*mark).to_owned(),
                    (*badge).to_owned(),
                    *width,
                )
            })
            .collect()
    }

    #[test]
    fn a_preview_names_the_machine_its_session_is_on_as_the_chip_above_a_window_does() {
        let wide = room(Vec2::new(312.0, 208.0));
        let row = fit(&on("studio", None, full(0)), &wide);
        let named = row.machine.clone().expect("a name");
        assert_eq!((named.name.as_str(), named.color), ("studio", CHIP_REMOTE));
        assert_eq!(row.badge.said(), "RC 37%·500k");
        // In the colour of text the chip has, in bold, on nothing: the
        // plate under it is in the chip's colour.
        let cells = named.cells();
        assert_eq!(cells.len(), 6);
        assert!(cells.iter().all(|cell| cell.fg == CHIP_TEXT
            && cell.bg.is_none()
            && cell.flags & cell_flags::BOLD != 0));
        assert_eq!(named.cols(), 6);
        // A character that takes two cells takes two on the preview too.
        let wide_name = Named {
            name: "工作室".into(),
            color: CHIP_REMOTE,
        };
        assert_eq!(wide_name.cols(), 6);
        let places: Vec<(u16, bool)> = wide_name
            .cells()
            .iter()
            .map(|cell| (cell.x, cell.flags & cell_flags::WIDE != 0))
            .collect();
        assert_eq!(places, [(0, true), (2, true), (4, true)]);
        // While the connection is down, in the colour of the chip that
        // says so.
        for doing in ["connecting", "reconnecting"] {
            let row = fit(&on("studio", Some(doing), full(0)), &wide);
            assert_eq!(row.machine.map(|named| named.color), Some(CHIP_OFFLINE));
        }
        // In the bottom-left corner, as far in as the badge is in the
        // other, on a plate as high as the badge's and level with it.
        let (name, badge) = (wide.name_rect(6), wide.badge_rect(11));
        assert_eq!(name.min.x, wide.margin());
        assert_eq!((name.min.y, name.max.y), (badge.min.y, badge.max.y));
        assert_eq!(name.max.x - name.min.x, wide.plate(6));
        // A session on this Mac has none, whatever room there is.
        for width in 1..=440 {
            let room = room(Vec2::new(width as f32, 150.0));
            assert_eq!(fit(&full(3), &room).machine, None);
            assert_eq!(fit(&label(false, None, None, 0), &room), Row::default());
        }
        // Nor does a machine with no name.
        assert_eq!(fit(&on("", None, full(0)), &wide).machine, None);
    }

    #[test]
    fn a_narrowing_preview_keeps_the_name_of_the_machine_last() {
        // Everything else goes first, in the order it goes without the
        // name; then the badge, which the line under the preview says
        // instead; then the name, where it has no room beside the marker
        // the preview has always had. Without the name, the rest is as it
        // is for a session on this Mac (see the tests above).
        assert_eq!(
            named_narrowing(&on("studio", None, full(3)), 150.0, 8),
            named_steps(&[
                ("studio", " 3 agents ", "RC 37%·500k", 412),
                ("studio", " 3 ", "RC 37%·500k", 322),
                ("studio", " 3 ", "RC 37%", 258),
                ("studio", "dot", "RC 37%", 236),
                ("studio", "dot", "37%", 197),
                ("studio", " 3 ", "", 158),
                ("studio", "dot", "", 136),
                ("", "dot", "37%", 98),
                ("", " 3 ", "", 59),
                ("", "dot", "", 36),
                ("", "", "", 1),
            ])
        );
        // Under a line with no room for the percentage, the name never
        // puts it out of sight: there the name goes first.
        assert_eq!(
            named_narrowing(&on("studio", None, full(3)), 150.0, 1),
            named_steps(&[
                ("studio", " 3 agents ", "RC 37%·500k", 412),
                ("studio", " 3 ", "RC 37%·500k", 322),
                ("studio", " 3 ", "RC 37%", 258),
                ("studio", "dot", "RC 37%", 236),
                ("studio", "dot", "37%", 197),
                ("", " 3 ", "RC 37%", 158),
                ("", "dot", "RC 37%", 136),
                ("", "dot", "37%", 98),
                ("", " 3 ", "", 59),
                ("", "dot", "", 36),
                ("", "", "", 1),
            ])
        );
        // With no subagents, the name by itself is the last thing there
        // until it has no room by itself.
        assert_eq!(
            named_narrowing(&on("studio", None, full(0)), 150.0, 8),
            named_steps(&[
                ("studio", "", "RC 37%·500k", 274),
                ("studio", "", "RC 37%", 210),
                ("studio", "", "37%", 171),
                ("studio", "", "", 110),
                ("", "", "37%", 72),
                ("", "", "", 1),
            ])
        );
        // A shorter name stays longer.
        assert_eq!(
            named_narrowing(&on("mini", None, label(true, Some(37), None, 3)), 150.0, 8),
            named_steps(&[
                ("mini", " 3 agents ", "RC 37%", 322),
                ("mini", " 3 ", "RC 37%", 233),
                ("mini", "dot", "RC 37%", 210),
                ("mini", "dot", "37%", 172),
                ("mini", " 3 ", "", 133),
                ("mini", "dot", "", 110),
                ("", "dot", "37%", 98),
                ("", " 3 ", "", 59),
                ("", "dot", "", 36),
                ("", "", "", 1),
            ])
        );
        // With nothing for a badge to say (before the first report), the
        // name and the marker beside it.
        assert_eq!(
            named_narrowing(&on("studio", None, label(false, None, None, 3)), 150.0, 1),
            named_steps(&[
                ("studio", " 3 agents ", "", 248),
                ("studio", " 3 ", "", 158),
                ("studio", "dot", "", 136),
                ("", " 3 ", "", 59),
                ("", "dot", "", 36),
                ("", "", "", 1),
            ])
        );
        // In the table: every form with the name comes before every form
        // without it, the last with it has no badge, and those without it
        // are the order a session on this Mac has.
        let named: Vec<bool> = ORDER.iter().map(|form| form.3).collect();
        let last_named = named.iter().rposition(|n| *n).unwrap();
        assert!(named[..=last_named].iter().all(|n| *n));
        assert!(named[last_named + 1..].iter().all(|n| !*n));
        assert_eq!(ORDER[last_named].0, Says::Nothing);
        let unnamed: Vec<(Says, u8, u8)> = ORDER[last_named + 1..]
            .iter()
            .map(|Form(says, most, least, _)| (*says, *most, *least))
            .collect();
        assert_eq!(
            unnamed,
            [
                (Says::Whole, WORDS, NUMBER),
                (Says::Mark, NUMBER, DOT),
                (Says::Mark, NOTHING, NOTHING),
                (Says::Meter, DOT, DOT),
                (Says::Meter, NOTHING, NOTHING),
            ]
        );
    }

    #[test]
    fn a_name_with_no_room_by_itself_is_not_there_and_the_rest_is_as_on_this_mac() {
        // Too long for any preview here: never there, and never cut short.
        let long = "build-server-in-the-basement-rack";
        for (rc, context, cap, agents) in [
            (true, Some(37), Some(Cap::Exact(500_000)), 3),
            (false, Some(90), None, 0),
            (true, None, None, 12),
            (false, None, None, 0),
        ] {
            let here = label(rc, context, cap, agents);
            for doing in [None, Some("reconnecting")] {
                let there = on(long, doing, here.clone());
                for (width, height) in (1..=440).flat_map(|w| [(w, 150), (w, 95)]) {
                    let room = room(Vec2::new(width as f32, height as f32));
                    for cols in [1, 8, 19, 40] {
                        let (a, b) = (
                            Row::fitting(&there, cols, &room),
                            Row::fitting(&here, cols, &room),
                        );
                        assert_eq!(a.machine, None);
                        // Connected, the chip says nothing under the
                        // preview, and all of it is as for a session here.
                        // (With the connection down, the line says so, and
                        // has that much less room: it is not the same.)
                        if doing.is_none() {
                            assert_eq!((&a.agents, &a.badge), (&b.agents, &b.badge), "{room:?}");
                            assert_eq!(
                                a.line.map(|under| line(&under, cols)),
                                b.line.map(|under| line(&under, cols))
                            );
                        }
                    }
                }
            }
        }
        // A short name on a preview too narrow for it, likewise.
        let room = room(Vec2::new(100.0, 150.0));
        let there = Row::fitting(&on("studio", None, full(3)), 8, &room);
        let here = Row::fitting(&full(3), 8, &room);
        assert_eq!(
            (there.machine, there.agents, there.badge),
            (None, here.agents, here.badge)
        );
    }

    #[test]
    fn the_name_is_whole_and_touches_neither_the_marker_nor_the_badge() {
        let mut seen = 0;
        let mut named = 0;
        for scale in [2.0f32, 1.0] {
            for machine in ["mini", "studio", "工作室", "render-farm-02"] {
                for doing in [None, Some("connecting")] {
                    for (rc, context, cap) in [
                        (true, Some(37), Some(Cap::Exact(500_000))),
                        (true, Some(5), None),
                        (false, Some(100), Some(Cap::About(970_000))),
                        (true, None, None),
                        (false, None, None),
                    ] {
                        for agents in [0, 3, 12] {
                            let text = on(machine, doing, label(rc, context, cap, agents));
                            let k = scale / 2.0;
                            for (aspect, height) in [
                                (0.0, 150.0),
                                (0.0, 95.0),
                                (0.0, 60.0),
                                (0.66, 0.0),
                                (1.34, 0.0),
                            ] {
                                let mut gone = false;
                                for width in (1..=440).rev() {
                                    let width = width as f32 * k;
                                    let high = if aspect > 0.0 {
                                        width * aspect
                                    } else {
                                        height * k
                                    };
                                    let room = scaled(Vec2::new(width, high), scale);
                                    let row = fit(&text, &room);
                                    seen += 1;
                                    let what = format!(
                                        "{} at {scale}: {:?} {:?} {:?}",
                                        room.preview,
                                        name(&row),
                                        mark(&row),
                                        row.badge.said()
                                    );
                                    // Once gone as the preview narrows, it
                                    // does not come back. (As it shrinks
                                    // with its shape kept, the margin is
                                    // rounded to whole pixels as it goes,
                                    // and may be one less a pixel later.)
                                    assert!(
                                        !(gone && aspect == 0.0 && row.machine.is_some()),
                                        "{what}"
                                    );
                                    let Some(on_it) = &row.machine else {
                                        gone = true;
                                        continue;
                                    };
                                    named += 1;
                                    // Whole, in the chip's colour.
                                    assert_eq!(Some(on_it), Named::of(&text).as_ref(), "{what}");
                                    let margin = room.margin();
                                    let rect = room.name_rect(on_it.cols());
                                    // Inside the preview by the margin, in
                                    // its lower half.
                                    assert_eq!(rect.min.x, margin, "{what}");
                                    assert!(rect.max.x + margin <= room.preview.x + 0.01, "{what}");
                                    assert!(rect.max.y <= room.preview.y - margin + 0.01, "{what}");
                                    assert!(rect.min.y >= room.preview.y / 2.0 - margin, "{what}");
                                    // The marker beside it, the margin
                                    // between them, and clear of the close
                                    // button by the marker's own rule.
                                    let marker = mark_size(&row, &room);
                                    let lead = row.lead(&room);
                                    assert_eq!(lead, rect.max.x - rect.min.x + margin, "{what}");
                                    let marker_right = margin + lead + marker.x;
                                    if marker.x > 0.0 {
                                        assert!(margin + lead - rect.max.x >= margin - 0.01);
                                        let below =
                                            room.preview.y - margin - marker.y >= room.button;
                                        let beside = marker_right <= room.preview.x - room.button;
                                        assert!(below || beside, "{what}");
                                        assert!(
                                            marker_right + margin <= room.preview.x + 0.01,
                                            "{what}"
                                        );
                                    }
                                    // The badge as far from whatever is
                                    // nearest it on the left.
                                    if !row.badge.is_empty() {
                                        let badge = room.badge_rect(row.badge.cols());
                                        let nearest = if marker.x > 0.0 {
                                            marker_right
                                        } else {
                                            rect.max.x
                                        };
                                        assert!(badge.min.x - nearest >= margin - 0.01, "{what}");
                                    }
                                    // A marker the preview had is kept,
                                    // and is no fuller than it was.
                                    let alone = marker_as_it_was(text.agents, &room);
                                    assert!(fullness(&row.agents) <= fullness(&alone), "{what}");
                                    assert!(
                                        alone == AgentsMark::None || row.agents != AgentsMark::None,
                                        "{what}"
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(seen > 100_000 && named > 30_000, "{seen} {named}");
    }

    #[test]
    fn the_name_keeps_out_of_signs_buttons_and_the_edge_marker_as_the_badge_does() {
        let text = on("studio", None, full(3));
        // A sign in the middle of a preview too small for both: no name,
        // and no badge; the marker as it is alone.
        let small = Room {
            middle: 48.0,
            ..room(Vec2::new(142.0, 95.0))
        };
        let row = Row::fitting(&text, 8, &small);
        assert_eq!(
            (
                row.machine.clone(),
                row.badge.is_empty(),
                row.line.is_none()
            ),
            (None, true, true)
        );
        assert_eq!(row.agents, AgentsMark::Count(" 3 ".into()));
        // One with room for both keeps both.
        let large = Room {
            middle: 52.0,
            ..room(Vec2::new(312.0, 208.0))
        };
        assert_eq!(name(&Row::fitting(&text, 8, &large)), "studio");
        // Nor the band across the top of a very low preview.
        let open = room(Vec2::new(300.0, 66.0));
        let banded = Room {
            band: open.margin() + open.cell.y,
            ..open
        };
        assert_eq!(name(&Row::fitting(&text, 8, &open)), "studio");
        assert_eq!(Row::fitting(&text, 8, &banded).machine, None);
        // The marker at an edge of a scrolled stack, over the bottom-left
        // corner: no name, as for a lack of room, and the badge is what it
        // would be without one.
        let wide = room(Vec2::new(312.0, 208.0));
        let corner = Room {
            hint: Some(Rect {
                min: Vec2::new(0.0, 150.0),
                max: Vec2::new(60.0, 208.0),
            }),
            ..wide
        };
        let row = Row::fitting(&text, 19, &corner);
        assert_eq!(row.machine, None);
        let without = Row::fitting(&full(3), 19, &corner);
        assert_eq!((row.agents, row.badge), (without.agents, without.badge));
        // One that ends four pixels short of it leaves it.
        let name_rect = wide.name_rect(6);
        let clear = Room {
            hint: Some(Rect {
                min: Vec2::new(name_rect.max.x + 4.0, 150.0),
                max: Vec2::new(name_rect.max.x + 40.0, 208.0),
            }),
            ..wide
        };
        assert!(!clear.name_hinted(6));
        // The buttons on a preview while the pointer is over it: only one
        // that would reach the name puts it out of sight for a while.
        let x = Rect {
            min: Vec2::new(262.0, 6.0),
            max: Vec2::new(306.0, 50.0),
        };
        assert!(!wide.name_makes_way(6, &[x]));
        // On a low, narrow preview the close button comes down beside the
        // name and reaches it; one that ends higher up does not.
        let low = room(Vec2::new(142.0, 60.0));
        let close = Rect {
            min: Vec2::new(92.0, 6.0),
            max: Vec2::new(136.0, 50.0),
        };
        assert!(low.name_makes_way(6, &[close]));
        let higher = Rect {
            min: Vec2::new(100.0, 6.0),
            max: Vec2::new(136.0, 20.0),
        };
        assert!(!low.name_makes_way(6, &[higher]));
        // While the name is out of sight, the marker goes back into the
        // corner (see `Workspace::marker_lead`): wherever it was clear of
        // the close button beside the name, it is clear of it there.
        for width in 1..=440 {
            for height in [60.0, 95.0, 150.0] {
                let room = room(Vec2::new(width as f32, height));
                let row = Row::fitting(&text, 8, &room);
                let size = mark_size(&row, &room);
                if row.machine.is_some() && size.x > 0.0 {
                    assert!(room.off_button(row.lead(&room), size));
                    assert!(room.off_button(0.0, size), "{room:?}");
                }
            }
        }
    }

    #[test]
    fn the_name_is_worked_out_again_when_the_machine_or_its_connection_changes() {
        let room = room(Vec2::new(312.0, 208.0));
        let up = on("studio", None, full(3));
        let mut kept = Kept::default();
        assert!(kept.settle(&up, room, 19));
        assert!(!kept.settle(&up, room, 19));
        assert_eq!(
            kept.row().machine.as_ref().map(|n| n.color),
            Some(CHIP_REMOTE)
        );
        let lead = kept.lead();
        assert_eq!(lead, room.plate(6) + room.margin());
        // The connection goes: the name is on the colour that says so.
        let down = on("studio", Some("reconnecting"), full(3));
        assert!(kept.settle(&down, room, 19));
        assert_eq!(
            kept.row().machine.as_ref().map(|n| n.color),
            Some(CHIP_OFFLINE)
        );
        assert!(!kept.settle(&down, room, 19));
        // The machine is renamed.
        let renamed = on("atelier", None, full(3));
        assert!(kept.settle(&renamed, room, 19));
        assert_eq!(name(kept.row()), "atelier");
        assert_eq!(kept.lead(), room.plate(7) + room.margin());
        // And a session here has none, and nothing to move its marker.
        assert!(kept.settle(&full(3), room, 19));
        assert_eq!((kept.row().machine.clone(), kept.lead()), (None, 0.0));
    }

    #[test]
    fn the_previews_of_a_real_window_name_the_machine_where_they_have_room() {
        let metrics = CellMetrics {
            width: 16,
            height: 30,
            baseline: 23.0,
            underline_y: 26.0,
            strike_y: 16.0,
            stroke: 2.0,
        };
        let says = |points: (u32, u32), windows: usize, sessions: usize| {
            let l = Layout::new((points.0 * 2, points.1 * 2), 2.0, 56.0, metrics, windows);
            let rows = l.stack_rows(&[sessions]);
            let cell_w = metrics.width as f32 * l.label_scale;
            let least = if rows.columns > 1 { 1.0 } else { 4.0 };
            let cols = (rows.cell_w / cell_w).floor().clamp(least, 200.0) as usize;
            let room = room(Vec2::new(l.tile.0, l.tile.1) * rows.scale);
            let text = on(
                "studio",
                None,
                label(true, Some(93), Some(Cap::Exact(500_000)), 3),
            );
            let row = Row::fitting(&text, cols, &room);
            let under = row.line.clone();
            format!(
                "{:.0}x{:.0}: {}|{}|{}|{}",
                room.preview.x,
                room.preview.y,
                name(&row),
                mark(&row),
                row.badge.said(),
                line(under.as_ref().unwrap_or(&text), cols)
            )
        };
        // One window up, with three sessions and with ten or twelve.
        assert_eq!(
            says((1300, 800), 1, 3),
            "312x205: studio| 3 |RC 93%|Fix cart total roun…"
        );
        assert_eq!(says((1300, 800), 1, 10), "142x94: studio|dot||Fix … 93%");
        assert_eq!(
            says((1728, 1000), 1, 3),
            "449x287: studio| 3 agents |RC 93%·500k|Fix cart total rounding"
        );
        assert_eq!(
            says((1728, 1000), 1, 12),
            "210x134: studio|dot|93%|Fix cart … RC"
        );
        // The narrowest previews there are have no room for it.
        assert_eq!(says((1000, 700), 1, 10), "99x75: |dot|93%|Fix c…");
        // Beside two windows, tall and narrow: the name and the marker,
        // and the line says the rest, as it always did.
        assert_eq!(
            says((1300, 800), 2, 3),
            "168x225: studio| 3 ||Fix cart tot… RC 93%"
        );
        assert_eq!(says((1300, 800), 2, 10), "76x102: | 3 ||Fix … 93%");
    }
}
