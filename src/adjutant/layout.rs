//! How the window is laid out: what is where in it, for any size of window and
//! anything there is to show.
//!
//! In a wide window the requests are a list on the dark ground, and the one that is
//! chosen runs into a big window beside it, which holds all there is of it: one line
//! goes round both, and there is none between them. What was said is on its left, and
//! what to do about it on its right. In a narrow one there is one column, and the
//! request that is chosen is opened in its place in it.

use std::{ops::Range, time::SystemTime};

use super::{
    AccountState, Draft, Linked, Message, Order, Place, Request, Section, SessionState, Target,
    Thread, Ticket, Which,
    colours::{Colours, Hue, Set},
    edit::Editor,
    page::{
        Area, Button, Choosing, Do, Field, Flow, Hit, Look, Mark, Metrics, On, Page, Rect, Span,
        Typed,
    },
    text,
    window::{ATTACHED_MOST, Entry, Front, Getting, OrderForm, Stopped, Why, Window},
};

/// Under this width, in points, there is one column; and under so many cells,
/// where the font is a large one.
const NARROW: f32 = 1100.0;
const NARROW_CELLS: usize = 132;

/// Of a thread with more messages than this, those in the middle are only counted; and
/// how many of the last have a line of their own all the same.
pub const MESSAGES_LISTED: usize = 6;
const MESSAGES_LATE: usize = 3;
/// How wide the list is: a part of the window, and in cells.
const LIST: f32 = 0.26;
const LIST_CELLS: (usize, usize) = (34, 54);
/// How much of the big window the conversation has.
const SAID: f32 = 0.55;
/// The line round what is chosen, and how round its corners are, in points.
const EDGE: f32 = 1.5;
const RADIUS: f32 = 10.0;
/// How round the line is where it turns from the list into the big window.
const TURN: f32 = 6.0;
/// How high a list to choose from is at the most, in points.
const CHOOSER: f32 = 520.0;

/// A window as it is laid out.
struct Frame<'a> {
    m: Metrics,
    size: (f32, f32),
    /// How high the window's title bar is, which lies over the content.
    inset: f32,
    win: &'a Window,
    colours: &'a Colours,
    now: SystemTime,
    page: Page,
}

pub fn is_wide(m: Metrics, width: f32) -> bool {
    width >= m.pt(NARROW).max(m.wide(NARROW_CELLS))
}

/// The window as it is to be drawn.
pub fn page(win: &Window, colours: &Colours, now: SystemTime) -> Page {
    let mut frame = Frame {
        m: win.metrics,
        size: win.size,
        inset: win.inset,
        win,
        colours,
        now,
        page: Page::default(),
    };
    let (top, bottom) = frame.surroundings();
    if is_wide(win.metrics, win.size.0) {
        frame.wide(top, bottom);
    } else {
        frame.narrow(top, bottom);
    }
    frame.chooser();
    frame.page
}

// ---- in words --------------------------------------------------------------

/// What a project is called: the last of its folder's name.
pub fn folder_of(place: &Place) -> &str {
    let dir = place.dir.trim_end_matches('/');
    let name = dir.rsplit('/').next().filter(|name| !name.is_empty());
    name.unwrap_or("/")
}

/// The machine a project is on, by its name in the settings.
pub fn machine_name(place: &Place) -> &str {
    place.machine.as_deref().unwrap_or("this Mac")
}

/// Both, in a sentence.
pub fn place_name(place: &Place) -> String {
    match &place.machine {
        Some(machine) => format!("{} on {machine}", folder_of(place)),
        None => folder_of(place).to_owned(),
    }
}

/// The project that something is opened in.
pub fn place_in(target: &Target) -> &Place {
    match target {
        Target::New(place) | Target::Conversation { place, .. } => place,
    }
}

/// What a place to open something in is called, for short.
pub fn target_name(target: &Target) -> &str {
    match target {
        Target::Conversation { name, .. } if !name.trim().is_empty() => name.trim(),
        Target::Conversation { .. } => "a conversation",
        Target::New(place) => folder_of(place),
    }
}

/// And in a sentence.
pub fn target_words(target: &Target) -> String {
    match target {
        Target::New(place) => format!("a new session in {}", place_name(place)),
        Target::Conversation { place, .. } => {
            format!(
                "the session “{}” in {}",
                target_name(target),
                place_name(place)
            )
        }
    }
}

/// How many messages there are in a request's mail.
fn mails(request: &Request) -> usize {
    let threads = request.threads.iter();
    threads.map(|t| t.messages.len() + t.left_out).sum()
}

fn state_tag(state: SessionState) -> Option<(&'static str, Hue)> {
    match state {
        SessionState::Ready => Some(("not sent yet", Hue::Grey)),
        SessionState::Working => Some(("working", Hue::Orange)),
        SessionState::Asks => Some(("Claude asks", Hue::Amber)),
        SessionState::Done => Some(("Claude is done", Hue::Green)),
        SessionState::Closed => None,
    }
}

/// The same as far as it is known: of a session on a machine that is offline, what was
/// the last to be heard, and not as if it were so now.
fn session_tag(session: &Linked) -> Option<(&'static str, Hue)> {
    let away = session.unreachable && session.state != SessionState::Closed;
    match session.state {
        SessionState::Working if away => Some(("was working", Hue::Grey)),
        SessionState::Asks if away => Some(("was asking", Hue::Grey)),
        SessionState::Closed if session.moved_on => Some(("moved on", Hue::Grey)),
        state => state_tag(state),
    }
}

/// What a request is made of, as tags: its mail, its ticket and its session.
pub fn tags(request: &Request) -> Vec<(String, Hue)> {
    let mut tags = Vec::new();
    if !request.threads.is_empty() {
        let words = match mails(request) {
            0 | 1 => "mail".to_owned(),
            n => format!("mail {n}"),
        };
        tags.push((words, Hue::Blue));
    }
    if let Some(ticket) = request.tickets.first() {
        let mut words = text::cut(&ticket.name, 14);
        if request.tickets.len() > 1 {
            words.push_str(&format!(" +{}", request.tickets.len() - 1));
        }
        tags.push((words, Hue::Purple));
    }
    // (What a session did does not go with it: an update or a reply is still here.)
    let left = |draft: &Draft| !matches!(draft, Draft::None);
    let done = left(&request.update) || left(&request.reply);
    let closed = |s: &Linked| s.state == SessionState::Closed && !s.moved_on && done;
    if request.session.as_ref().is_some_and(closed) {
        tags.push(("done, closed".to_owned(), Hue::Grey));
    }
    if let Some((words, hue)) = request.session.as_ref().and_then(session_tag) {
        tags.push((words.to_owned(), hue));
    }
    tags
}

/// Who a request is of, or who it waits for.
fn whose(request: &Request) -> String {
    let who = request.who.trim();
    if who.is_empty() {
        let ticket = !request.tickets.is_empty() && request.session.is_none();
        return if ticket { "ClickUp" } else { "" }.to_owned();
    }
    if request.section == Section::Waiting {
        format!("you asked {who}")
    } else {
        who.to_owned()
    }
}

/// The project a request is for: where its session is, or where one would be.
fn place_for(win: &Window, request: &Request) -> Option<Place> {
    if let Some(session) = &request.session {
        return Some(session.place.clone());
    }
    win.target_of(request)
        .map(|target| place_in(&target).clone())
}

/// Everybody who wrote in a request's mail, the user last, as "you".
fn people(request: &Request) -> String {
    let mut names: Vec<&str> = Vec::new();
    let mut own = false;
    for message in request.threads.iter().flat_map(|t| &t.messages) {
        let name = writer(message);
        own |= message.own;
        if !message.own && !names.contains(&name) {
            names.push(name);
        }
    }
    if own {
        names.push("you");
    }
    names.join(", ")
}

fn writer(message: &Message) -> &str {
    match (message.own, message.from.trim(), message.address.trim()) {
        (true, ..) => "you",
        (_, "", "") => "somebody",
        (_, "", address) => address,
        (_, name, _) => name,
    }
}

/// The dot and the colour of a section's heading.
fn section_hue(section: Section) -> Hue {
    match section {
        Section::NeedsYou => Hue::Blue,
        Section::Working => Hue::Orange,
        _ => Hue::Grey,
    }
}

impl<'a> Frame<'a> {
    fn flow(&self, set: &Set, x: f32, w: f32, seen: Range<f32>) -> Flow<'a> {
        Flow::new(
            self.m,
            self.colours,
            set.clone(),
            (x, w),
            seen,
            self.win.hover.as_ref(),
        )
    }

    /// Say that the picture is out of date in so many seconds, if nothing says
    /// so sooner.
    fn stale_in(&mut self, seconds: u64) {
        let page = &mut self.page;
        page.stale_in = Some(page.stale_in.map_or(seconds, |s| s.min(seconds)));
    }

    fn edge(&self) -> f32 {
        self.m.pt(EDGE).max(1.0)
    }

    // ---- around it ---------------------------------------------------------

    /// The title, the row of buttons under it and the line at the foot. Returns
    /// what is left between them: where the list may begin, and the big window,
    /// and where both end.
    fn surroundings(&mut self) -> ((f32, f32), f32) {
        let m = self.m;
        let (w, h) = self.size;
        let line = m.line();
        let set = self.colours.around.clone();
        let win = self.win;
        // (The title bar's row is the system's to take the window by: nothing in
        // it is to be clicked.)
        let bar = self.inset.max(line + m.pt(8.0));
        let y = ((bar - line) / 2.0).round();
        let left = if self.inset > 0.0 {
            m.pt(92.0)
        } else {
            m.pt(18.0)
        };
        let mut flow = self.flow(&set, left, w - left, 0.0..h);
        let room = m.cols(w - left - m.pt(18.0));
        let used = flow.words(left, y, vec![Span::bold("Adjutant", set.strong)], room);
        let checked = checked(win, self.now);
        flow.words_right(
            w - m.pt(18.0),
            y,
            Span::new(checked, set.soft),
            room.saturating_sub(used + 2),
        );
        // The row of buttons.
        let row = bar + m.pt(4.0);
        let high = flow.button_height();
        let right = w - m.pt(16.0);
        let edge = m.pt(16.0);
        let wide = is_wide(m, w);
        let from = if wide {
            let (x, wide) = self.list_place();
            x + wide + m.pt(15.0)
        } else {
            edge
        };
        if let Some(find) = &win.find {
            let most = (right - from).min(m.wide(60)).max(1.0);
            flow.x = right - most;
            flow.w = most;
            flow.y = row;
            flow.field(Typed {
                field: Field::Find,
                editor: find,
                keyboard: win.has_keyboard(Field::Find),
                least: 1,
                empty: "find in titles, people and text",
            });
        } else {
            let on = if win.view.unassigned { "on" } else { "off" };
            // (What there is room for: the shortest forms are for the largest
            // fonts in the smallest windows.)
            let forms = [
                [
                    "check now".to_owned(),
                    "find ⌘F".to_owned(),
                    format!("unassigned tickets: {on}"),
                    "standing orders".to_owned(),
                    "connections".to_owned(),
                ],
                [
                    "check".to_owned(),
                    "find".to_owned(),
                    format!("unassigned: {on}"),
                    "orders".to_owned(),
                    "connections".to_owned(),
                ],
                [
                    "check".to_owned(),
                    "find".to_owned(),
                    "unassigned".to_owned(),
                    "orders".to_owned(),
                    "connect".to_owned(),
                ],
                [
                    String::new(),
                    "find".to_owned(),
                    String::new(),
                    "orders".to_owned(),
                    "connect".to_owned(),
                ],
            ];
            let does = [
                Do::CheckNow,
                Do::Find,
                Do::Unassigned,
                Do::Orders,
                Do::Connections,
            ];
            let up = [
                false,
                false,
                // (Where there is no room to say it.)
                win.view.unassigned,
                win.page() == Front::Orders,
                win.page() == Front::Connections,
            ];
            let gap = m.pt(8.0);
            let long = |form: &[String; 5]| -> f32 {
                let form = form.iter().filter(|words| !words.is_empty());
                form.map(|words| flow.button_width(words) + gap).sum()
            };
            let fits = forms.iter().find(|form| long(form) - gap <= right - from);
            let form = fits.unwrap_or(&forms[3]).clone();
            let mut x = (right - long(&form) + gap).max(from);
            for ((words, does), up) in form.iter().zip(does).zip(up) {
                if words.is_empty() || x >= right {
                    continue;
                }
                let button = Button {
                    words,
                    does,
                    look: if up && !words.contains(':') {
                        Look::Up
                    } else {
                        Look::Plain
                    },
                };
                x += flow.button_at(x, row, &button, right - x) + gap;
            }
        }
        // The foot: the keys, or what is to be said in their place; and what it
        // has cost.
        let foot = h - m.pt(8.0) - line;
        let spent = win.view.spent;
        let cost = if spent.limit > 0 {
            format!(
                "this month {} of {} USD",
                text::dollars(spent.month),
                text::dollars(spent.limit)
            )
        } else {
            format!("this month {} USD", text::dollars(spent.month))
        };
        let over = spent.limit > 0 && spent.month >= spent.limit;
        let ink = if over { set.ink(Hue::Red) } else { set.soft };
        let all = m.cols(w - 2.0 * edge);
        let begins = flow.words_right(right, foot, Span::new(cost, ink), all);
        let room = m.cols((begins - edge - m.pt(16.0)).max(1.0));
        let (said, ink) = match win.said() {
            Some((said, hue)) => (said, set.ink(hue)),
            None => (win.hints(wide), set.soft),
        };
        if begins - edge > m.wide(10) {
            flow.words(edge, foot, vec![Span::new(said, ink)], room);
        }
        let (marks, hits) = (flow.marks, flow.hits);
        let (fields, caret) = (flow.fields, flow.caret);
        self.page.marks.extend(marks);
        self.page.hits.extend(hits);
        self.page.fields.extend(fields);
        self.page.caret = caret.map(|caret| (caret, None));
        if let Some(at) = win.view.checked {
            let past = text::since(at, self.now).as_secs();
            self.stale_in(60 - past % 60);
        }
        let list = if wide {
            bar + m.pt(6.0)
        } else {
            row + high + m.pt(8.0)
        };
        ((list, row + high + m.pt(8.0)), foot - m.pt(8.0))
    }

    /// Where the list is from the left, and how wide.
    fn list_place(&self) -> (f32, f32) {
        let m = self.m;
        let (least, most) = LIST_CELLS;
        let wide = (self.size.0 * LIST).clamp(m.wide(least), m.wide(most));
        (m.pt(16.0), wide.round())
    }

    // ---- the list ----------------------------------------------------------

    /// A section's heading: a bar, with how many there are in it.
    fn head(&self, flow: &mut Flow, section: Section, count: usize, folded: bool) {
        let m = self.m;
        let h = m.line() + m.pt(10.0);
        let (ink, behind) = flow.set.bar(section_hue(section));
        let rect = Rect::new(flow.x, flow.y, flow.w, h);
        let on = On::Head(section);
        let radius = m.pt(6.0);
        flow.marks.push(if flow.hover == Some(&on) {
            Mark::boxed(rect, radius, behind, (ink, m.scale.max(1.0).round()))
        } else {
            Mark::fill(rect, radius, behind)
        });
        let y = flow.y + m.pt(5.0);
        let dot = m.pt(9.0);
        let middle = flow.y + (h - dot) / 2.0;
        let dot = Rect::new(flow.x + m.pt(10.0), middle.round(), dot, dot);
        flow.marks.push(Mark::fill(
            dot,
            dot.w / 2.0,
            flow.set.ink(section_hue(section)),
        ));
        let arrow = if folded {
            " ▸"
        } else if section.folded() {
            " ▾"
        } else {
            ""
        };
        let right = flow.x + flow.w - m.pt(10.0);
        let count = Span::new(format!("{count}{arrow}"), ink);
        let begins = flow.words_right(right, y, count, 12);
        let x = flow.x + m.pt(28.0);
        let room = m.cols((begins - x - m.pt(8.0)).max(1.0));
        flow.words(x, y, vec![Span::bold(section.title(), ink)], room);
        flow.hits.push(Hit { rect, on });
        flow.y += h;
    }

    /// When a request changed or is due, and whether that is pressing.
    fn time_of(&self, request: &Request) -> (String, bool) {
        if let Some(at) = request.due {
            let (words, pressing) = text::due(at, self.now);
            if pressing && request.section != Section::Nothing {
                return (words, true);
            }
        }
        let at = match &request.session {
            Some(s) if s.state != SessionState::Closed => self.win.since(request.id),
            _ => None,
        };
        let at = at.or(request.changed);
        (
            at.map_or(String::new(), |at| text::ago(text::since(at, self.now))),
            false,
        )
    }

    fn row_height(&self) -> f32 {
        2.0 * self.m.line() + 2.0 * self.m.pt(9.0)
    }

    /// The words of a request's line in the list, which begins at the flow's
    /// place.
    fn row(&self, flow: &mut Flow, request: &Request, chosen: bool, inline: bool) {
        let m = self.m;
        let line = m.line();
        let x = flow.x + m.pt(16.0);
        let right = flow.x + flow.w - m.pt(8.0);
        let y = flow.y + m.pt(9.0);
        let (strong, text_ink, soft) = (flow.set.strong, flow.set.text, flow.set.soft);
        let (time, pressing) = self.time_of(request);
        let time_ink = if pressing {
            flow.set.ink(Hue::Red)
        } else {
            soft
        };
        let mut end = right;
        if !time.is_empty() {
            end = flow.words_right(right, y, Span::new(time, time_ink), 20) - m.pt(10.0);
        }
        let tags = tags(request);
        // (In the narrow form the tags are beside the time.)
        let tags_y = if inline { y } else { y + line };
        let tags_end = if inline { end } else { right };
        let room = (tags_end - x) * if inline { 0.5 } else { 0.72 };
        let begins = flow.tags_right(tags_end, tags_y, &tags, room) - m.pt(10.0);
        let title_end = if inline { begins } else { end };
        let whose_end = if inline { right } else { begins };
        if request.unseen {
            let dot = m.pt(7.0);
            let at = Rect::new(
                flow.x + m.pt(5.0),
                (y + (line - dot) / 2.0).round(),
                dot,
                dot,
            );
            let ink = flow.set.ink(Hue::Blue);
            flow.marks.push(Mark::fill(at, dot / 2.0, ink));
        }
        let title = Span {
            bold: chosen || request.unseen,
            ..Span::new(title(request), if chosen { strong } else { text_ink })
        };
        flow.words(x, y, vec![title], m.cols((title_end - x).max(1.0)));
        let place = place_for(self.win, request);
        let end = self.whose_line(
            flow,
            x,
            y + line,
            whose_end,
            &whose(request),
            place.as_ref(),
        );
        let left = m.cols((whose_end - end - m.pt(8.0)).max(1.0));
        if inline && !request.asked.is_empty() && left > 12 {
            let asked = Span::new(request.asked.clone(), soft);
            flow.words(end + m.pt(8.0), y + line, vec![asked], left);
        }
    }

    /// Who, in which project and on which machine, on one line that ends before
    /// `right`. Where there is not the room for all of it, who it is is cut short
    /// first. Returns where it ends.
    fn whose_line(
        &self,
        flow: &mut Flow,
        x: f32,
        y: f32,
        right: f32,
        who: &str,
        place: Option<&Place>,
    ) -> f32 {
        let m = self.m;
        let soft = flow.set.soft;
        let folder = place.map_or("", folder_of);
        let shows = place.is_some_and(|place| self.shows_machine(place));
        let tag = match place {
            Some(place) if shows => flow.tag_width(&self.machine_words(place)) + m.pt(8.0),
            _ => 0.0,
        };
        let room = m.cols((right - x - tag).max(1.0));
        let (who, folder) = match (who.is_empty(), folder.is_empty()) {
            (_, true) => (text::cut(who, room), String::new()),
            (true, false) => (String::new(), text::cut(folder, room)),
            (false, false) => {
                let folder = text::cut(folder, room);
                let left = room.saturating_sub(text::width(&folder) + 3);
                if left >= 5 {
                    (format!("{} · ", text::cut(who, left)), folder)
                } else {
                    (String::new(), folder)
                }
            }
        };
        let words = format!("{who}{folder}");
        let used = flow.words(x, y, vec![Span::new(words, soft)], room);
        let end = x + m.wide(used);
        match place {
            Some(place) if shows && right - end >= tag => {
                let at = if used > 0 { end + m.pt(8.0) } else { end };
                at + self.machine_tag(flow, at, y, place)
            }
            _ => end,
        }
    }

    /// Whether a place is said with its machine: not where there is only this Mac.
    fn shows_machine(&self, place: &Place) -> bool {
        place.machine.is_some() || !self.win.machines.is_empty()
    }

    /// The tag of the machine a place is on. Returns how wide it is.
    fn machine_tag(&self, flow: &mut Flow, x: f32, y: f32, place: &Place) -> f32 {
        let machines = &self.win.machines;
        let at = machines
            .iter()
            .position(|m| Some(&m.name) == place.machine.as_ref());
        // (One that is not in the settings any more has the colour after theirs.)
        let at = place.machine.as_ref().map(|_| at.unwrap_or(machines.len()));
        let down = self.win.is_down(place.machine.as_deref());
        let colours = flow.set.machine(at, down);
        flow.tag_in(x, y, &self.machine_words(place), colours)
    }

    /// What is in it: one that cannot be reached says so there.
    fn machine_words(&self, place: &Place) -> String {
        let name = text::cut(machine_name(place), 16);
        if self.win.is_down(place.machine.as_deref()) {
            format!("{name} offline")
        } else {
            name
        }
    }

    /// What there is in the list, section by section: which, how many are in it,
    /// whether it is folded, and those that are shown.
    fn sections(&self) -> Vec<(Section, usize, bool, Vec<&std::sync::Arc<Request>>)> {
        let shown = self.win.shown();
        Section::ALL
            .into_iter()
            .filter_map(|section| {
                let of: Vec<_> = shown
                    .iter()
                    .copied()
                    .filter(|r| r.section == section)
                    .collect();
                let folded = self.win.is_folded(section);
                (!of.is_empty()).then_some((section, of.len(), folded, of))
            })
            .collect()
    }

    /// What is said where the list would be, if there is nothing in it.
    fn nothing(&self, flow: &mut Flow) {
        let view = &self.win.view;
        let (strong, soft) = (flow.set.strong, flow.set.soft);
        flow.gap(8.0);
        if self.win.find.is_some() && !view.requests.is_empty() {
            flow.text("Nothing found.", soft, false);
        } else if !self.win.is_connected() {
            flow.text("Nothing is connected yet.", strong, true);
            flow.gap(4.0);
            flow.text(
                "Connect your mail and tickets to see what people ask you for.",
                soft,
                false,
            );
            flow.gap(10.0);
            flow.buttons(&[Button::new("connections", Do::Connections)]);
        } else if view.checking || view.checked.is_none() {
            flow.text("Checking your mail and tickets…", soft, false);
        } else {
            flow.text("Nobody is waiting for you.", strong, true);
            flow.gap(4.0);
            flow.text(
                "New mail and tickets show up here automatically.",
                soft,
                false,
            );
        }
    }

    fn wide(&mut self, (list_top, top): (f32, f32), bottom: f32) {
        let m = self.m;
        let (x, w) = self.list_place();
        let around = self.colours.around.clone();
        let big = Rect::new(
            x + w + m.pt(15.0),
            top,
            self.size.0 - m.pt(16.0) - (x + w + m.pt(15.0)),
            (bottom - top).max(m.pt(40.0)),
        );
        let list = Rect::new(x, list_top, w, (big.bottom() - list_top).max(1.0));
        let scroll = self.win.scroll(Area::List);
        let mut flow = self.flow(&around, x, w, scroll..scroll + list.h);
        let sections = self.sections();
        let settled = self.win.page() != Front::Requests;
        let chosen = self.win.chosen().filter(|_| !settled);
        let row_h = self.row_height();
        let mut lines = Vec::new();
        let mut at = None;
        for (n, (section, count, folded, requests)) in sections.iter().enumerate() {
            if n > 0 {
                flow.gap(10.0);
            }
            self.head(&mut flow, *section, *count, *folded);
            flow.gap(6.0);
            if *folded {
                continue;
            }
            for request in requests {
                let is_chosen = chosen.is_some_and(|c| c.id == request.id);
                let y = flow.y;
                lines.push((request.id, y..y + row_h));
                if is_chosen {
                    // (It is put in last, over the rest.)
                    at = Some(y);
                } else if y + row_h > flow.seen.start && y < flow.seen.end {
                    let rect = Rect::new(x, y, w, row_h);
                    let on = On::Row(request.id);
                    if flow.hover == Some(&on) {
                        let behind = around.button;
                        flow.marks.push(Mark::fill(rect, m.pt(8.0), behind));
                    }
                    self.row(&mut flow, request, false, false);
                    flow.hits.push(Hit { rect, on });
                }
                flow.y = y + row_h;
                flow.gap(2.0);
            }
        }
        if sections.is_empty() {
            self.nothing(&mut flow);
        }
        flow.gap(8.0);
        self.page.take(Area::List, list, scroll, flow);
        self.page.lines = lines;

        if settled {
            self.settled(big);
            return;
        }
        // The big window, and the chosen line that runs into it.
        let (edge, radius) = (self.edge(), m.pt(RADIUS));
        let pane = self.colours.pane.clone();
        // (With nothing chosen there is nothing to be told by the blue.)
        let outline = match chosen {
            Some(_) => (self.colours.outline, edge),
            None => (super::colours::mix(pane.ground, pane.strong, 0.22), edge),
        };
        self.page
            .marks
            .push(Mark::boxed(big, radius, pane.ground, outline));
        self.page.hits.push(Hit {
            rect: big,
            on: On::Nothing,
        });
        let Some(request) = chosen else {
            self.nobody(big);
            return;
        };
        if let Some(y) = at {
            self.tab(request, list, big, list_top - scroll + y, row_h);
        }
        self.request(request, big);
    }

    /// The big window with a page of what is settled for all requests.
    fn settled(&mut self, big: Rect) {
        let m = self.m;
        let set = self.colours.pane.clone();
        let edge = (
            super::colours::mix(set.ground, set.strong, 0.22),
            self.edge(),
        );
        self.page
            .marks
            .push(Mark::boxed(big, m.pt(RADIUS), set.ground, edge));
        self.page.hits.push(Hit {
            rect: big,
            on: On::Nothing,
        });
        let pad = m.pt(22.0);
        let inner = big.inside(self.edge());
        let orders = self.win.page() == Front::Orders;
        let (title, about) = if orders {
            ("Standing orders", "how Adjutant handles what comes in")
        } else {
            ("Connections", "your accounts, and Claude")
        };
        let mut flow = self.flow(&set, inner.x + pad, inner.w - 2.0 * pad, f32::MIN..f32::MAX);
        let head = m.title.1.max(flow.button_height()) + 2.0 * m.pt(11.0);
        let mut right = inner.right() - pad;
        if orders {
            let words = "+ new order";
            let w = flow.button_width(words);
            let y = inner.y + ((head - flow.button_height()) / 2.0).round();
            let button = Button {
                look: if self.win.order.is_some() {
                    Look::Off
                } else {
                    Look::First
                },
                ..Button::new(words, Do::NewOrder)
            };
            flow.button_at(right - w, y, &button, flow.w);
            right -= w + m.pt(12.0);
        }
        let room = ((right - flow.x) / m.title.0.max(1.0)) as usize;
        let title = text::cut(title, room);
        let wide = text::width(&title) as f32 * m.title.0;
        flow.marks.push(Mark::Words {
            rect: Rect::new(
                flow.x,
                inner.y + ((head - m.title.1) / 2.0).round(),
                wide,
                m.title.1,
            ),
            rows: vec![vec![Span::bold(title, set.strong)]],
            title: true,
            clip: None,
        });
        let x = flow.x + wide + m.pt(12.0);
        let left = m.cols((right - x).max(1.0));
        if left >= text::width(about) {
            let y = inner.y + ((head - m.line()) / 2.0).round();
            flow.words(x, y, vec![Span::new(about, set.soft)], left);
        }
        let line = m.scale.max(1.0).round();
        let under = Rect::new(inner.x, inner.y + head, inner.w, line);
        flow.marks.push(Mark::fill(under, 0.0, set.line));
        let (marks, hits) = (flow.marks, flow.hits);
        self.page.marks.extend(marks);
        self.page.hits.extend(hits);
        let top = under.bottom();
        let place = Rect::new(
            inner.x,
            top,
            inner.w,
            (inner.bottom() - top - m.pt(3.0)).max(1.0),
        );
        let area = if orders {
            Area::Orders
        } else {
            Area::Connections
        };
        let scroll = self.win.scroll(area);
        // (Lines that go on and on are hard to read.)
        let most = if orders { 150 } else { 88 };
        let w = (inner.w - 2.0 * pad).min(m.wide(most));
        let mut flow = self.flow(&set, inner.x + pad, w, scroll..scroll + place.h);
        flow.gap(18.0);
        if orders {
            let lines = self.orders(&mut flow);
            self.page.orders = lines;
        } else {
            self.connect(&mut flow);
        }
        flow.gap(20.0);
        self.page.take(area, place, scroll, flow);
    }

    /// The line of the chosen request, on the ground of the big window and one
    /// with it. Out of sight, it stays at the edge of the list it went over.
    fn tab(&mut self, request: &Request, list: Rect, big: Rect, y: f32, h: f32) {
        let m = self.m;
        let (edge, radius) = (self.edge(), m.pt(RADIUS));
        let turn = m.pt(TURN);
        let ground = self.colours.pane.ground;
        let dark = self.colours.around.ground;
        let outline = self.colours.outline;
        // It can only be beside the big window; and near a corner of that, where
        // the line round both would have to turn twice, it is level with it.
        let (highest, lowest) = (big.y, (big.bottom() - h).max(big.y));
        let near = radius + turn;
        let at = y.round().clamp(highest, lowest);
        let (at, top) = if at < highest + near {
            (highest, true)
        } else {
            (at, false)
        };
        let (at, bottom) = if at > lowest - near && !top {
            (lowest, true)
        } else {
            (at, at >= lowest)
        };
        let rect = Rect::new(list.x, at, big.x - list.x + radius, h);
        let marks = &mut self.page.marks;
        // What it lies over ends clear of it.
        let clear = m.pt(5.0);
        let cover = Rect::new(list.x, at - clear, list.w, h + 2.0 * clear);
        let (from, to) = (cover.y.max(list.y), cover.bottom().min(list.bottom()));
        marks.push(Mark::fill(
            Rect::new(cover.x, from, cover.w, (to - from).max(0.0)),
            0.0,
            dark,
        ));
        marks.push(Mark::boxed(rect, radius, ground, (outline, edge)));
        // The two are one: the line between them goes, and that at the end of the
        // tab with it.
        let through = Rect::new(
            big.x - radius,
            at + edge,
            2.0 * radius + edge,
            h - 2.0 * edge,
        );
        marks.push(Mark::fill(through, 0.0, ground));
        let end = Rect::new(big.x + edge, at, radius, h);
        marks.push(Mark::fill(end, 0.0, ground));
        for (level, corner, line_y, is_top) in [
            (top, big.y, at, true),
            (bottom, big.bottom() - radius, at + h - edge, false),
        ] {
            if level {
                // The two edges are one line, with no corner in it.
                let corner = Rect::new(big.x - radius, corner, 2.0 * radius, radius);
                marks.push(Mark::fill(corner, 0.0, ground));
                let line = Rect::new(big.x - radius, line_y, 2.0 * (radius + edge), edge);
                marks.push(Mark::fill(line, 0.0, outline));
                continue;
            }
            // The line turns from the one into the other: a quarter of a ring,
            // of which the rest is covered by the dark ground it is on.
            let (cx, cy) = (big.x - turn, if is_top { at - turn } else { at + h + turn });
            let out = turn + edge;
            let patch = Rect::new(
                big.x - turn,
                if is_top { cy } else { at + h - edge },
                out,
                out,
            );
            marks.push(Mark::fill(patch, 0.0, ground));
            let ring = Rect::new(cx - out, cy - out, 2.0 * out, 2.0 * out);
            marks.push(Mark::boxed(ring, out, dark, (outline, edge)));
            // (The half away from the tab, and the half away from the window.)
            let half = Rect::new(ring.x, if is_top { ring.y } else { cy }, out + turn, out);
            marks.push(Mark::fill(half, 0.0, dark));
            let side = Rect::new(
                ring.x,
                if is_top { ring.y } else { at + h },
                out,
                out + turn,
            );
            marks.push(Mark::fill(side, 0.0, dark));
        }
        let set = self.colours.pane.clone();
        let mut flow = self.flow(&set, list.x, list.w, f32::MIN..f32::MAX);
        flow.y = at;
        self.row(&mut flow, request, true, false);
        let marks = flow.marks;
        self.page.marks.extend(marks);
        self.page.hits.push(Hit {
            rect: Rect::new(list.x, at, list.w, h),
            on: On::Row(request.id),
        });
    }

    /// The big window with nothing chosen.
    fn nobody(&mut self, big: Rect) {
        let set = self.colours.pane.clone();
        let words = if self.win.view.requests.is_empty() {
            "What you choose in the list shows up here."
        } else {
            "Choose a request in the list."
        };
        let x = big.x + self.m.pt(24.0);
        let mut flow = self.flow(&set, x, big.w - self.m.pt(48.0), f32::MIN..f32::MAX);
        flow.y = big.y + self.m.pt(20.0);
        flow.text(words, set.soft, false);
        let marks = flow.marks;
        self.page.marks.extend(marks);
    }

    /// Who wrote in a request's mail; or of a ticket, which project it is for.
    fn of_whom(&self, flow: &mut Flow, x: f32, y: f32, right: f32, request: &Request) {
        let people = people(request);
        if people.is_empty() {
            let place = place_for(self.win, request);
            self.whose_line(flow, x, y, right, &whose(request), place.as_ref());
        } else {
            self.whose_line(flow, x, y, right, &people, None);
        }
    }

    /// All there is of a request, in the big window.
    fn request(&mut self, request: &Request, big: Rect) {
        let m = self.m;
        let edge = self.edge();
        let set = self.colours.pane.clone();
        let pad = m.pt(22.0);
        let head = m.title.1 + 2.0 * m.pt(13.0);
        let inner = big.inside(edge);
        // The title's row.
        let mut flow = self.flow(&set, inner.x + pad, inner.w - 2.0 * pad, f32::MIN..f32::MAX);
        let y = inner.y + ((head - m.line()) / 2.0).round();
        let right = inner.right() - pad;
        let begins = flow.tags_right(right, y, &tags(request), flow.w * 0.5) - m.pt(12.0);
        let room = (begins - flow.x).max(0.0);
        let words = text::cut(title(request), (room / m.title.0.max(1.0)) as usize);
        let wide = text::width(&words) as f32 * m.title.0;
        if !words.is_empty() {
            flow.marks.push(Mark::Words {
                rect: Rect::new(
                    flow.x,
                    inner.y + ((head - m.title.1) / 2.0).round(),
                    wide,
                    m.title.1,
                ),
                rows: vec![vec![Span::bold(words, set.strong)]],
                title: true,
                clip: None,
            });
        }
        let x = flow.x + wide + m.pt(12.0);
        let left = m.cols((begins - x).max(1.0));
        if left >= 8 {
            self.of_whom(&mut flow, x, y, begins, request);
        }
        let line = m.scale.max(1.0).round();
        let under = Rect::new(inner.x, inner.y + head, inner.w, line);
        flow.marks.push(Mark::fill(under, 0.0, set.line));
        let marks = flow.marks;
        self.page.marks.extend(marks);
        // Two columns under it.
        let top = under.bottom();
        // (Kept clear of the round corners below.)
        let h = (inner.bottom() - top - m.pt(3.0)).max(1.0);
        let split = (inner.x + inner.w * SAID).round();
        let between = Rect::new(split, top, line, inner.bottom() - top);
        self.page.marks.push(Mark::fill(between, 0.0, set.line));
        let said = Rect::new(inner.x, top, split - inner.x, h);
        let todo = Rect::new(split + line, top, inner.right() - split - line, h);
        let scroll = self.win.scroll(Area::Said);
        let mut flow = self.flow(&set, said.x + pad, said.w - 2.0 * pad, scroll..scroll + h);
        flow.gap(18.0);
        let latest = self.said(&mut flow, request);
        flow.gap(20.0);
        self.page.take(Area::Said, said, scroll, flow);
        self.latest_button(Area::Said, said, latest, &set);
        self.todo_column(request, todo, pad, &set);
    }

    /// What to do, in a column of its own. What is longer than it scrolls; but the
    /// row with the button that hands over is always in sight, at the foot of the
    /// column while its own place is further down.
    fn todo_column(&mut self, request: &Request, place: Rect, pad: f32, set: &Set) {
        let m = self.m;
        let scroll = self.win.scroll(Area::Todo);
        let (x, w) = (place.x + pad, place.w - 2.0 * pad);
        let mut flow = self.flow(set, x, w, scroll..scroll + place.h);
        flow.gap(18.0);
        let row = self.todo(&mut flow, request);
        flow.gap(20.0);
        self.page.take(Area::Todo, place, scroll, flow);
        let Some(row) = row else { return };
        let (over, under) = (m.pt(12.0), m.pt(14.0));
        let h = row.end - row.start + over + under;
        if row.end - scroll + under <= place.h || h > place.h * 0.6 {
            return;
        }
        let at = Rect::new(place.x, place.bottom() - h, place.w, h);
        let mut flow = self.flow(set, x, w, f32::MIN..f32::MAX);
        flow.marks.push(Mark::fill(at, 0.0, set.ground));
        let line = Rect {
            h: m.scale.max(1.0).round(),
            ..at
        };
        flow.marks.push(Mark::fill(line, 0.0, set.line));
        flow.hits.push(Hit {
            rect: at,
            on: On::Nothing,
        });
        flow.y = at.y + over;
        self.hand_over(&mut flow, request);
        let (marks, hits) = (flow.marks, flow.hits);
        self.page.marks.extend(marks);
        self.page.hits.extend(hits);
        if let Some(area) = self.page.areas.last_mut() {
            area.covered = h;
        }
    }

    // ---- what was said -----------------------------------------------------

    /// The last message begins at `latest` in a part of the window that is
    /// scrolled: while that is further down than can be seen, a button over the foot
    /// of it goes there.
    fn latest_button(&mut self, area: Area, place: Rect, latest: Option<f32>, set: &Set) {
        let m = self.m;
        self.page.latest = latest.map(|at| (area, at));
        let seen = self.win.scroll(area) + place.h;
        if latest.is_none_or(|at| at + 2.0 * m.line() <= seen) {
            return;
        }
        let mut flow = self.flow(set, place.x, place.w, f32::MIN..f32::MAX);
        let words = "↓ latest message";
        let (w, h) = (flow.button_width(words), flow.button_height());
        let at = (
            (place.x + (place.w - w) / 2.0).round(),
            place.bottom() - h - m.pt(14.0),
        );
        // (With a little of the ground round it, so that it stands off from the words
        // it is over.)
        let round = Rect::new(at.0, at.1, w, h).inside(-m.pt(4.0));
        flow.marks.push(Mark::fill(round, m.pt(9.0), set.ground));
        flow.button_at(at.0, at.1, &Button::first(words, Do::Latest), w);
        let (marks, hits) = (flow.marks, flow.hits);
        self.page.marks.extend(marks);
        self.page.hits.extend(hits);
    }

    /// The mail and the tickets of a request, one after the other. Returns where the
    /// last message of its mail begins.
    fn said(&self, flow: &mut Flow, request: &Request) -> Option<f32> {
        let several = request.threads.len() + request.tickets.len() > 1;
        let mut latest: Option<(Option<SystemTime>, f32)> = None;
        for (n, thread) in request.threads.iter().enumerate() {
            if n > 0 {
                flow.gap(26.0);
            }
            let begins = self.thread(flow, request, thread, several && n > 0);
            let at = thread.messages.last().map(|message| message.at);
            if let Some(at) = at.filter(|at| latest.is_none_or(|(was, _)| *at >= was)) {
                latest = Some((at, begins));
            }
        }
        for (n, ticket) in request.tickets.iter().enumerate() {
            if n > 0 || !request.threads.is_empty() {
                flow.gap(20.0);
                let line = self.m.scale.max(1.0).round();
                let rect = Rect::new(flow.x, flow.y, flow.w, line);
                flow.marks.push(Mark::fill(rect, 0.0, flow.set.line));
                flow.gap(18.0);
            }
            let from = flow.y;
            self.ticket(flow, request, ticket);
            flow.part("", ticket.id.clone(), from);
        }
        if request.threads.is_empty() {
            // (Mail has this button beside its own.)
            flow.gap(10.0);
            flow.buttons(&[self.put_away(request)]);
        }
        latest.map(|(_, begins)| begins)
    }

    fn put_away(&self, request: &Request) -> Button<'static> {
        if request.section == Section::Nothing {
            Button::new("back to the list", Do::Restore)
        } else {
            Button::new("no action needed", Do::Dismiss)
        }
    }

    /// A thread as a mail program has it: its messages in the order they came, the
    /// last one open and each before it a line that opens it. Returns where the last
    /// begins.
    fn thread(&self, flow: &mut Flow, request: &Request, thread: &Thread, named: bool) -> f32 {
        let (strong, soft) = (flow.set.strong, flow.set.soft);
        if named {
            flow.text(&thread.subject, strong, true);
            flow.gap(8.0);
        }
        let count = thread.messages.len();
        if count > 1 {
            self.over_thread(flow, thread);
            flow.gap(6.0);
        }
        if thread.left_out > 0 {
            let words = match thread.left_out {
                1 => "1 earlier message is in Gmail".to_owned(),
                n => format!("{n} earlier messages are in Gmail"),
            };
            flow.text(&words, soft, false);
            flow.gap(6.0);
        }
        // (With many, those in the middle are only counted: the first says what it is
        // about, and the last few what was said of late.)
        let counted = if count > MESSAGES_LISTED && !self.win.shows_earlier(&thread.id) {
            1..count - MESSAGES_LATE
        } else {
            0..0
        };
        let mut begins = flow.y;
        let mut open_before = false;
        let (mut skipped, mut files) = (0, 0);
        for (n, message) in thread.messages.iter().enumerate() {
            let open = self.win.shows_message(thread, n);
            if !open && counted.contains(&n) {
                skipped += 1;
                files += message.attached.len();
                continue;
            }
            if skipped > 0 {
                let some =
                    |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
                let words = match files {
                    0 => some(skipped, "more message"),
                    _ => some(skipped, "more message") + ", " + &some(files, "file"),
                };
                self.closed(flow, Do::Earlier(thread.id.clone()), &words, None);
                (skipped, files, open_before) = (0, 0, false);
            }
            if n > 0 && (open || open_before) {
                flow.gap(if open && open_before { 16.0 } else { 10.0 });
            }
            begins = flow.y;
            let place = Some((thread, n));
            if open {
                self.message(flow, message, place, n + 1 < count);
            } else {
                let does = Do::Message(thread.id.clone(), n);
                self.closed(flow, does, writer(message), Some(message));
                // (What is attached is what a session may need: it is there to be
                // clicked all the same.)
                if !message.attached.is_empty() {
                    flow.gap(2.0);
                    self.attached(flow, message, place);
                    flow.gap(6.0);
                }
            }
            flow.part(&thread.id, thread.mark(n), begins);
            open_before = open;
        }
        if thread.messages.is_empty() {
            flow.text("This mail is empty.", soft, false);
        }
        flow.gap(14.0);
        let mut buttons = Vec::new();
        if !thread.link.is_empty() {
            buttons.push(Button::new(
                "open in Gmail",
                Do::Browse(thread.link.clone()),
            ));
        }
        if request.threads.first().is_some_and(|t| t.id == thread.id) {
            buttons.push(self.put_away(request));
        }
        flow.buttons(&buttons);
        begins
    }

    /// Over a thread of several messages: how many there are, and a button that opens
    /// them all, or leaves only the last open.
    fn over_thread(&self, flow: &mut Flow, thread: &Thread) {
        let soft = flow.set.soft;
        let count = thread.messages.len();
        let all = (0..count).all(|n| self.win.shows_message(thread, n));
        let words = if all { "only the latest" } else { "open all" };
        let (w, h) = (flow.button_width(words), flow.button_height());
        let x = flow.x + flow.w - w;
        let said = format!("{} messages", count + thread.left_out);
        let room = self.m.cols((x - flow.x - self.m.pt(12.0)).max(1.0));
        let y = flow.y + self.m.pt(5.0);
        flow.words(flow.x, y, vec![Span::new(said, soft)], room);
        flow.button_at(
            x,
            flow.y,
            &Button::new(words, Do::Whole(thread.id.clone())),
            w,
        );
        flow.y += h;
    }

    /// A line in place of a message that is not open, or of several: who wrote, how
    /// it begins, and when. A click opens it.
    fn closed(&self, flow: &mut Flow, does: Do, who: &str, message: Option<&Message>) {
        let m = self.m;
        let (line, pad) = (m.line(), m.pt(4.0));
        let (text_ink, soft) = (flow.set.text, flow.set.soft);
        // (A little wider than the words, which stay in line with the others.)
        let out = m.pt(8.0);
        let rect = Rect::new(flow.x - out, flow.y, flow.w + 2.0 * out, line + 2.0 * pad);
        let on = On::Do(does);
        if flow.in_sight(rect.y, rect.h) {
            if flow.hover == Some(&on) {
                let behind = flow.set.button;
                flow.marks.push(Mark::fill(rect, m.pt(6.0), behind));
            }
            let y = flow.y + pad;
            let mut end = flow.x + flow.w;
            if let Some(at) = message.and_then(|message| message.at) {
                let when = Span::new(text::when(at, self.now), soft);
                end = flow.words_right(end, y, when, 24) - m.pt(12.0);
            }
            let room = m.cols((end - flow.x).max(1.0));
            // (Of a line that is short of room, how it begins goes first.)
            let who = text::cut(who, (room / 2).max(12));
            let ink = if message.is_some() { text_ink } else { soft };
            let mut spans = vec![Span::new("▸ ", soft), Span::new(who, ink)];
            if let Some(message) = message {
                let begins = message.text.split_whitespace();
                let begins = begins.take(room).collect::<Vec<_>>().join(" ");
                spans.push(Span::new(format!("  {begins}"), soft));
            }
            flow.words(flow.x, y, spans, room);
        }
        flow.hits.push(Hit { rect, on });
        flow.y += rect.h;
    }

    /// Who wrote, when, and what. One of those before the last `closes` again with a
    /// click on who wrote it.
    fn message(
        &self,
        flow: &mut Flow,
        message: &Message,
        at: Option<(&Thread, usize)>,
        closes: bool,
    ) {
        let (ink, soft) = (flow.set.text, flow.set.soft);
        let top = flow.y;
        let when = message
            .at
            .map_or(String::new(), |at| text::when(at, self.now));
        let right = flow.x + flow.w;
        let begins = flow.words_right(right, flow.y, Span::new(when, soft), 24);
        let room = self.m.cols((begins - flow.x - self.m.pt(12.0)).max(1.0));
        let name = if message.own {
            Span::bold("you", flow.set.strong)
        } else {
            Span::bold(writer(message), flow.set.ink(Hue::Blue))
        };
        let mut names = vec![name];
        if let Some((thread, n)) = at.filter(|_| closes) {
            names.insert(0, Span::new("▾ ", soft));
            flow.hits.push(Hit {
                rect: Rect::new(flow.x, top, flow.w, self.m.line()),
                on: On::Do(Do::Message(thread.id.clone(), n)),
            });
        }
        flow.words(flow.x, flow.y, names, room);
        flow.y += self.m.line();
        flow.gap(3.0);
        let said = message.text.trim_end();
        if said.is_empty() {
            flow.text("(only quoted text or attachments)", soft, false);
        } else {
            flow.text(said, ink, false);
        }
        if !message.attached.is_empty() {
            flow.gap(8.0);
            self.attached(flow, message, at);
        }
        if let Some((thread, n)) = at
            && !message.quoted.trim().is_empty()
        {
            flow.gap(6.0);
            let does = Do::Quoted(thread.id.clone(), n);
            if self.win.shows_quoted(thread, n) {
                flow.buttons(&[Button::new("▾ quoted text", does)]);
                flow.gap(6.0);
                flow.text(message.quoted.trim_end(), soft, false);
            } else {
                flow.buttons(&[Button::new("▸ quoted text", does)]);
            }
        }
    }

    /// What is attached to a message, by name and size. A click puts one with the
    /// prompt, and only then is it fetched.
    fn attached(&self, flow: &mut Flow, message: &Message, at: Option<(&Thread, usize)>) {
        let chosen = self.win.chosen();
        let with = |id: &str| {
            let request = chosen.map(|r| r.id)?;
            self.win.with(request).find(|w| w.id == id)
        };
        let takes = chosen.is_some_and(|r| super::window::has_prompt(r));
        let words: Vec<String> = message
            .attached
            .iter()
            .map(|file| {
                let state = match with(&file.id).map(|w| &w.state) {
                    _ if file.bytes > ATTACHED_MOST => " · too large",
                    Some(Getting::OnItsWay) => " · fetching…",
                    Some(Getting::Here(_)) => " · goes with the prompt",
                    None => "",
                };
                let most = flow.cols().saturating_sub(24).max(8);
                format!(
                    "{} {}{state}",
                    text::cut(&file.name, most),
                    crate::pictures::bytes_words(file.bytes)
                )
            })
            .collect();
        let buttons: Vec<Button> = message
            .attached
            .iter()
            .zip(&words)
            .map(|(file, words)| {
                let does = match (with(&file.id), at) {
                    (Some(_), _) => Do::Detach(file.id.clone()),
                    (None, Some((thread, n))) => Do::Attach(thread.id.clone(), n, file.id.clone()),
                    (None, None) => Do::Detach(String::new()),
                };
                let on = at.is_some() && takes && file.bytes <= ATTACHED_MOST;
                Button::when(words, does, on)
            })
            .collect();
        flow.buttons(&buttons);
    }

    fn ticket(&self, flow: &mut Flow, request: &Request, ticket: &Ticket) {
        let (strong, ink, soft) = (flow.set.strong, flow.set.text, flow.set.soft);
        let name = if ticket.name.is_empty() {
            "ticket"
        } else {
            &ticket.name
        };
        let name = text::cut(name, 16);
        let used = flow.tag(flow.x, flow.y, &name, Hue::Purple) + self.m.pt(10.0);
        let whose = if ticket.own {
            "yours".to_owned()
        } else if ticket.assigned.is_empty() {
            "unassigned".to_owned()
        } else {
            ticket.assigned.join(", ")
        };
        let parts = [ticket.list.as_str(), ticket.status.as_str(), &whose];
        let parts: Vec<&str> = parts.into_iter().filter(|p| !p.is_empty()).collect();
        // (What does not fit beside its name goes under it.)
        let about = parts.join(" · ");
        let room = self.m.cols((flow.w - used).max(1.0));
        if text::width(&about) <= room {
            flow.words(flow.x + used, flow.y, vec![Span::new(about, soft)], room);
            flow.y += self.m.line();
        } else {
            flow.y += self.m.line();
            flow.gap(4.0);
            flow.text(&about, soft, false);
        }
        if let Some(at) = ticket.due.filter(|_| !ticket.closed) {
            let (words, pressing) = text::due(at, self.now);
            let ink = if pressing {
                flow.set.ink(Hue::Red)
            } else {
                soft
            };
            flow.gap(2.0);
            flow.text(&words, ink, false);
        }
        flow.gap(10.0);
        if ticket.title != request.title && !ticket.title.is_empty() {
            flow.text(&ticket.title, strong, true);
            flow.gap(4.0);
        }
        if ticket.text.trim().is_empty() {
            flow.text("No description.", soft, false);
        } else {
            flow.text(ticket.text.trim_end(), ink, false);
        }
        if !ticket.comments.is_empty() {
            flow.gap(18.0);
            flow.text("Comments", soft, false);
            for (n, comment) in ticket.comments.iter().enumerate() {
                flow.gap(if n == 0 { 6.0 } else { 14.0 });
                self.message(flow, comment, None, false);
            }
        }
        flow.gap(14.0);
        if let Some((_, editor)) = self.win.comment.as_ref().filter(|(on, _)| *on == ticket.id) {
            flow.field(Typed {
                field: Field::Comment,
                editor,
                keyboard: self.win.has_keyboard(Field::Comment),
                least: 3,
                empty: "a comment",
            });
            flow.gap(8.0);
            let words = if self.win.is_under_way() {
                "posting…".to_owned()
            } else {
                format!("comment on {name}")
            };
            let ready = !self.win.is_under_way() && !editor.text().trim().is_empty();
            flow.buttons(&[
                Button::when(&words, Do::SendComment(ticket.id.clone()), ready),
                Button::new("cancel", Do::LeaveComment),
            ]);
            return;
        }
        let mut buttons = Vec::new();
        if !ticket.link.is_empty() {
            buttons.push(Button::new(
                "open in ClickUp",
                Do::Browse(ticket.link.clone()),
            ));
        }
        buttons.push(Button::new("comment…", Do::Comment(ticket.id.clone())));
        if !request.threads.is_empty() || request.tickets.len() > 1 {
            buttons.push(Button::when(
                "unlink",
                Do::Unlink(ticket.id.clone()),
                !self.win.is_under_way(),
            ));
        }
        flow.buttons(&buttons);
    }

    // ---- what to do --------------------------------------------------------

    /// What is asked, the ticket it may be about, the session that works on it
    /// or the prompt for one. Returns where the row with the button that hands over
    /// is, if there is one.
    fn todo(&self, flow: &mut Flow, request: &Request) -> Option<Range<f32>> {
        if self.win.form_for(request.id).is_some() {
            self.ticket_form(flow);
            return None;
        }
        let (strong, soft) = (flow.set.strong, flow.set.soft);
        if !request.asked.trim().is_empty() {
            flow.text("What's needed", soft, false);
            flow.gap(2.0);
            flow.text(&request.asked, strong, false);
            flow.gap(16.0);
        }
        let ready = !self.win.is_under_way();
        if let Some(suggestion) = &request.suggestion {
            let ticket = &suggestion.ticket;
            let fill = super::colours::mix(flow.set.ground, flow.set.tag(Hue::Purple).1, 0.35);
            let line = super::colours::mix(flow.set.ground, flow.set.ink(Hue::Purple), 0.55);
            let edge = (line, self.m.scale.max(1.0).round());
            flow.boxed(fill, edge, true, |flow| {
                let name = text::cut(&ticket.name, 16);
                let used = flow.tag(flow.x, flow.y, &name, Hue::Purple) + self.m.pt(10.0);
                let room = self.m.cols((flow.w - used).max(1.0));
                let title = Span::new(ticket.title.clone(), strong);
                flow.words(flow.x + used, flow.y, vec![title], room);
                flow.y += self.m.line();
                flow.gap(4.0);
                if !suggestion.why.trim().is_empty() {
                    flow.text(&suggestion.why, soft, false);
                    flow.gap(8.0);
                }
                flow.buttons(&[
                    Button::when("link", Do::Link(ticket.id.clone()), ready),
                    Button::when("not this one", Do::NotThis(ticket.id.clone()), ready),
                    Button::when("new ticket", Do::NewTicket, ready),
                ]);
            });
            flow.gap(16.0);
        } else if request.tickets.is_empty() && self.win.view.accounts.tickets.is_some() {
            flow.buttons(&[Button::when("new ticket…", Do::NewTicket, ready)]);
            flow.gap(16.0);
        }
        if let Some(session) = &request.session {
            self.session(flow, request, session);
            if session.state != SessionState::Closed {
                self.after(flow, request, session);
                return None;
            }
            // (Its session may be closed once it is done, and what came of it is still to
            // be sent.)
            if has_drafts(request) {
                self.after(flow, request, session);
            }
            flow.gap(16.0);
        }
        // The prompt.
        let writing = self.win.is_being_written(request);
        let label = match &request.prompt {
            _ if writing => "writing…",
            Draft::None if self.win.prompt.editor.is_empty() => "write it",
            _ => "rewrite",
        };
        let row = flow.y;
        let high = flow.button_height();
        let lead = ((high - self.m.line()) / 2.0).round();
        let button = Button::when(
            label,
            Do::WritePrompt,
            !writing && self.win.view.accounts.claude.is_some(),
        );
        let wide = flow.button_width(label);
        let title_room = self.m.cols((flow.w - wide - self.m.pt(10.0)).max(1.0));
        let title = Span::new("Prompt for Claude Code", soft);
        flow.words(flow.x, row + lead, vec![title], title_room);
        let at = flow.x + flow.w - wide;
        flow.button_at(at, row, &button, flow.w);
        flow.y = row + high;
        flow.gap(6.0);
        if let Draft::Failed(why) = &request.prompt {
            let red = flow.set.ink(Hue::Red);
            flow.text(why, red, false);
            flow.gap(6.0);
        }
        flow.field(Typed {
            field: Field::Prompt,
            editor: &self.win.prompt.editor,
            keyboard: self.win.has_keyboard(Field::Prompt),
            least: 6,
            empty: if writing {
                "writing…"
            } else {
                "what Claude Code should do"
            },
        });
        let with: Vec<_> = self.win.with(request.id).collect();
        if !with.is_empty() {
            flow.gap(8.0);
            flow.text("Attached", soft, false);
            flow.gap(4.0);
            let words: Vec<String> = with
                .iter()
                .map(|w| {
                    let name = text::cut(&w.name, flow.cols().saturating_sub(18).max(8));
                    match w.state {
                        Getting::OnItsWay => format!("{name} · fetching…  ×"),
                        Getting::Here(_) => format!("{name}  ×"),
                    }
                })
                .collect();
            let buttons: Vec<Button> = with
                .iter()
                .zip(&words)
                .map(|(w, words)| Button::new(words, Do::Detach(w.id.clone())))
                .collect();
            flow.buttons(&buttons);
        }
        flow.gap(14.0);
        let from = flow.y;
        self.hand_over(flow, request);
        let row = from..flow.y;
        self.why_there(flow, request);
        self.tell(flow, request);
        Some(row)
    }

    /// Why it is opened there, what is known of that place, and where else it might
    /// be; or what stood in the way.
    fn why_there(&self, flow: &mut Flow, request: &Request) {
        let soft = flow.set.soft;
        if let Some(stopped) = self.win.stopped_of(request.id) {
            flow.gap(12.0);
            self.stopped(flow, stopped);
        }
        let Some(target) = self.win.target_of(request) else {
            return;
        };
        flow.gap(10.0);
        if let Some(order) = self.win.order_of(request) {
            // (A click leads to the order.)
            let lead = "Your order: ";
            let blue = flow.set.ink(Hue::Blue);
            let room = flow.cols();
            let when = text::cut(&order.when, room.saturating_sub(lead.len()));
            let used = flow.words(flow.x, flow.y, vec![Span::new(lead, soft)], room);
            let at = flow.x + self.m.wide(used);
            let words = Span {
                under: flow.hover == Some(&On::Do(Do::SeeOrder(order.id))),
                ..Span::new(when, blue)
            };
            let used = flow.words(at, flow.y, vec![words], room - used);
            let line = self.m.line();
            flow.hits.push(Hit {
                rect: Rect::new(at, flow.y, self.m.wide(used), line),
                on: On::Do(Do::SeeOrder(order.id)),
            });
            flow.y += line;
        }
        let mut said = Vec::new();
        let why = request.target_why.trim();
        // (That is why it was to be opened where the engine had it; and an order is named
        // over this.)
        if !why.is_empty()
            && self.win.order_of(request).is_none()
            && request
                .target
                .as_ref()
                .is_some_and(|t| super::window::same_talk(t, &target))
        {
            let end = if why.ends_with(['.', '!', '?']) {
                ""
            } else {
                "."
            };
            let mut letters = why.chars();
            let first = letters.next().map(|c| c.to_uppercase().to_string());
            let first = first.unwrap_or_default();
            said.push(format!("{first}{}{end}", letters.as_str()));
        }
        if matches!(target, Target::Conversation { .. }) {
            said.push(if self.win.is_open(&target) {
                "It's open. The prompt will be put in its box, not sent.".to_owned()
            } else if self.win.is_open_there(&target) {
                match &place_in(&target).machine {
                    Some(machine) => {
                        format!("It's open on {machine}. HexCode will try to show it here.")
                    }
                    None => "It's open on this Mac, but not in HexCode. Close it there first."
                        .to_owned(),
                }
            } else {
                "It's closed. It will be reopened with this prompt in its box, not sent.".to_owned()
            });
        }
        if !said.is_empty() {
            flow.text(&said.join(" "), soft, false);
        }
        let machine = place_in(&target).machine.as_deref();
        // (Said once.)
        let said = self.win.stopped_of(request.id).is_some_and(|stopped| {
            matches!(stopped.why, Why::Unreachable(_))
                && place_in(&stopped.target).machine.as_deref() == machine
        });
        if let Some(why) = self.win.down(machine).filter(|_| !said) {
            let amber = flow.set.ink(Hue::Amber);
            let words = format!("{} can't be reached: {why}", machine.unwrap_or(""));
            flow.text(&words, amber, false);
        }
        if self.win.runs_unasked(&target) {
            let amber = flow.set.ink(Hue::Amber);
            let words = "This session runs commands without asking you first.";
            flow.text(words, amber, false);
        }
        if self.win.always {
            flow.gap(8.0);
            flow.buttons(&[Button::when(
                "always do this for requests like it",
                Do::Always,
                !self.win.telling,
            )]);
        }
        let others: Vec<Target> = (request.others.iter())
            .map(|other| self.win.titled(other))
            .filter(|other| !super::window::same_talk(other, &target))
            .take(3)
            .collect();
        if !others.is_empty() {
            flow.gap(10.0);
            flow.text("Or continue in", soft, false);
            flow.gap(4.0);
            for other in &others {
                self.other(flow, other);
                flow.gap(4.0);
            }
        }
    }

    /// Another place a request might be opened in: a line to click.
    fn other(&self, flow: &mut Flow, target: &Target) {
        let m = self.m;
        let h = m.line() + m.pt(6.0);
        let rect = Rect::new(flow.x, flow.y, flow.w, h);
        let on = On::Do(Do::Pick(target.clone()));
        if flow.hover == Some(&on) {
            flow.marks
                .push(Mark::fill(rect, m.pt(6.0), flow.set.pointed));
        } else {
            flow.marks
                .push(Mark::fill(rect, m.pt(6.0), flow.set.button));
        }
        let place = place_in(target);
        let y = flow.y + m.pt(3.0);
        let x = flow.x + m.pt(10.0);
        let right = flow.x + flow.w - m.pt(8.0);
        let tag = if self.shows_machine(place) {
            let w = flow.tag_width(&self.machine_words(place));
            self.machine_tag(flow, right - w, y, place);
            w + m.pt(10.0)
        } else {
            0.0
        };
        let room = m.cols((right - tag - x).max(1.0));
        let name = match target {
            Target::New(place) => format!("a new session in {}", folder_of(place)),
            other => target_name(other).to_owned(),
        };
        flow.words(x, y, vec![Span::new(name, flow.set.text)], room);
        flow.hits.push(Hit { rect, on });
        flow.y += h;
    }

    /// It was not handed over: why, and what can be done instead.
    fn stopped(&self, flow: &mut Flow, stopped: &Stopped) {
        let (text_ink, soft) = (flow.set.text, flow.set.soft);
        let place = place_in(&stopped.target);
        let machine = machine_name(place);
        let edge = (flow.set.ink(Hue::Amber), self.m.scale.max(1.0).round());
        let fill = super::colours::mix(flow.set.ground, flow.set.tag(Hue::Amber).1, 0.35);
        flow.boxed(fill, edge, false, |flow| {
            let new = Do::Pick(Target::New(place.clone()));
            let new_words = format!("a new session in {}", folder_of(place));
            match &stopped.why {
                Why::Gone(same) => {
                    let name = target_name(&stopped.target);
                    flow.text(&format!("“{name}” no longer exists."), text_ink, false);
                    let again = same.as_ref().map(|talk| {
                        let ago = talk.last.map_or(String::new(), |at| {
                            format!(", {}", text::ago(text::since(at, self.now)))
                        });
                        let does = Do::Pick(Target::Conversation {
                            place: place.clone(),
                            id: talk.id.clone(),
                            name: talk.title.clone(),
                        });
                        (format!("the other one with that name{ago}"), does)
                    });
                    flow.gap(8.0);
                    let mut buttons = Vec::new();
                    if let Some((words, does)) = &again {
                        buttons.push(Button::new(words, does.clone()));
                    }
                    buttons.push(Button::new(&new_words, new));
                    flow.buttons(&buttons);
                }
                Why::Unreachable(why) => {
                    flow.text(&format!("{machine} can't be reached."), text_ink, false);
                    if !why.trim().is_empty() {
                        flow.text(why, soft, false);
                    }
                    flow.text(
                        "Nothing was started. The prompt is still here.",
                        soft,
                        false,
                    );
                    flow.gap(8.0);
                    flow.buttons(&[
                        Button::new("try again", Do::HandOver),
                        Button::new("choose another", Do::Choose(Choosing::Request)),
                    ]);
                }
                Why::Elsewhere => {
                    let words = format!(
                        "It's open in another window on {machine}. Close it there first, then try again."
                    );
                    flow.text(&words, text_ink, false);
                    flow.gap(8.0);
                    flow.buttons(&[
                        Button::new("try again", Do::HandOver),
                        Button::new(&new_words, new),
                    ]);
                }
                Why::Other(why) => {
                    flow.text(why, text_ink, false);
                    flow.gap(8.0);
                    flow.buttons(&[
                        Button::new("try again", Do::HandOver),
                        Button::new("choose another", Do::Choose(Choosing::Request)),
                    ]);
                }
            }
        });
        flow.gap(4.0);
    }

    /// What the user says of how the request was treated, and the order that comes
    /// of it.
    fn tell(&self, flow: &mut Flow, request: &Request) {
        let soft = flow.set.soft;
        let line = self.m.scale.max(1.0).round();
        flow.gap(18.0);
        let rect = Rect::new(flow.x, flow.y, flow.w, line);
        flow.marks.push(Mark::fill(rect, 0.0, flow.set.line));
        flow.gap(16.0);
        flow.text("Not what you wanted? Tell Adjutant", soft, false);
        flow.gap(6.0);
        flow.field(Typed {
            field: Field::Tell,
            editor: &self.win.tell,
            keyboard: self.win.has_keyboard(Field::Tell),
            least: 2,
            empty: "how should requests like this be handled?",
        });
        flow.gap(8.0);
        let of_this = |form: &&OrderForm| form.of == Some(request.id);
        if let Some(form) = self.win.order.as_ref().filter(of_this) {
            self.order_form(flow, form);
            return;
        }
        let proposal = self
            .win
            .proposal
            .as_ref()
            .filter(|p| p.request == request.id);
        let Some(proposal) = proposal else {
            let words = if self.win.telling {
                "thinking…"
            } else {
                "tell it ↩"
            };
            let ready = !self.win.telling && !self.win.tell.text().trim().is_empty();
            flow.buttons(&[Button::when(words, Do::Tell, ready)]);
            return;
        };
        let edge = (self.colours.outline, self.m.scale.max(1.0).round());
        let fill = self.colours.field.ground;
        let over = std::mem::replace(&mut flow.set, self.colours.field.clone());
        flow.boxed(fill, edge, false, |flow| {
            let soft = flow.set.soft;
            let lead = match &proposal.was {
                Some(_) => "This would change the order to:",
                None => "This would be a new order:",
            };
            flow.text(lead, soft, false);
            flow.gap(4.0);
            self.order_words(flow, &proposal.order);
            flow.gap(10.0);
            flow.buttons(&[
                Button::first("save", Do::SaveProposal),
                Button::new("just this once", Do::OnlyOnce),
                Button::new("change", Do::ChangeProposal),
                Button::new("no", Do::LeaveProposal),
            ]);
        });
        flow.set = over;
    }

    // ---- standing orders ---------------------------------------------------

    /// When an order is for, and what is done then.
    fn order_words(&self, flow: &mut Flow, order: &Order) {
        let m = self.m;
        let (strong, ink, soft) = (flow.set.strong, flow.set.text, flow.set.soft);
        let lead = m.wide(7);
        let (x, w) = (flow.x, flow.w);
        let part = |flow: &mut Flow, name: &str, put: &mut dyn FnMut(&mut Flow)| {
            flow.words(x, flow.y, vec![Span::new(name, soft)], 6);
            (flow.x, flow.w) = (x + lead, (w - lead).max(1.0));
            put(flow);
            (flow.x, flow.w) = (x, w);
        };
        part(flow, "when", &mut |flow| {
            flow.text(&order.when, strong, false)
        });
        flow.gap(6.0);
        part(flow, "then", &mut |flow| {
            if let Some(target) = &order.target {
                let target = self.win.titled(target);
                let place = place_in(&target);
                let right = flow.x + flow.w;
                let mut at = flow.x;
                let lead = match target {
                    Target::New(_) => "a new session in ",
                    Target::Conversation { .. } => "open in the session ",
                };
                let room = |at: f32| m.cols((right - at).max(1.0));
                at += m.wide(flow.words(at, flow.y, vec![Span::new(lead, ink)], room(at)));
                if let Target::Conversation { .. } = &target {
                    // (Its name has a line of its own where there is not the room.)
                    let name = target_name(&target);
                    let whole = flow.tag_width(name);
                    if at + whole > right && at > flow.x {
                        flow.y += m.line();
                        flow.gap(3.0);
                        at = flow.x;
                    }
                    let name = text::cut(name, room(at).saturating_sub(2).max(1));
                    at += flow.tag(at, flow.y, &name, Hue::Green) + m.pt(10.0);
                    let tag = if self.shows_machine(place) {
                        flow.tag_width(&self.machine_words(place)) + m.pt(8.0)
                    } else {
                        0.0
                    };
                    if at + tag + m.wide(6) > right {
                        flow.y += m.line();
                        flow.gap(3.0);
                        at = flow.x;
                    }
                }
                let end = self.whose_line(flow, at, flow.y, right, "", Some(place));
                let closed = " · reopened if it's closed";
                if matches!(target, Target::Conversation { .. }) && room(end) > text::width(closed)
                {
                    flow.words(end, flow.y, vec![Span::new(closed, soft)], room(end));
                }
                flow.y += m.line();
            }
            if !order.then.trim().is_empty() {
                flow.text(order.then.trim(), ink, false);
            }
        });
    }

    /// What can be done with an order: at the right of its first line where there is
    /// room beside the words, and otherwise in a row over them.
    fn order_buttons(&self, flow: &mut Flow, order: &Order, n: usize, count: usize) {
        let id = order.id;
        let buttons = if self.win.removing == Some(id) {
            vec![
                Button {
                    look: Look::Danger,
                    ..Button::new("yes, remove it", Do::RemoveSurely(id))
                },
                Button::new("no", Do::RemoveOrder(id)),
            ]
        } else {
            let mut buttons = Vec::new();
            if n > 0 {
                buttons.push(Button::new("↑", Do::MoveOrder(id, n - 1)));
            }
            if n + 1 < count {
                buttons.push(Button::new("↓", Do::MoveOrder(id, n + 1)));
            }
            buttons.push(Button::new("change", Do::EditOrder(id)));
            buttons.push(Button::new("×", Do::RemoveOrder(id)));
            buttons
        };
        let gap = self.m.pt(8.0);
        let widths: Vec<f32> = buttons.iter().map(|b| flow.button_width(b.words)).collect();
        let all: f32 = widths.iter().map(|w| w + gap).sum();
        let beside = flow.w - all >= self.m.wide(40);
        let mut x = flow.x + flow.w + gap - all;
        for (button, w) in buttons.iter().zip(widths) {
            flow.button_at(x, flow.y, button, w);
            x += w + gap;
        }
        if beside {
            flow.w -= all;
        } else {
            flow.y += flow.button_height();
            flow.gap(8.0);
        }
    }

    fn order_form(&self, flow: &mut Flow, form: &OrderForm) {
        let soft = flow.set.soft;
        flow.text("When", soft, false);
        flow.gap(4.0);
        flow.field(Typed {
            field: Field::When,
            editor: &form.when,
            keyboard: self.win.has_keyboard(Field::When),
            least: 2,
            empty: "someone asks us to fill out a security questionnaire",
        });
        flow.gap(12.0);
        flow.text("Then open it in", soft, false);
        flow.gap(4.0);
        let target = form.target.as_ref().map(|target| self.win.titled(target));
        let words = match &target {
            None => "wherever it fits".to_owned(),
            Some(Target::New(place)) => format!("a new session in {}", folder_of(place)),
            Some(target) => target_name(target).to_owned(),
        };
        let y = flow.y;
        self.choose_button(flow, y, flow.w, &words, target.as_ref(), Choosing::Order);
        flow.y = y + flow.button_height();
        flow.gap(12.0);
        flow.text("And", soft, false);
        flow.gap(4.0);
        flow.field(Typed {
            field: Field::Then,
            editor: &form.then,
            keyboard: self.win.has_keyboard(Field::Then),
            least: 2,
            empty: "how to write the prompt, which list a ticket goes in, or that it can be ignored",
        });
        flow.gap(12.0);
        let ready = !form.when.text().trim().is_empty()
            && (form.target.is_some() || !form.then.text().trim().is_empty());
        flow.buttons(&[
            Button {
                look: if ready { Look::First } else { Look::Off },
                ..Button::new("save", Do::SaveOrder)
            },
            Button::new("cancel", Do::LeaveOrder),
        ]);
    }

    /// The page of them. Returns where each is on it.
    fn orders(&self, flow: &mut Flow) -> Vec<(u64, Range<f32>)> {
        let m = self.m;
        let soft = flow.set.soft;
        flow.text("About you and your work", soft, false);
        flow.gap(6.0);
        flow.field(Typed {
            field: Field::About,
            editor: &self.win.about,
            keyboard: self.win.has_keyboard(Field::About),
            least: 3,
            empty: "what you do, who for, what comes first, and what never needs you",
        });
        flow.gap(22.0);
        flow.text("Orders", soft, false);
        flow.gap(8.0);
        let mut lines = Vec::new();
        let field = self.colours.field.clone();
        let fill = field.ground;
        let edge = (flow.set.field_edge, m.scale.max(1.0).round());
        let form = self.win.order.as_ref().filter(|form| form.of.is_none());
        let orders = &self.win.view.orders;
        if let Some(form) = form.filter(|form| form.id == 0) {
            flow.boxed(fill, (self.colours.outline, edge.1), false, |flow| {
                self.order_form(flow, form);
            });
            flow.gap(10.0);
        }
        if orders.is_empty() && form.is_none() {
            flow.text(
                "No orders yet. An order says, in plain words, which requests it's for and what to do \
                 with them: where to open them, how to write the prompt, or that they can be \
                 ignored. The first one that fits is used.",
                soft,
                false,
            );
        }
        for (n, order) in orders.iter().enumerate() {
            let from = flow.y;
            if let Some(form) = form.filter(|form| form.id == order.id) {
                flow.boxed(fill, (self.colours.outline, edge.1), false, |flow| {
                    self.order_form(flow, form);
                });
                lines.push((order.id, from..flow.y));
                flow.gap(10.0);
                continue;
            }
            let over = std::mem::replace(&mut flow.set, field.clone());
            flow.boxed(fill, edge, false, |flow| {
                self.order_buttons(flow, order, n, orders.len());
                self.order_words(flow, order);
                flow.gap(6.0);
                let words = match order.used {
                    0 => "matches no requests right now".to_owned(),
                    1 => "matches 1 request right now".to_owned(),
                    n => format!("matches {n} requests right now"),
                };
                let lead = m.wide(7);
                flow.words(
                    flow.x + lead,
                    flow.y,
                    vec![Span::new(words, flow.set.soft)],
                    flow.cols().saturating_sub(7),
                );
                flow.y += m.line();
            });
            flow.set = over;
            lines.push((order.id, from..flow.y));
            flow.gap(10.0);
        }
        lines
    }

    /// The session that works on a request, or did.
    fn session(&self, flow: &mut Flow, request: &Request, session: &Linked) {
        let soft = flow.set.soft;
        let (words, hue) = session_tag(session).unwrap_or(("closed", Hue::Grey));
        let since = self.win.since(request.id);
        let long = since.map(|at| text::ago(text::since(at, self.now)));
        let words = match long {
            Some(long)
                if long != "now"
                    && session.state == SessionState::Working
                    && !session.unreachable =>
            {
                format!("{words} {long}")
            }
            _ => words.to_owned(),
        };
        flow.text("Claude Code", soft, false);
        flow.gap(6.0);
        let edge = match hue {
            Hue::Grey => flow.set.field_edge,
            hue => flow.set.ink(hue),
        };
        let edge = (edge, self.edge());
        let field = self.colours.field.clone();
        let over = std::mem::replace(&mut flow.set, field);
        let fill = flow.set.ground;
        let strong_in = flow.set.strong;
        flow.boxed(fill, edge, false, |flow| {
            let right = flow.x + flow.w;
            let tag = [(words, hue)];
            let begins = flow.tags_right(right, flow.y, &tag, flow.w * 0.6);
            let room = self.m.cols((begins - flow.x - self.m.pt(10.0)).max(1.0));
            let name = if session.name.trim().is_empty() {
                title(request)
            } else {
                &session.name
            };
            flow.words(flow.x, flow.y, vec![Span::bold(name, strong_in)], room);
            flow.y += self.m.line();
            flow.gap(4.0);
            let right = flow.x + flow.w;
            self.whose_line(flow, flow.x, flow.y, right, "", Some(&session.place));
            flow.y += self.m.line();
            if session.unreachable && session.state != SessionState::Closed {
                flow.gap(4.0);
                let words = format!(
                    "{} can't be reached: this is its last known state.",
                    machine_name(&session.place)
                );
                let amber = flow.set.ink(Hue::Amber);
                flow.text(&words, amber, false);
            }
            if session.moved_on {
                flow.gap(4.0);
                let words = match session.state {
                    SessionState::Done => "It has gone on to another request since.",
                    _ => "It went on to another request before it finished this one.",
                };
                flow.text(words, flow.set.soft, false);
            }
        });
        flow.set = over;
        let untyped = self.win.untyped.iter().find(|(id, _)| *id == request.id);
        if let Some((_, why)) = untyped.filter(|_| session.state == SessionState::Ready) {
            flow.gap(8.0);
            let amber = flow.set.ink(Hue::Amber);
            flow.text(&format!("The prompt wasn't entered: {why}."), amber, false);
            flow.gap(6.0);
            flow.buttons(&[Button::new("put the prompt in its box", Do::TypeAgain)]);
        }
        flow.gap(12.0);
        let (words, look) = match session.state {
            SessionState::Closed if session.moved_on => ("go to the session", Look::Plain),
            SessionState::Closed => ("reopen it", Look::Plain),
            _ => ("go to the session ⌘↩", Look::HandOver),
        };
        if session.state == SessionState::Closed && session.conversation.is_none() {
            // (It ended before it had a conversation to go back to.)
            flow.text("It ended before it had anything to do.", soft, false);
            return;
        }
        let w = flow.button_width(words).min(flow.w);
        let button = Button {
            words,
            does: Do::GoTo,
            look,
        };
        let x = flow.x + flow.w - w;
        flow.button_at(x, flow.y, &button, flow.w);
        flow.y += flow.button_height();
    }

    /// What comes after a session is done: an update for the ticket, and a reply
    /// to whoever asked.
    fn after(&self, flow: &mut Flow, request: &Request, session: &Linked) {
        let soft = flow.set.soft;
        flow.gap(18.0);
        let ticket = request.tickets.first();
        if session.state != SessionState::Done && !has_drafts(request) {
            let words = match (ticket, request.threads.is_empty()) {
                (Some(t), false) => format!(
                    "When Claude is done, an update for {} and a reply will be drafted here.",
                    text::cut(&t.name, 16)
                ),
                (Some(t), true) => format!(
                    "When Claude is done, an update for {} will be drafted here.",
                    text::cut(&t.name, 16)
                ),
                (None, false) => "When Claude is done, a reply will be drafted here.".to_owned(),
                (None, true) => return,
            };
            flow.text(&words, soft, false);
            return;
        }
        if let Some(ticket) = ticket {
            let name = text::cut(&ticket.name, 16);
            flow.text(&format!("Update for {name}"), soft, false);
            flow.gap(6.0);
            let under_way = self.win.is_under_way();
            let sent = self.win.sent_update();
            let words = if sent {
                "posted".to_owned()
            } else {
                format!("comment on {name}")
            };
            self.draft(
                flow,
                &request.update,
                Field::Update,
                &self.win.update.editor,
            );
            let ready = !under_way && !sent && !self.win.update.editor.text().trim().is_empty();
            flow.buttons(&[Button::when(
                &words,
                Do::SendUpdate(ticket.id.clone()),
                ready,
            )]);
            flow.gap(18.0);
        }
        if !request.threads.is_empty() {
            let who = if request.who.trim().is_empty() {
                "Reply".to_owned()
            } else {
                format!("Reply to {}", request.who)
            };
            flow.text(&text::cut(&who, flow.cols()), soft, false);
            flow.gap(6.0);
            self.draft(flow, &request.reply, Field::Reply, &self.win.reply.editor);
            let thread = request.threads.iter().find(|t| !t.link.is_empty());
            let ready = !self.win.reply.editor.text().trim().is_empty();
            let mut buttons = vec![Button::when("copy", Do::CopyReply, ready)];
            if let Some(thread) = thread {
                buttons.push(Button::new(
                    "open in Gmail",
                    Do::Browse(thread.link.clone()),
                ));
            }
            flow.buttons(&buttons);
        }
    }

    /// A text that was written for the user to change, and how far it is.
    fn draft(&self, flow: &mut Flow, draft: &Draft, field: Field, editor: &Editor) {
        if let Draft::Failed(why) = draft {
            let red = flow.set.ink(Hue::Red);
            flow.text(why, red, false);
            flow.gap(6.0);
        }
        flow.field(Typed {
            field,
            editor,
            keyboard: self.win.has_keyboard(field),
            least: 3,
            empty: if matches!(draft, Draft::Writing(_)) {
                "writing…"
            } else {
                "nothing here yet"
            },
        });
        flow.gap(8.0);
    }

    /// The words on the button that hands over: a new session is opened, and a
    /// conversation is gone to.
    fn hands_over(&self, request: &Request) -> &'static str {
        match self.win.target_of(request) {
            _ if self.win.is_handing(request.id) => "opening…",
            Some(Target::Conversation { .. }) => "go there ⌘↩",
            _ => HAND_OVER,
        }
    }

    /// Where, and the button: in one row if there is the room.
    fn hand_over(&self, flow: &mut Flow, request: &Request) {
        let m = self.m;
        let soft = flow.set.soft;
        let high = flow.button_height();
        let lead = ((high - m.line()) / 2.0).round();
        let target = self.win.target_of(request);
        let words = self.hands_over(request);
        let ready = self.win.can_hand_over(request);
        let button = Button {
            words,
            does: Do::HandOver,
            look: if ready { Look::HandOver } else { Look::Off },
        };
        let name = target
            .as_ref()
            .map_or("choose where", target_name)
            .to_owned();
        let wide = flow.button_width(words).min(flow.w);
        let used = flow.words(flow.x, flow.y + lead, vec![Span::new("in", soft)], 2);
        let x = flow.x + m.wide(used) + m.pt(10.0);
        // (In one row where enough of the name can be read in it.)
        const NAME: usize = 14;
        let named = m.wide(text::width(&name).min(NAME) + 2) + 2.0 * m.pt(11.0);
        let tag = self.place_tag(flow, target.as_ref());
        let one_row = x - flow.x + named + tag + m.pt(12.0) + wide <= flow.w;
        let most = if one_row {
            flow.x + flow.w - wide - m.pt(12.0) - x
        } else {
            flow.x + flow.w - x
        };
        let (whole, w) = (flow.x, flow.w);
        flow.x = x;
        let y = flow.y;
        self.choose_button(flow, y, most, &name, target.as_ref(), Choosing::Request);
        (flow.x, flow.w) = (whole, w);
        if !one_row {
            flow.y += high + m.pt(8.0);
        }
        flow.button_at(flow.x + flow.w - wide, flow.y, &button, flow.w);
        flow.y += high;
    }

    /// How much room the machine of a place takes beside it.
    fn place_tag(&self, flow: &Flow, target: Option<&Target>) -> f32 {
        let place = target.map(place_in);
        let place = place.filter(|place| self.shows_machine(place));
        place.map_or(0.0, |place| {
            flow.tag_width(&self.machine_words(place)) + self.m.pt(8.0)
        })
    }

    /// The button that opens the list of places, with the machine of the one that is
    /// chosen after it; no wider than `most`, both together.
    fn choose_button(
        &self,
        flow: &mut Flow,
        y: f32,
        most: f32,
        name: &str,
        target: Option<&Target>,
        what: Choosing,
    ) {
        let m = self.m;
        let place = target
            .map(place_in)
            .filter(|place| self.shows_machine(place));
        let tag = self.place_tag(flow, target);
        // (Cut so that the arrow stays.)
        let cells = m.cols((most - tag - 2.0 * m.pt(11.0)).max(1.0));
        let words = format!("{} ▾", text::cut(name, cells.saturating_sub(2).max(1)));
        let button = Button::new(&words, Do::Choose(what));
        let used = flow.button_at(flow.x, y, &button, (most - tag).max(1.0));
        if let Some(place) = place {
            let lead = ((flow.button_height() - m.line()) / 2.0).round();
            let x = flow.x + used + m.pt(8.0);
            self.machine_tag(flow, x, y + lead, place);
        }
    }

    /// A new ticket, in the place of the rest.
    fn ticket_form(&self, flow: &mut Flow) {
        let Some(form) = &self.win.form else { return };
        let (strong, soft) = (flow.set.strong, flow.set.soft);
        let line = self.m.line();
        flow.text("New ticket", strong, true);
        flow.gap(10.0);
        flow.text("List", soft, false);
        flow.gap(4.0);
        let list = self.win.view.lists.get(form.list);
        let words = match list {
            Some(list) => {
                // (The end of its name says more than the start.)
                let most = self.m.cols(flow.w - 2.0 * self.m.pt(11.0));
                let mut name = list.name.clone();
                while text::width(&name) + 2 > most {
                    match name.split_once('/') {
                        Some((_, rest)) => name = format!("…{}", rest.trim_start()),
                        None => break,
                    }
                }
                format!("{} ▾", text::cut(&name, most.saturating_sub(2)))
            }
            None => "no lists yet".to_owned(),
        };
        let choose = Do::Choose(Choosing::List);
        flow.buttons(&[Button::when(&words, choose, list.is_some())]);
        flow.gap(12.0);
        flow.text("Title", soft, false);
        flow.gap(4.0);
        let waits = form.waits;
        flow.field(Typed {
            field: Field::Title,
            editor: &form.title,
            keyboard: self.win.has_keyboard(Field::Title),
            least: 1,
            empty: if waits { "writing…" } else { "" },
        });
        flow.gap(12.0);
        flow.text("Text", soft, false);
        flow.gap(4.0);
        flow.field(Typed {
            field: Field::Text,
            editor: &form.text,
            keyboard: self.win.has_keyboard(Field::Text),
            least: 8,
            empty: if waits { "writing…" } else { "" },
        });
        flow.gap(12.0);
        // The box to tick.
        let on = On::Do(Do::AssignToMe);
        let side = (line * 0.8).round();
        let square = Rect::new(flow.x, flow.y + ((line - side) / 2.0).round(), side, side);
        let edge = if flow.hover == Some(&on) {
            strong
        } else {
            flow.set.soft
        };
        let edge = (edge, self.m.scale.max(1.0).round());
        let behind = self.colours.field.ground;
        flow.marks
            .push(Mark::boxed(square, self.m.pt(4.0), behind, edge));
        if form.mine {
            let blue = flow.set.ink(Hue::Blue);
            let mark = square.inside((side * 0.25).round());
            flow.marks.push(Mark::fill(mark, self.m.pt(2.0), blue));
        }
        let x = flow.x + side + self.m.pt(9.0);
        let room = self.m.cols((flow.w - side - self.m.pt(9.0)).max(1.0));
        let words = Span::new("assign to me", flow.set.text);
        let used = flow.words(x, flow.y, vec![words], room);
        let wide = x + self.m.wide(used) - flow.x;
        flow.hits.push(Hit {
            rect: Rect::new(flow.x, flow.y, wide, line),
            on,
        });
        flow.y += line;
        flow.gap(16.0);
        let under_way = self.win.is_under_way();
        let ready = !under_way && list.is_some() && !form.title.text().trim().is_empty();
        let short = list.map(|list| list.name.rsplit('/').next().unwrap_or("").trim());
        let words = match short {
            _ if under_way => "creating the ticket…".to_owned(),
            Some(short) if !short.is_empty() => {
                format!("create it in {}", text::cut(short, 24))
            }
            _ => "create the ticket".to_owned(),
        };
        flow.buttons(&[
            Button::when(&words, Do::CreateTicket, ready),
            Button::new("cancel", Do::LeaveForm),
        ]);
    }

    // ---- the narrow form ---------------------------------------------------

    fn narrow(&mut self, (_, top): (f32, f32), bottom: f32) {
        let m = self.m;
        let edge = m.pt(16.0);
        let around = self.colours.around.clone();
        let place = Rect::new(0.0, top, self.size.0, (bottom - top).max(m.pt(40.0)));
        let (x, w) = (edge, self.size.0 - 2.0 * edge);
        if self.win.page() != Front::Requests {
            self.settled(Rect { x, w, ..place });
            return;
        }
        let scroll = self.win.scroll(Area::List);
        let mut flow = self.flow(&around, x, w, scroll..scroll + place.h);
        let opened = self.win.opened();
        let row_h = self.row_height();
        let sections = self.sections();
        let mut lines = Vec::new();
        let mut latest = None;
        for (n, (section, count, folded, requests)) in sections.iter().enumerate() {
            if n > 0 {
                flow.gap(10.0);
            }
            self.head(&mut flow, *section, *count, *folded);
            flow.gap(6.0);
            if *folded {
                continue;
            }
            for request in requests {
                let y = flow.y;
                if opened.is_some_and(|o| o.id == request.id) {
                    // (Of one that is under what can be seen nothing is being read.)
                    let begins = self.card(&mut flow, request);
                    latest = begins.filter(|_| y < flow.seen.end - 4.0 * m.line());
                    lines.push((request.id, y..flow.y));
                    flow.gap(8.0);
                    continue;
                }
                lines.push((request.id, y..y + row_h));
                if y + row_h > flow.seen.start && y < flow.seen.end {
                    let rect = Rect::new(x, y, w, row_h);
                    let on = On::Row(request.id);
                    let chosen = self.win.chosen == Some(request.id);
                    if chosen {
                        let edge = (self.colours.outline, self.edge());
                        let fill = around.ground;
                        flow.marks.push(Mark::boxed(rect, m.pt(8.0), fill, edge));
                    } else if flow.hover == Some(&on) {
                        let behind = around.button;
                        flow.marks.push(Mark::fill(rect, m.pt(8.0), behind));
                    }
                    self.row(&mut flow, request, chosen, true);
                    flow.hits.push(Hit { rect, on });
                }
                flow.y = y + row_h;
                flow.gap(2.0);
            }
        }
        if sections.is_empty() {
            self.nothing(&mut flow);
        }
        flow.gap(8.0);
        self.page.take(Area::List, place, scroll, flow);
        self.page.lines = lines;
        let field = self.colours.field.clone();
        self.latest_button(Area::List, place, latest, &field);
    }

    /// A request opened in its place in the list, with the blue line round it. Returns
    /// where the last message of its mail begins.
    fn card(&self, flow: &mut Flow, request: &Request) -> Option<f32> {
        let m = self.m;
        let mut latest = None;
        let edge = (self.colours.outline, self.edge());
        let pane = self.colours.pane.clone();
        let over = std::mem::replace(&mut flow.set, pane);
        let (ground, strong, soft) = (flow.set.ground, flow.set.strong, flow.set.soft);
        flow.boxed(ground, edge, false, |flow| {
            // (Its head closes it again.)
            let top = flow.y;
            let right = flow.x + flow.w;
            let (time, pressing) = self.time_of(request);
            let ink = if pressing {
                flow.set.ink(Hue::Red)
            } else {
                soft
            };
            let begins = if time.is_empty() {
                right
            } else {
                flow.words_right(right, flow.y, Span::new(time, ink), 20) - m.pt(10.0)
            };
            let tags = tags(request);
            let begins = flow.tags_right(begins, flow.y, &tags, flow.w * 0.5) - m.pt(10.0);
            let room = m.cols((begins - flow.x).max(1.0));
            let name = Span::bold(title(request), strong);
            flow.words(flow.x, flow.y, vec![name], room);
            flow.y += m.line();
            self.of_whom(flow, flow.x, flow.y, right, request);
            flow.y += m.line();
            let head = Rect::new(flow.x, top, flow.w, flow.y - top);
            flow.hits.push(Hit {
                rect: head,
                on: On::Row(request.id),
            });
            flow.gap(12.0);
            let fill = self.colours.field.ground;
            let thin = (flow.set.field_edge, m.scale.max(1.0).round());
            flow.boxed(fill, thin, false, |flow| {
                let field = self.colours.field.clone();
                let over = std::mem::replace(&mut flow.set, field);
                latest = self.said(flow, request);
                flow.set = over;
            });
            flow.gap(16.0);
            let from = flow.y;
            self.todo(flow, request);
            flow.part("", String::new(), from);
        });
        flow.set = over;
        latest
    }

    // ---- connections -------------------------------------------------------

    fn account(&self, flow: &mut Flow, name: &str, state: &AccountState, which: Which) {
        let (strong, soft) = (flow.set.strong, flow.set.soft);
        let m = self.m;
        let (words, hue) = match state {
            AccountState::Connecting => ("connecting…", Hue::Amber),
            AccountState::Connected => ("connected", Hue::Green),
            AccountState::Refused(_) => ("sign in again", Hue::Red),
        };
        let high = flow.button_height();
        let lead = ((high - m.line()) / 2.0).round();
        let asks = self.win.disconnecting.as_ref() == Some(&which);
        let button = Button {
            words: match which == Which::Mail(String::new()) {
                true => "cancel",
                false => "disconnect",
            },
            does: Do::Disconnect(which.clone()),
            look: if asks { Look::Up } else { Look::Plain },
        };
        let wide = flow.button_width(button.words);
        let right = flow.x + flow.w;
        flow.button_at(right - wide, flow.y, &button, flow.w);
        let tag = [(words.to_owned(), hue)];
        let end = right - wide - m.pt(12.0);
        let begins = flow.tags_right(end, flow.y + lead, &tag, flow.w * 0.4);
        let room = m.cols((begins - m.pt(12.0) - flow.x).max(1.0));
        flow.words(flow.x, flow.y + lead, vec![Span::bold(name, strong)], room);
        flow.y += high;
        if let AccountState::Refused(why) = state {
            flow.gap(4.0);
            flow.text(why, soft, false);
        }
        if asks {
            flow.gap(4.0);
            let goes = match &which {
                Which::Mail(_) => {
                    "This account's mail and drafts will be deleted from this Mac. Nothing in Gmail \
                     changes."
                }
                Which::Tickets => {
                    "The tickets and their drafts will be deleted from this Mac. Nothing in ClickUp \
                     changes."
                }
                Which::Claude => {
                    "The key will be deleted from this Mac, and nothing new will be drafted. \
                     What's already written stays."
                }
            };
            flow.text(goes, soft, false);
            flow.gap(8.0);
            flow.buttons(&[
                Button {
                    words: "yes, disconnect",
                    does: Do::DisconnectSurely(which.clone()),
                    look: Look::Danger,
                },
                Button::new("no", Do::Disconnect(which)),
            ]);
        }
        flow.gap(8.0);
    }

    /// The fields and the button of something to connect.
    fn to_connect(&self, flow: &mut Flow, fields: &[(Field, &str)], words: &str, does: Do) {
        let soft = flow.set.soft;
        let mut ready = true;
        for (field, label) in fields {
            flow.text(label, soft, false);
            flow.gap(4.0);
            let editor = self.win.editor(*field);
            ready &= editor.is_some_and(|e| !e.text().trim().is_empty());
            if let Some(editor) = editor {
                flow.field(Typed {
                    field: *field,
                    editor,
                    keyboard: self.win.has_keyboard(*field),
                    least: 1,
                    empty: "",
                });
            }
            flow.gap(10.0);
        }
        flow.buttons(&[Button::when(words, does, ready)]);
    }

    fn connect(&self, flow: &mut Flow) {
        let (strong, ink, soft) = (flow.set.strong, flow.set.text, flow.set.soft);
        let accounts = &self.win.view.accounts;
        let part = |flow: &mut Flow, title: &str, about: &str| {
            flow.text(title, strong, true);
            flow.gap(2.0);
            flow.text(about, soft, false);
            flow.gap(12.0);
        };
        part(
            flow,
            "Gmail",
            "Your mail is only read. Nothing is sent, moved, or marked.",
        );
        for account in &accounts.mail {
            let which = Which::Mail(account.name.clone());
            self.account(flow, &account.name, &account.state, which);
        }
        if accounts.mail.is_empty() {
            for (n, step) in GMAIL_STEPS.iter().enumerate() {
                flow.text(&format!("{}. {step}", n + 1), ink, false);
                flow.gap(3.0);
            }
        } else {
            flow.gap(4.0);
            flow.text(
                "You can add another account. A client from Google's setup page works for one \
                 account only, so make another there, signed in to the one you add.",
                soft,
                false,
            );
        }
        flow.gap(8.0);
        flow.buttons(&[Button::new(
            "open Google's setup page",
            Do::Browse(GMAIL_SETUP.to_owned()),
        )]);
        flow.gap(10.0);
        self.to_connect(
            flow,
            &[
                (Field::MailClient, "Client ID"),
                (Field::MailSecret, "Client secret"),
            ],
            "sign in to Gmail in your browser",
            Do::ConnectMail,
        );
        flow.gap(30.0);
        part(
            flow,
            "ClickUp",
            "Tickets are read automatically. They change only when you press a button that says \
             so.",
        );
        match &accounts.tickets {
            Some(account) => {
                self.account(flow, &account.name, &account.state, Which::Tickets);
                // (Only one is looked at: whoever has several says which.)
                if accounts.workspaces.len() > 1 {
                    flow.text("Tickets come from this workspace:", soft, false);
                    flow.gap(6.0);
                    let mut all = Vec::new();
                    for one in &accounts.workspaces {
                        let up = one.name == account.name;
                        all.push(Button {
                            words: &one.name,
                            does: Do::ChooseWorkspace(one.id.clone()),
                            look: if up { Look::Up } else { Look::Plain },
                        });
                    }
                    flow.buttons(&all);
                }
            }
            None => {
                flow.text(
                    "In ClickUp: your picture, Settings, Apps, API Token, Generate. It starts \
                     with pk_.",
                    ink,
                    false,
                );
                flow.gap(10.0);
                self.to_connect(
                    flow,
                    &[(Field::TicketsToken, "API token")],
                    "connect ClickUp",
                    Do::ConnectTickets,
                );
            }
        }
        flow.gap(30.0);
        part(
            flow,
            "Claude",
            "Claude works out what's needed, which ticket it's about, and the prompts, through its \
             API. That's billed to this key, not to a Claude plan.",
        );
        match &accounts.claude {
            Some(account) => {
                let name = format!("key …{}", account.name.trim_start_matches('…'));
                self.account(flow, &name, &account.state, Which::Claude);
            }
            None => {
                flow.text(
                    "In the Claude Console: API keys, Create key. It starts with sk-ant-.",
                    ink,
                    false,
                );
                flow.gap(10.0);
                self.to_connect(
                    flow,
                    &[(Field::ClaudeKey, "API key")],
                    "connect Claude",
                    Do::ConnectClaude,
                );
            }
        }
        flow.gap(30.0);
        part(
            flow,
            "Limit",
            "When this month's cost reaches the limit, Claude isn't used again until next month.",
        );
        self.to_connect(
            flow,
            &[(Field::Limit, "US dollars per month")],
            "set limit",
            Do::SetLimit,
        );
        flow.gap(30.0);
        part(
            flow,
            "Delete everything",
            "Deletes the mail, tickets, and drafts kept on this Mac, and every sign-in above. \
             Nothing in Gmail or ClickUp is deleted.",
        );
        if self.win.forgetting {
            flow.buttons(&[
                Button {
                    words: "yes, delete everything",
                    does: Do::ForgetSurely,
                    look: Look::Danger,
                },
                Button::new("no", Do::Forget),
            ]);
        } else {
            flow.buttons(&[Button::new("delete everything…", Do::Forget)]);
        }
    }

    // ---- a list to choose from ---------------------------------------------

    /// What there is to choose from, with a field to look for something in it: under
    /// the button that asked for it, or over it where there is more room, and over
    /// everything else.
    fn chooser(&mut self) {
        let Some(chooser) = &self.win.chooser else {
            return;
        };
        let m = self.m;
        let does = On::Do(Do::Choose(chooser.what));
        let mut hits = self.page.hits.iter().rev();
        let Some(by) = hits.find(|hit| hit.on == does).map(|hit| hit.rect) else {
            return;
        };
        let entries = self.win.entries();
        let set = self.colours.field.clone();
        // As wide as the column that the button is in.
        let (margin, pad, gap) = (m.pt(10.0), m.pt(10.0), m.pt(4.0));
        let column = self.page.areas.iter().rev();
        let column = column
            .map(|area| area.rect)
            .find(|rect| rect.has((by.x + 1.0, by.y + 1.0)))
            .unwrap_or(Rect::new(0.0, 0.0, self.size.0, self.size.1));
        let inset = m.pt(22.0);
        let w = (column.w - 2.0 * inset)
            .max(m.wide(44))
            .min(m.wide(90))
            .min(self.size.0 - 2.0 * margin);
        let x = (column.x + inset).min(self.size.0 - margin - w).max(margin);
        let below = self.size.1 - margin - by.bottom() - gap;
        let above = by.y - gap - margin;
        let under = below >= above || below >= m.pt(320.0);
        let room = if under { below } else { above }
            .min(m.pt(CHOOSER))
            .max(m.pt(120.0));
        let field = m.line() + 2.0 * m.pt(5.0);
        let list_room = (room - field - 3.0 * pad).max(m.line());

        // (Laid out once to know how long it is, and how much of it there is room
        // for.)
        let inner_w = w - 2.0 * pad;
        let scroll = self.win.scroll(Area::Menu);
        let mut flow = self.flow(&set, x + pad, inner_w, scroll..scroll + list_room);
        let lines = self.entries(&mut flow, &entries);
        let list_h = flow.y.min(list_room).round();
        let h = field + list_h + 3.0 * pad;
        let y = if under {
            by.bottom() + gap
        } else {
            by.y - gap - h
        };
        let rect = Rect::new(x, y.max(margin), w, h);
        // (A press beside it only closes it.)
        self.page.hits.push(Hit {
            rect: Rect::new(0.0, 0.0, self.size.0, self.size.1),
            on: On::Nothing,
        });
        let edge = (self.colours.outline, m.scale.max(1.0).round());
        self.page
            .marks
            .push(Mark::boxed(rect, m.pt(9.0), set.ground, edge));
        let find = {
            let mut find = self.flow(&set, x + pad, inner_w, f32::MIN..f32::MAX);
            find.y = rect.y + pad;
            find.field(Typed {
                field: Field::Choose,
                editor: &chooser.find,
                keyboard: self.win.focused,
                least: 1,
                empty: match chooser.what {
                    Choosing::List => "find a list",
                    _ => "find a session or a project, on any Mac",
                },
            });
            (find.marks, find.hits, find.fields, find.caret)
        };
        self.page.marks.extend(find.0);
        self.page.hits.extend(find.1);
        self.page.fields.extend(find.2);
        let list = Rect::new(rect.x + pad, rect.y + 2.0 * pad + field, inner_w, list_h);
        self.page.take(Area::Menu, list, scroll, flow);
        self.page.caret = find.3.map(|caret| (caret, None));
        self.page.entries = lines;
    }

    /// The entries of such a list, one under another. Returns where each is.
    fn entries(&self, flow: &mut Flow, entries: &[Entry]) -> Vec<Range<f32>> {
        let m = self.m;
        let (strong, soft) = (flow.set.strong, flow.set.soft);
        let (line, over) = (m.line(), m.pt(5.0));
        let Some(chooser) = &self.win.chooser else {
            return Vec::new();
        };
        let mut lines = Vec::with_capacity(entries.len());
        if entries.is_empty() {
            let words = if chooser.find.is_empty() {
                "nothing to choose from yet"
            } else {
                "nothing found"
            };
            flow.text(words, soft, false);
        }
        let looking = self.win.machines.iter().filter(|m| m.looks);
        let looking: Vec<&str> = looking.map(|m| m.name.as_str()).collect();
        if self.win.is_searching() && !looking.is_empty() {
            // (Over them: they may be many.)
            let words = format!("still searching on {}…", looking.join(", "));
            flow.text(&words, soft, false);
            flow.gap(4.0);
        }
        for (n, entry) in entries.iter().enumerate() {
            let here = chooser.at == n;
            let several = match entry {
                Entry::New { places, .. } => places.len() > 1,
                _ => false,
            };
            let one_line = matches!(entry, Entry::List { .. });
            let mut h = line + 2.0 * over;
            if !one_line {
                h += line;
            }
            if several {
                h += line + m.pt(5.0);
            }
            let from = flow.y;
            lines.push(from..from + h);
            flow.y += h;
            if !flow.in_sight(from, h) {
                continue;
            }
            let rect = Rect::new(flow.x, from, flow.w, h);
            let on = if here { chooser.on } else { 0 };
            let does = On::Do(entry.does(on));
            if here {
                let behind = super::colours::mix(flow.set.ground, self.colours.outline, 0.28);
                flow.marks.push(Mark::fill(rect, m.pt(7.0), behind));
            } else if flow.hover == Some(&does) {
                flow.marks
                    .push(Mark::fill(rect, m.pt(7.0), flow.set.button));
            }
            flow.hits.push(Hit { rect, on: does });
            let x = flow.x + m.pt(10.0);
            let right = flow.x + flow.w - m.pt(10.0);
            let y = from + over;
            // Its machine at the right, and what it is before that.
            let place = match entry {
                Entry::Talk { target, .. } => Some(place_in(target)),
                Entry::New { places, .. } => places.get(on).or(places.first()),
                _ => None,
            };
            let mut end = right;
            if let Some(place) = place.filter(|place| self.shows_machine(place)) {
                let w = flow.tag_width(&self.machine_words(place));
                self.machine_tag(flow, right - w, y, place);
                end -= w + m.pt(10.0);
            }
            let room = m.cols((end - x).max(1.0));
            let whole = m.cols((right - x).max(1.0));
            let ago = |at: &Option<SystemTime>| at.map(|at| text::ago(text::since(at, self.now)));
            let (name, about) = match entry {
                Entry::Talk {
                    title,
                    target,
                    last,
                    open,
                    stale,
                } => {
                    let mut parts = vec![folder_of(place_in(target)).to_owned()];
                    parts.extend(ago(last));
                    if *open {
                        parts.push("open".to_owned());
                    }
                    if let Some(at) = stale {
                        let long = text::ago(text::since(*at, self.now));
                        parts.push(format!("as of {long} ago"));
                    }
                    (title.clone(), parts.join(" · "))
                }
                Entry::New { name, places, last } => {
                    let place = places.get(on).or(places.first());
                    let dir = place.map_or("", |p| p.dir.as_str());
                    let about = match ago(last) {
                        Some(ago) if on == 0 && several && ago != "now" => {
                            format!("{dir} · last worked on {ago} ago")
                        }
                        _ => dir.to_owned(),
                    };
                    (format!("+ new session in {name}"), about)
                }
                Entry::Nowhere => (
                    "wherever it fits".to_owned(),
                    "Adjutant picks the project".to_owned(),
                ),
                Entry::List { name, .. } => (name.clone(), String::new()),
            };
            flow.words(x, y, vec![Span::new(name, strong)], room);
            if one_line {
                continue;
            }
            flow.words(x, y + line, vec![Span::new(about, soft)], whole);
            if let Entry::New { places, .. } = entry
                && several
            {
                let y = y + 2.0 * line + m.pt(5.0);
                let used = flow.words(x, y, vec![Span::new("or on", soft)], whole);
                let mut at = x + m.wide(used) + m.pt(10.0);
                for (n, place) in places.iter().enumerate() {
                    if n == on {
                        continue;
                    }
                    let w = flow.tag_width(&self.machine_words(place));
                    if at + w > right {
                        break;
                    }
                    self.machine_tag(flow, at, y, place);
                    flow.hits.push(Hit {
                        rect: Rect::new(at, y, w, line),
                        on: On::Do(Do::Pick(Target::New(place.clone()))),
                    });
                    at += w + m.pt(8.0);
                }
            }
        }
        lines
    }
}

/// Whether something was written once a session was done with a request. (It goes when a
/// session begins to work on it again.)
fn has_drafts(request: &Request) -> bool {
    let is = |draft: &Draft| matches!(draft, Draft::Ready(text) if !text.trim().is_empty());
    is(&request.update) || is(&request.reply)
}

const HAND_OVER: &str = "open in Claude Code ⌘↩";

/// Where a client id and its secret come from: Google's page for a client that works for
/// the account that makes it and no other. It makes the project, turns the Gmail API on,
/// and needs nothing published or verified, and its sign-ins don't end after a week.
const GMAIL_SETUP: &str =
    "https://console.cloud.google.com/auth/overview/personal?apis=ws&clientType=desktop";
const GMAIL_STEPS: [&str; 3] = [
    "Open Google's setup page, signed in to the account whose mail you want.",
    "The type is Desktop app. Leave the box about an AI-powered agent empty, agree to Google's \
     policy, and press Continue.",
    "Copy the client's ID and secret here. Then sign in with that same account. (If it's a \
     company's, the company may have to allow it first.)",
];

/// What a request is called.
pub fn title(request: &Request) -> &str {
    let named = request.title.trim();
    if !named.is_empty() {
        return named;
    }
    let subject = request.threads.first().map(|t| t.subject.trim());
    let ticket = request.tickets.first().map(|t| t.title.trim());
    let mut names = [subject, ticket].into_iter().flatten();
    names.find(|n| !n.is_empty()).unwrap_or("(no title)")
}

fn checked(win: &Window, now: SystemTime) -> String {
    if win.view.checking {
        return "checking…".to_owned();
    }
    match win.view.checked {
        Some(at) => match text::ago(text::since(at, now)).as_str() {
            "now" => "checked just now".to_owned(),
            ago => format!("checked {ago} ago"),
        },
        None => String::new(),
    }
}

#[cfg(test)]
pub(super) mod tests;
