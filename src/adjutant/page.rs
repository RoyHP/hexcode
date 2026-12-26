//! What a picture of the window is made of, before anything is drawn: shapes and
//! words in their places, in the order they are drawn, and what a click on each
//! part does. All of it can be looked at without a window or a GPU, and is, in the
//! tests of `layout`.
//!
//! [`Flow`] puts things one under another in a column, as wide as it is told and as
//! long as it gets. Only what is in sight is made; of the rest there is only how
//! much room it takes.

use std::ops::Range;

use super::{
    Section, Target, Which,
    colours::{Colours, Hue, READ, Set},
    edit::Editor,
    model::RequestId,
    text::{self, wrap},
};
use crate::theme::Rgb;

/// Sizes that everything is laid out by, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    /// Pixels to a point.
    pub scale: f32,
    /// A cell of the app's font, and of the same font as titles are written in.
    pub cell: (f32, f32),
    pub title: (f32, f32),
}

impl Metrics {
    pub fn pt(&self, points: f32) -> f32 {
        (points * self.scale).round()
    }

    /// From one line of text to the next: a little further than in a terminal,
    /// for what is to be read and not only looked at.
    pub fn line(&self) -> f32 {
        (self.cell.1 * 1.26).round()
    }

    /// How many cells fit in so much room.
    pub fn cols(&self, width: f32) -> usize {
        (width / self.cell.0.max(1.0)).floor().clamp(1.0, 1000.0) as usize
    }

    pub fn wide(&self, cells: usize) -> f32 {
        cells as f32 * self.cell.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn has(&self, (x, y): (f32, f32)) -> bool {
        (self.x..self.right()).contains(&x) && (self.y..self.bottom()).contains(&y)
    }

    /// Smaller by so much on every side.
    pub fn inside(&self, by: f32) -> Self {
        Self::new(
            self.x + by,
            self.y + by,
            (self.w - 2.0 * by).max(0.0),
            (self.h - 2.0 * by).max(0.0),
        )
    }

    /// What of it is between two rows of the window.
    fn kept_to(&self, (top, bottom): (f32, f32)) -> Self {
        let y = self.y.max(top);
        Self {
            y,
            h: (self.bottom().min(bottom) - y).max(0.0),
            ..*self
        }
    }

    #[cfg(test)]
    pub fn meets(&self, other: &Rect) -> bool {
        let over = |a: (f32, f32), b: (f32, f32)| a.1.min(b.1) - a.0.max(b.0) > 0.5;
        over((self.x, self.right()), (other.x, other.right()))
            && over((self.y, self.bottom()), (other.y, other.bottom()))
    }
}

/// Some words in one way of writing.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Span {
    pub text: String,
    pub ink: Rgb,
    pub back: Option<Rgb>,
    pub bold: bool,
    pub under: bool,
}

impl Span {
    pub fn new(text: impl Into<String>, ink: Rgb) -> Self {
        Self {
            text: text.into(),
            ink,
            back: None,
            bold: false,
            under: false,
        }
    }

    pub fn bold(text: impl Into<String>, ink: Rgb) -> Self {
        Self {
            bold: true,
            ..Self::new(text, ink)
        }
    }
}

/// The rows of the window that something is kept to: whatever of it is outside
/// them is not drawn.
pub type Clip = Option<(f32, f32)>;

#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Shape {
        rect: Rect,
        radius: f32,
        fill: Option<Rgb>,
        edge: Option<(Rgb, f32)>,
        clip: Clip,
    },
    Words {
        /// Where the first row begins; how large it is follows from the rows.
        rect: Rect,
        rows: Vec<Vec<Span>>,
        title: bool,
        clip: Clip,
    },
}

impl Mark {
    pub fn fill(rect: Rect, radius: f32, fill: Rgb) -> Self {
        Mark::Shape {
            rect,
            radius,
            fill: Some(fill),
            edge: None,
            clip: None,
        }
    }

    pub fn boxed(rect: Rect, radius: f32, fill: Rgb, edge: (Rgb, f32)) -> Self {
        Mark::Shape {
            rect,
            radius,
            fill: Some(fill),
            edge: Some(edge),
            clip: None,
        }
    }

    fn moved(&mut self, dy: f32, kept: Clip) {
        let (Mark::Shape { rect, clip, .. } | Mark::Words { rect, clip, .. }) = self;
        rect.y += dy;
        *clip = kept;
    }
}

/// What can be typed into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Find,
    Prompt,
    Comment,
    /// The update that was written for a ticket, and the reply to whoever asked.
    Update,
    Reply,
    /// What the user says of how a request was treated.
    Tell,
    /// A new ticket's title and text.
    Title,
    Text,
    /// What the user says of themself; and of an order, when it is for a request
    /// and what is to be done then.
    About,
    When,
    Then,
    /// What is looked for in a list to choose from.
    Choose,
    MailClient,
    MailSecret,
    TicketsToken,
    ClaudeKey,
    Limit,
}

/// What something is chosen for from a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choosing {
    /// Where the chosen request is opened, and where an order has its opened.
    Request,
    Order,
    /// The list a new ticket goes in.
    List,
}

/// What a click does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Do {
    Find,
    Unassigned,
    Orders,
    Connections,
    CheckNow,
    /// Take the ticket that is suggested, or never again; leave one.
    Link(String),
    NotThis(String),
    Unlink(String),
    NewTicket,
    WritePrompt,
    /// Open a list to choose from, and what is chosen there.
    Choose(Choosing),
    Pick(Target),
    Nowhere,
    List(String),
    /// Have every request like this one opened where this one is.
    Always,
    HandOver,
    /// Type the prompt into the session once more: it did not get there.
    TypeAgain,
    GoTo,
    Dismiss,
    Restore,
    /// A page in the browser.
    Browse(String),
    /// What is quoted in a message, by its thread and its place in that.
    Quoted(String, usize),
    /// Open one of the messages before the last, or close it again; have those that
    /// are only counted shown, a line to each; and open or close all of a thread.
    Message(String, usize),
    Earlier(String),
    Whole(String),
    /// Go to the last message.
    Latest,
    Comment(String),
    SendComment(String),
    LeaveComment,
    SendUpdate(String),
    CopyReply,
    /// Put something that is attached to a message with the prompt: the thread, the
    /// message's place in it, and which; or take it away again.
    Attach(String, usize, String),
    Detach(String),
    /// In the form of a new ticket.
    AssignToMe,
    CreateTicket,
    LeaveForm,
    /// What the user said of a request is told; and what is done with the order
    /// that comes of it.
    Tell,
    SaveProposal,
    OnlyOnce,
    ChangeProposal,
    LeaveProposal,
    /// The standing orders.
    NewOrder,
    EditOrder(u64),
    RemoveOrder(u64),
    RemoveSurely(u64),
    MoveOrder(u64, usize),
    SaveOrder,
    LeaveOrder,
    /// The order that a request was treated by.
    SeeOrder(u64),
    ConnectMail,
    ConnectTickets,
    /// Look at the tickets of this workspace, by its id.
    ChooseWorkspace(String),
    ConnectClaude,
    /// Ask once more whether an account is to go, or no longer; and have it go.
    Disconnect(Which),
    DisconnectSurely(Which),
    SetLimit,
    Forget,
    ForgetSurely,
}

/// What is at a place in the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum On {
    Row(RequestId),
    Head(Section),
    Do(Do),
    Field(Field),
    /// Something that is over the rest and takes the click for itself.
    Nothing,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub rect: Rect,
    pub on: On,
}

/// Where a field's text is, for the pointer: its first cell, how many columns it
/// is laid out in, and how many of them are out of sight to the left.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldAt {
    pub field: Field,
    pub rect: Rect,
    pub text: (f32, f32),
    pub cols: usize,
    pub shift: usize,
    /// How many rows are in sight, for a page up or down.
    pub page: usize,
}

/// A part of the window that scrolls by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Area {
    List,
    Said,
    Todo,
    Orders,
    Connections,
    Menu,
}

impl Area {
    pub const COUNT: usize = 6;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AreaAt {
    pub area: Area,
    pub rect: Rect,
    /// How long all of it is.
    pub long: f32,
    /// How much of its foot something else lies over.
    pub covered: f32,
}

/// One picture of the window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub marks: Vec<Mark>,
    pub hits: Vec<Hit>,
    pub fields: Vec<FieldAt>,
    pub areas: Vec<AreaAt>,
    /// The caret, and the part of the window it is in.
    pub caret: Option<(Rect, Option<Area>)>,
    /// Where each request's line is in the list, from the top of all of it.
    pub lines: Vec<(RequestId, Range<f32>)>,
    /// And where each order is on their page.
    pub orders: Vec<(u64, Range<f32>)>,
    /// And each entry of a list to choose from in that.
    pub entries: Vec<Range<f32>>,
    /// Where the last message of the request that is shown begins, in the part of
    /// the window it is in.
    pub latest: Option<(Area, f32)>,
    /// Where each part of it is: its messages, its tickets and what there is to do.
    pub parts: Option<(Area, Vec<Part>)>,
    /// Everything in it that will be said otherwise by itself is so by then: in
    /// so many seconds.
    pub stale_in: Option<u64>,
}

/// A part of what is shown of a request, and where it is in its column.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// The thread of a message, and else nothing.
    pub thread: String,
    /// What a message is known by in its thread, or a ticket.
    pub mark: String,
    pub at: Range<f32>,
}

impl Page {
    pub fn hit(&self, at: (f32, f32)) -> Option<&On> {
        let hit = self.hits.iter().rev().find(|hit| hit.rect.has(at));
        hit.map(|hit| &hit.on)
    }

    pub fn area(&self, area: Area) -> Option<&AreaAt> {
        self.areas.iter().find(|a| a.area == area)
    }

    /// The part of the window under a point that scrolls.
    pub fn area_at(&self, at: (f32, f32)) -> Option<&AreaAt> {
        self.areas.iter().rev().find(|area| area.rect.has(at))
    }

    pub fn field(&self, field: Field) -> Option<&FieldAt> {
        self.fields.iter().find(|f| f.field == field)
    }

    /// Put a column into the window: at the top of `rect`, scrolled by `scroll`.
    pub fn take(&mut self, area: Area, rect: Rect, scroll: f32, flow: Flow) {
        let dy = rect.y - scroll;
        let clip = (rect.y, rect.bottom());
        for mut mark in flow.marks {
            mark.moved(dy, Some(clip));
            self.marks.push(mark);
        }
        for mut hit in flow.hits {
            hit.rect.y += dy;
            hit.rect = hit.rect.kept_to(clip);
            if hit.rect.h > 0.0 {
                self.hits.push(hit);
            }
        }
        for mut field in flow.fields {
            field.rect.y += dy;
            field.text.1 += dy;
            self.fields.push(field);
        }
        if let Some(mut caret) = flow.caret {
            caret.y += dy;
            self.caret = Some((caret, Some(area)));
        }
        if !flow.parts.is_empty() {
            self.parts = Some((area, flow.parts));
        }
        self.areas.push(AreaAt {
            area,
            rect,
            long: flow.y,
            covered: 0.0,
        });
        let ink = super::colours::mix(flow.set.ground, flow.set.strong, 0.28);
        self.bar(rect, scroll, flow.y, ink, flow.m);
    }

    /// A thin bar at the right of what is longer than its place, to show where in
    /// it one is.
    fn bar(&mut self, rect: Rect, scroll: f32, long: f32, ink: Rgb, m: Metrics) {
        if long <= rect.h + 1.0 || rect.h < m.pt(40.0) {
            return;
        }
        let h = (rect.h * rect.h / long).max(m.pt(24.0));
        let y = rect.y + (rect.h - h) * (scroll / (long - rect.h)).clamp(0.0, 1.0);
        let w = m.pt(3.0);
        let bar = Rect::new(rect.right() - w - m.pt(2.0), y, w, h);
        self.marks.push(Mark::fill(bar, w / 2.0, ink));
    }
}

/// How a button looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Plain,
    /// The one that hands over to Claude Code.
    HandOver,
    /// What is most likely wanted of several, and what is up now.
    First,
    Up,
    /// It takes something away for good.
    Danger,
    /// It cannot be pressed now.
    Off,
}

pub struct Button<'a> {
    pub words: &'a str,
    pub does: Do,
    pub look: Look,
}

impl<'a> Button<'a> {
    pub fn new(words: &'a str, does: Do) -> Self {
        Self {
            words,
            does,
            look: Look::Plain,
        }
    }

    pub fn first(words: &'a str, does: Do) -> Self {
        Self {
            look: Look::First,
            ..Self::new(words, does)
        }
    }

    /// One that can be pressed only if `on`.
    pub fn when(words: &'a str, does: Do, on: bool) -> Self {
        Self {
            look: if on { Look::Plain } else { Look::Off },
            ..Self::new(words, does)
        }
    }
}

/// How a field that is typed into is laid out.
pub struct Typed<'a> {
    pub field: Field,
    pub editor: &'a Editor,
    /// It has the keyboard.
    pub keyboard: bool,
    /// It is at least so many rows high.
    pub least: usize,
    /// What is said in it while there is nothing in it.
    pub empty: &'a str,
}

/// How many rows of a long text are drawn as one picture: scrolling draws none
/// of them again.
const CHUNK: usize = 16;

/// A column that things are put into one under another.
pub struct Flow<'a> {
    pub m: Metrics,
    pub colours: &'a Colours,
    pub set: Set,
    pub x: f32,
    pub w: f32,
    /// Where the next thing goes: how long the column is so far.
    pub y: f32,
    /// The part of the column that is in sight.
    pub seen: Range<f32>,
    pub hover: Option<&'a On>,
    pub marks: Vec<Mark>,
    pub hits: Vec<Hit>,
    pub fields: Vec<FieldAt>,
    pub caret: Option<Rect>,
    pub parts: Vec<Part>,
}

impl<'a> Flow<'a> {
    pub fn new(
        m: Metrics,
        colours: &'a Colours,
        set: Set,
        (x, w): (f32, f32),
        seen: Range<f32>,
        hover: Option<&'a On>,
    ) -> Self {
        Self {
            m,
            colours,
            set,
            x,
            w,
            y: 0.0,
            seen,
            hover,
            marks: Vec::new(),
            hits: Vec::new(),
            fields: Vec::new(),
            caret: None,
            parts: Vec::new(),
        }
    }

    pub fn gap(&mut self, points: f32) {
        self.y += self.m.pt(points);
    }

    /// What was put into the column since `from` is one part of it.
    pub fn part(&mut self, thread: &str, mark: String, from: f32) {
        self.parts.push(Part {
            thread: thread.to_owned(),
            mark,
            at: from..self.y,
        });
    }

    pub fn in_sight(&self, y: f32, h: f32) -> bool {
        y + h > self.seen.start && y < self.seen.end
    }

    pub fn cols(&self) -> usize {
        self.m.cols(self.w)
    }

    fn mark(&mut self, mark: Mark, y: f32, h: f32) {
        if self.in_sight(y, h) {
            self.marks.push(mark);
        }
    }

    /// One row of words at a place, no wider than `room` cells: what is too much
    /// of the last of them is left out. Returns how many cells it takes.
    pub fn words(&mut self, x: f32, y: f32, spans: Vec<Span>, room: usize) -> usize {
        let mut left = room;
        let mut kept = Vec::with_capacity(spans.len());
        for mut span in spans {
            if left == 0 {
                break;
            }
            let wide = text::width(&span.text);
            if wide > left {
                span.text = text::cut(&span.text, left);
            }
            left -= text::width(&span.text).min(left);
            kept.push(span);
        }
        let used = room - left;
        let line = self.m.line();
        let rect = Rect::new(x, y, self.m.wide(used), line);
        let words = Mark::Words {
            rect,
            rows: vec![kept],
            title: false,
            clip: None,
        };
        if used > 0 {
            self.mark(words, y, line);
        }
        used
    }

    /// Words that end at `right`. Returns where they begin.
    pub fn words_right(&mut self, right: f32, y: f32, span: Span, room: usize) -> f32 {
        let text = text::cut(&span.text, room);
        let x = right - self.m.wide(text::width(&text));
        self.words(x, y, vec![Span { text, ..span }], room);
        x
    }

    /// A text of any length, in as many rows as it takes.
    pub fn text(&mut self, text: &str, ink: Rgb, bold: bool) {
        let line = self.m.line();
        // (What it says is broken into rows even where it is out of sight: only
        // so is it known how long it is.)
        let rows = wrap(text, self.cols());
        for chunk in rows.chunks(CHUNK) {
            let h = chunk.len() as f32 * line;
            if self.in_sight(self.y, h) {
                let row = |r: &Range<usize>| {
                    vec![Span {
                        bold,
                        ..Span::new(text[r.clone()].trim_end(), ink)
                    }]
                };
                let rows: Vec<Vec<Span>> = chunk.iter().map(row).collect();
                let widest = chunk
                    .iter()
                    .map(|r| text::width(text[r.clone()].trim_end()))
                    .max()
                    .unwrap_or(0);
                self.marks.push(Mark::Words {
                    rect: Rect::new(self.x, self.y, self.m.wide(widest), h),
                    rows,
                    title: false,
                    clip: None,
                });
            }
            self.y += h;
        }
    }

    /// A tag in colours of its own. Returns how wide it is.
    pub fn tag_in(&mut self, x: f32, y: f32, words: &str, (ink, behind): (Rgb, Rgb)) -> f32 {
        let w = self.tag_width(words);
        let line = self.m.line();
        let rect = Rect::new(x, y, w, line);
        self.mark(Mark::fill(rect, self.m.pt(4.0), behind), y, line);
        let span = Span::bold(words, ink);
        self.words(x + self.m.pt(6.0), y, vec![span], text::width(words));
        w
    }

    pub fn tag_width(&self, words: &str) -> f32 {
        self.m.wide(text::width(words)) + 2.0 * self.m.pt(6.0)
    }

    /// A tag with its left edge at `x`, on a line of text at `y`. Returns how
    /// wide it is.
    pub fn tag(&mut self, x: f32, y: f32, words: &str, hue: Hue) -> f32 {
        let (ink, behind) = self.set.tag(hue);
        let w = self.tag_width(words);
        let line = self.m.line();
        let rect = Rect::new(x, y, w, line);
        let radius = self.m.pt(4.0);
        self.mark(Mark::fill(rect, radius, behind), y, line);
        self.words(
            x + self.m.pt(6.0),
            y,
            vec![Span::new(words, ink)],
            text::width(words),
        );
        w
    }

    /// Tags that end at `right`, the last of them there. As many as fit in
    /// `room`, the last first. Returns where they begin.
    pub fn tags_right(&mut self, right: f32, y: f32, tags: &[(String, Hue)], room: f32) -> f32 {
        let gap = self.m.pt(8.0);
        let mut x = right;
        for (words, hue) in tags.iter().rev() {
            let w = self.tag_width(words);
            if right - (x - w) > room {
                break;
            }
            x -= w;
            self.tag(x, y, words, *hue);
            x -= gap;
        }
        if x < right { x + gap } else { x }
    }

    pub fn button_height(&self) -> f32 {
        self.m.line() + 2.0 * self.m.pt(5.0)
    }

    pub fn button_width(&self, words: &str) -> f32 {
        self.m.wide(text::width(words)) + 2.0 * self.m.pt(11.0)
    }

    /// A button at a place. What its words are cut to is what `most` pixels hold.
    pub fn button_at(&mut self, x: f32, y: f32, button: &Button, most: f32) -> f32 {
        let pad = self.m.pt(11.0);
        let words = text::cut(button.words, self.m.cols(most - 2.0 * pad));
        let bold = matches!(button.look, Look::HandOver | Look::First);
        let w = self.button_width(&words);
        let h = self.button_height();
        let rect = Rect::new(x, y, w, h);
        let on = On::Do(button.does.clone());
        let pointed = self.hover == Some(&on);
        let (ink, behind) = match button.look {
            Look::Plain if pointed => (self.set.strong, self.set.pointed),
            Look::Plain => (self.set.text, self.set.button),
            Look::HandOver => {
                let (ink, behind, lit) = self.colours.hand_over;
                (ink, if pointed { lit } else { behind })
            }
            Look::First => self.colours.first(pointed),
            Look::Up => {
                let behind = super::colours::plain(self.set.soft, self.set.ground, READ);
                (self.set.ground, behind)
            }
            Look::Danger => self.set.tag(Hue::Red),
            Look::Off => (self.set.soft, self.set.button),
        };
        self.mark(Mark::fill(rect, self.m.pt(6.0), behind), y, h);
        let span = Span {
            bold,
            ..Span::new(words.clone(), ink)
        };
        self.words(x + pad, y + self.m.pt(5.0), vec![span], text::width(&words));
        self.hits.push(Hit {
            rect,
            // (One that cannot be pressed takes the click and does nothing.)
            on: if button.look == Look::Off {
                On::Nothing
            } else {
                on
            },
        });
        w
    }

    /// Buttons in a row, and in another where there is no more room.
    pub fn buttons(&mut self, buttons: &[Button]) {
        let (gap, h) = (self.m.pt(8.0), self.button_height());
        let mut x = self.x;
        for button in buttons {
            let w = self.button_width(button.words).min(self.w);
            if x > self.x && x + w > self.x + self.w {
                x = self.x;
                self.y += h + gap;
            }
            x += self.button_at(x, self.y, button, self.w) + gap;
        }
        if !buttons.is_empty() {
            self.y += h;
        }
    }

    /// A field to type into, as wide as the column.
    pub fn field(&mut self, typed: Typed) {
        let (pad_x, pad_y) = if typed.editor.is_one_line() {
            (self.m.pt(10.0), self.m.pt(5.0))
        } else {
            (self.m.pt(13.0), self.m.pt(11.0))
        };
        let line = self.m.line();
        // (A cell is kept for the caret after the last character of a row.)
        let cols = self.m.cols(self.w - 2.0 * pad_x).saturating_sub(1).max(1);
        let laid = typed.editor.laid(cols);
        let rows = laid.rows.len().max(typed.least);
        let h = rows as f32 * line + 2.0 * pad_y;
        let rect = Rect::new(self.x, self.y, self.w, h);
        let edge = if typed.keyboard {
            (self.colours.outline, self.m.scale.max(1.0).round() * 1.5)
        } else {
            (self.set.field_edge, self.m.scale.max(1.0).round())
        };
        let behind = self.colours.field.ground;
        let boxed = Mark::boxed(rect, self.m.pt(7.0), behind, edge);
        self.mark(boxed, self.y, h);
        let (ink, soft) = (self.colours.field.text, self.colours.field.soft);
        let picked = self.set.picked;
        // (Of a line that is longer than the field, the part the caret is in.)
        let shift = if typed.editor.is_one_line() {
            laid.caret.1.saturating_sub(cols)
        } else {
            0
        };
        let text_at = (self.x + pad_x, self.y + pad_y);
        if laid.text.is_empty() {
            let said = vec![Span::new(typed.empty, soft)];
            self.words(text_at.0, text_at.1, said, cols);
        }
        let row_spans = |row: &Range<usize>| -> Vec<Span> {
            let part = &laid.text[row.clone()];
            let part = part.strip_suffix('\n').unwrap_or(part);
            let mut spans: Vec<Span> = Vec::new();
            let mut column = 0;
            for glyph in text::glyphs(part) {
                let from = column;
                column += usize::from(glyph.cells);
                if from < shift || column > shift + cols + 1 {
                    continue;
                }
                let at = row.start + glyph.from;
                let back = laid.selected.contains(&at).then_some(picked);
                let under = laid.composed.contains(&at);
                let text = &part[glyph.from..glyph.to];
                match spans.last_mut() {
                    Some(last) if last.back == back && last.under == under => {
                        last.text.push_str(text);
                    }
                    _ => spans.push(Span {
                        back,
                        under,
                        ..Span::new(text, ink)
                    }),
                }
            }
            // (A line break that is selected is seen to be.)
            let end = row.end;
            if laid.selected.contains(&end) && laid.text[end..].starts_with('\n') {
                spans.push(Span {
                    back: Some(picked),
                    ..Span::new(" ", ink)
                });
            }
            spans
        };
        for (n, chunk) in laid.rows.chunks(CHUNK).enumerate() {
            let y = text_at.1 + (n * CHUNK) as f32 * line;
            let high = chunk.len() as f32 * line;
            if !self.in_sight(y, high) || laid.text.is_empty() {
                continue;
            }
            self.marks.push(Mark::Words {
                rect: Rect::new(text_at.0, y, self.m.wide(cols + 1), high),
                rows: chunk.iter().map(row_spans).collect(),
                title: false,
                clip: None,
            });
        }
        if typed.keyboard {
            let (row, column) = laid.caret;
            let column = (column - shift.min(column)).min(cols);
            let w = (self.m.scale * 1.5).round().max(1.0);
            let caret = Rect::new(
                text_at.0 + self.m.wide(column),
                text_at.1 + row as f32 * line + ((line - self.m.cell.1) / 2.0).floor(),
                w,
                self.m.cell.1,
            );
            self.caret = Some(caret);
            let mark = Mark::fill(caret, 0.0, self.colours.field.strong);
            self.mark(mark, caret.y, caret.h);
        }
        self.hits.push(Hit {
            rect,
            on: On::Field(typed.field),
        });
        self.fields.push(FieldAt {
            field: typed.field,
            rect,
            text: text_at,
            cols,
            shift,
            page: ((self.seen.end - self.seen.start).min(h) / line) as usize,
        });
        self.y += h;
    }

    /// Something in a box of its own: `put` puts it there, and the box is as high
    /// as that comes to. `dashed`: it is only a suggestion.
    pub fn boxed(
        &mut self,
        fill: Rgb,
        edge: (Rgb, f32),
        dashed: bool,
        put: impl FnOnce(&mut Self),
    ) {
        let (pad_x, pad_y) = (self.m.pt(13.0), self.m.pt(11.0));
        let (x, w, top) = (self.x, self.w, self.y);
        let at = self.marks.len();
        self.x += pad_x;
        self.w = (self.w - 2.0 * pad_x).max(1.0);
        self.y += pad_y;
        put(self);
        self.y += pad_y;
        (self.x, self.w) = (x, w);
        let rect = Rect::new(x, top, w, self.y - top);
        if !self.in_sight(top, rect.h) {
            return;
        }
        let radius = self.m.pt(8.0);
        let mut under = vec![Mark::boxed(rect, radius, fill, edge)];
        if dashed {
            under.extend(self.gaps(rect, radius, edge.1, fill));
        }
        self.marks.splice(at..at, under);
    }

    /// What makes a line round a box a row of dashes: pieces of it in the colour
    /// of the box. (The corners stay whole.)
    fn gaps(&self, rect: Rect, radius: f32, edge: f32, fill: Rgb) -> Vec<Mark> {
        let (dash, gap) = (self.m.pt(4.0), self.m.pt(3.0));
        let mut out = Vec::new();
        let mut along = |from: f32, to: f32, place: &dyn Fn(f32) -> Rect| {
            let count = ((to - from - gap) / (dash + gap))
                .floor()
                .clamp(0.0, 2000.0);
            // (So that it begins and ends alike.)
            let every = (to - from - gap) / count.max(1.0);
            for n in 0..=(count as usize) {
                let at = (from + n as f32 * every).round();
                out.push(Mark::fill(place(at), 0.0, fill));
            }
        };
        let (left, right) = (rect.x + radius, rect.right() - radius);
        along(left, right, &|at| Rect::new(at, rect.y, gap, edge));
        along(left, right, &|at| {
            Rect::new(at, rect.bottom() - edge, gap, edge)
        });
        // (Of a very high box only the part in sight.)
        let (top, bottom) = (rect.y + radius, rect.bottom() - radius);
        along(top, bottom, &|at| Rect::new(rect.x, at, edge, gap));
        along(top, bottom, &|at| {
            Rect::new(rect.right() - edge, at, edge, gap)
        });
        out
    }
}
