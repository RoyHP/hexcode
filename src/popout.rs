//! A session in a window of its own.
//!
//! The main window is a stack of previews beside one or two sessions at
//! full size, and that shape wants a wide screen. A session can be popped
//! out of it into a small window that holds nothing else: to be put on
//! another display, made as large as that display, and read there while
//! the main window keeps the stack.
//!
//! Such a window is the same app's, drawn by the same workspace. The
//! session stays in the stack, set back, and keeps its place and its
//! number there; it is never also at full size in the main window. Closing
//! its window brings it back. Nothing of this is remembered when the app
//! quits: next time the session is in the main window again.
//!
//! What is here is what can be said without a window or a picture: which
//! window something is for, how a small window is laid out, where a key
//! pressed in one goes, who takes a place in the main window when its
//! session leaves, and what the bar across the top shows. The workspace
//! does the rest (`workspace::popout`), and the app gives each a window.

use std::time::{Duration, Instant};

use crate::{
    font::CellMetrics,
    session::{Grid, Key, KeyAction, KeyInput, Mods, SessionId},
    stage::{Glow, LABEL_SCALE},
};

/// One of the app's windows: the main one, or the one a session was
/// popped out into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Win {
    Main,
    Pop(SessionId),
}

/// What the workspace asks of whoever keeps the windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// A window is wanted for this session. Whoever makes it says so
    /// (`Workspace::pop_out`), and only then does the session leave the
    /// main window: a window that cannot be made changes nothing.
    Open(SessionId),
    /// The session's window is no longer wanted: it has come back to the
    /// main window, or has closed.
    Close(SessionId),
    /// Bring a window to the front and give it the keyboard.
    Raise(Win),
}

/// A window as it first opens, in points, and the least it can be made.
pub const FIRST_SIZE: (f64, f64) = (720.0, 860.0);
pub const LEAST_SIZE: (f64, f64) = (380.0, 260.0);

/// The bar across the top, in points: how high it is, and how far its
/// glow reaches under it.
const BAR: f32 = 4.0;
const BAR_GLOW: f32 = 12.0;
/// Between the terminal and the window's sides, in points.
const SIDE: f32 = 6.0;
/// The border inside the terminal's picture, in points, as in the main
/// window.
const PAD: f32 = 8.0;

/// Where things go in a session's own window. All values are physical
/// pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// The terminal's grid, before any rows are given up to what is said
    /// above it.
    pub grid: Grid,
    /// The terminal's picture: its size, and its centre.
    pub tile: (f32, f32),
    pub center: (f32, f32),
    /// The bar: across the whole window from its top edge, this high.
    pub bar_h: f32,
    pub bar_glow: f32,
    /// The line the session's title is written on: where it starts, where
    /// it must end, and its middle.
    pub title_left: f32,
    pub title_right: f32,
    pub title_y: f32,
    /// Scale of label text relative to terminal text, the height of a
    /// line of it, and the space kept around one.
    pub label_scale: f32,
    pub label_h: f32,
    pub label_gap: f32,
}

impl Place {
    /// `top_inset` is the height of the window's title bar, which lies
    /// over the top of the content, and `buttons` how far in from the
    /// left the window's own buttons reach there.
    pub fn new(
        viewport: (u32, u32),
        scale: f32,
        top_inset: f32,
        buttons: f32,
        cell: CellMetrics,
    ) -> Self {
        let (w, h) = (viewport.0 as f32, viewport.1 as f32);
        let bar_h = (BAR * scale).round().max(2.0);
        let side = (SIDE * scale).round();
        let pad = (PAD * scale).round() as u32;
        let label_h = (cell.height as f32 * LABEL_SCALE).round();
        let label_gap = (5.0 * scale).round();
        let strip = label_h + 2.0 * label_gap;
        // The title has the title bar's row, under the bar, or a row of
        // its own where there is no title bar or it is too low for one.
        let head = top_inset.max(bar_h + strip).round();
        // As high a strip under the terminal, for the tag that belongs
        // with what is typed at the foot of a session.
        let foot = strip + (2.0 * scale).round();
        let area = ((w - 2.0 * side).max(1.0), (h - head - foot).max(1.0));
        let grid = Grid::fit(area.0 as u32, area.1 as u32, cell.width, cell.height, pad);
        let (tile_w, tile_h) = grid.pixel_size();
        let (tile_w, tile_h) = (tile_w as f32, tile_h as f32);
        // Its top-left on whole pixels, so its texture maps 1:1 onto the
        // screen.
        let left = (side + ((area.0 - tile_w) / 2.0).max(0.0)).floor();
        let title_left = if top_inset > 0.0 {
            buttons.round()
        } else {
            left + (6.0 * scale).round()
        };
        Self {
            grid,
            tile: (tile_w, tile_h),
            center: (left + tile_w / 2.0, head + tile_h / 2.0),
            bar_h,
            bar_glow: (BAR_GLOW * scale).round(),
            title_left,
            title_right: (w - (10.0 * scale).round()).max(title_left),
            title_y: (bar_h + (head - bar_h) / 2.0).round(),
            label_scale: LABEL_SCALE,
            label_h,
            label_gap,
        }
    }

    /// How many cells of label text fit in `width` pixels.
    pub fn label_cols(&self, width: f32, cell: CellMetrics) -> usize {
        let cell_w = (cell.width as f32 * self.label_scale).max(1.0);
        (width / cell_w).floor().clamp(0.0, 400.0) as usize
    }

    /// The top-left corner of the terminal's picture.
    pub fn origin(&self) -> (f32, f32) {
        (
            self.center.0 - self.tile.0 / 2.0,
            self.center.1 - self.tile.1 / 2.0,
        )
    }
}

/// What the bar across the top of a session's own window shows: the
/// status glow a preview in the stack has all round it, as one line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    /// The colour of the glow, and that of the line under it where the
    /// two say different things (a session whose own turn has ended while
    /// its subagents work on).
    pub color: [f32; 3],
    pub edge: Option<[f32; 3]>,
    /// How strongly it shows, 0 to 1. Nothing is drawn at 0.
    pub level: f32,
    /// How much of the window's width it still covers, from the left: it
    /// draws back as the prompt cache runs out, as a preview's edge does.
    pub progress: f32,
    /// It changes by itself as time passes, and is to be drawn again now
    /// and then.
    pub counting: bool,
}

/// How strongly the bar shows for a session that waits: held steady,
/// where a preview's glow pulses. It is under the reader's eyes already.
const BAR_STEADY: f32 = 0.9;
/// And for one whose connection is down: what it was doing when it went,
/// which nobody can do anything about until it is back.
const BAR_OFFLINE: f32 = 0.35;

/// The bar for a session whose preview would glow as `glow` says.
pub fn bar(glow: Glow, offline: bool) -> Bar {
    if glow.intensity <= 0.0 {
        return Bar {
            color: [0.0; 3],
            edge: None,
            level: 0.0,
            progress: 1.0,
            counting: false,
        };
    }
    let level = if offline {
        glow.intensity.min(BAR_OFFLINE)
    } else if glow.animated {
        BAR_STEADY
    } else {
        glow.intensity.min(1.0)
    };
    Bar {
        color: glow.color,
        edge: (glow.edge != glow.color).then_some(glow.edge),
        level,
        progress: glow.progress.clamp(0.0, 1.0),
        counting: glow.animated || glow.progress < 1.0,
    }
}

/// Where a key pressed in a session's own window goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyRoute {
    /// To the session, as typing.
    Session,
    Quit,
    /// The clipboard is to be pasted into the session.
    Paste,
    /// What is selected in the session is copied.
    Copy,
    /// The window closes and its session goes back to the main window.
    /// Nothing ends.
    Back,
    /// The prompt picker opens in this window, for this session.
    Prompts,
    /// Typing is let through to a session billed per token.
    Accept,
    /// Focus goes on to the next thing on screen.
    Around,
    /// The main window comes forward and the key is pressed there.
    Main,
    /// A new session is started beside this window's own: in its folder,
    /// on its machine (`shell`: a shell, not Claude). It appears in the
    /// main window, which comes forward.
    Beside {
        shell: bool,
    },
    /// The session at this place in the stack is shown: in the main
    /// window, or by bringing its own forward, whichever it is in.
    Show(usize),
    /// The session that has waited longest is gone to, wherever it is.
    Jump,
    /// Nobody's: a shortcut that has no meaning here, or one held down.
    Nothing,
}

/// Where a key goes that is pressed in a session's own window with no
/// panel open there. Shortcuts that are about this one session act on
/// it; those about the stack or the app go to the main window; and the
/// one that closes a session everywhere else only closes the window,
/// since a session ended by a key meant for a window is not got back.
pub fn key_route(input: &KeyInput) -> KeyRoute {
    if !input.mods.contains(Mods::SUPER) {
        return KeyRoute::Session;
    }
    // Shortcuts act once per press, as in the main window.
    if input.action != KeyAction::Press {
        return KeyRoute::Nothing;
    }
    let shift = input.mods.contains(Mods::SHIFT);
    match input.key {
        Key::Q => KeyRoute::Quit,
        Key::V => KeyRoute::Paste,
        Key::C => KeyRoute::Copy,
        Key::W => KeyRoute::Back,
        Key::O if shift => KeyRoute::Back,
        Key::O => KeyRoute::Around,
        Key::P => KeyRoute::Prompts,
        Key::Enter | Key::NumpadEnter => KeyRoute::Accept,
        // Beside the session whose window the key was pressed in, not
        // the one the main window happens to show.
        Key::N if shift => KeyRoute::Beside { shell: false },
        Key::T => KeyRoute::Beside { shell: true },
        Key::N | Key::M | Key::R | Key::Comma | Key::D => KeyRoute::Main,
        Key::J => KeyRoute::Jump,
        Key::Digit1 => KeyRoute::Show(0),
        Key::Digit2 => KeyRoute::Show(1),
        Key::Digit3 => KeyRoute::Show(2),
        Key::Digit4 => KeyRoute::Show(3),
        Key::Digit5 => KeyRoute::Show(4),
        Key::Digit6 => KeyRoute::Show(5),
        Key::Digit7 => KeyRoute::Show(6),
        Key::Digit8 => KeyRoute::Show(7),
        Key::Digit9 => KeyRoute::Show(8),
        // Find, and a session's options, are the main window's for now:
        // here they do nothing, rather than act on another session.
        _ => KeyRoute::Nothing,
    }
}

/// Which window comes forward for a key that goes to a session: none
/// when there is no such session, or it is in the window the key was
/// pressed in; otherwise the one window the session is in, decided before
/// anything is raised. (The main window raised first, and the session's
/// own after it, would be two changes of focus, and a change of Space if
/// the main window is on another.)
pub fn raised_for(from: Win, to: Option<SessionId>, popped: bool) -> Option<Win> {
    let to = to?;
    let win = if popped { Win::Pop(to) } else { Win::Main };
    (win != from).then_some(win)
}

/// How long a shortcut that moved the keyboard to another window goes on
/// being taken for the same press, at the very most.
const HELD_MOST: Duration = Duration::from_secs(3);

/// The key of a shortcut that moved the keyboard to another window, which
/// may still be down. Held, it repeats in the window the keyboard went
/// to, and the first of those repeats may arrive there looking like a
/// press: Cmd+W, which only closed a session's own window, would go on to
/// end the session in the main one. So that key does nothing in any
/// window until it has come up, or Cmd has in the window the keyboard went
/// to, or three seconds have passed since it was pressed (its coming up
/// can go to a window that has closed).
///
/// Cmd is taken to have come up only on the word of the window the
/// keyboard went to. The one it left is told that every modifier is up
/// the moment it loses the keyboard, whatever is held, and that says
/// nothing of the keys.
#[derive(Clone, Copy, Debug, Default)]
pub struct Held(Option<(Key, Option<Win>, Instant)>);

impl Held {
    /// A shortcut with this key has just moved the keyboard, `to` that
    /// window if it is known which.
    pub fn moved(&mut self, key: Key, to: Option<Win>, now: Instant) {
        self.0 = Some((key, to, now));
    }

    /// A key did something (`up`: it came up) in any window. Returns
    /// whether it is the rest of that shortcut, and so nobody's.
    pub fn drops(&mut self, key: Key, up: bool, now: Instant) -> bool {
        let Some((held, _, pressed)) = self.0 else {
            return false;
        };
        // (Counted from the press, and not from what was last heard of
        // the key: however long it is held, this is over in that time.)
        if now.saturating_duration_since(pressed) >= HELD_MOST {
            self.0 = None;
            return false;
        }
        if key != held {
            return false;
        }
        if up {
            self.0 = None;
        }
        true
    }

    /// The window `from` says Cmd is down, or no longer: with it up
    /// where the keyboard went, the shortcut is over.
    pub fn cmd(&mut self, from: Win, down: bool) {
        if let Some((_, to, _)) = self.0
            && !down
            && to.is_none_or(|to| to == from)
        {
            self.0 = None;
        }
    }
}

/// How long after Cmd+W has brought a session back from its own window
/// the same keys do nothing in the main window.
const BACK_TWICE: Duration = Duration::from_millis(1500);

/// Cmd+W in a session's own window brings the session back and ends
/// nothing. Pressed twice, it would do that and then, the keyboard being
/// in the main window by the second press, end the session there: the
/// same hand, meaning the same thing. So for a moment after the first,
/// Cmd+W does nothing in the main window; unless some other key was
/// pressed in between, which makes the next Cmd+W a new thought.
#[derive(Clone, Copy, Debug, Default)]
pub struct Back(Option<Instant>);

impl Back {
    /// Cmd+W has just brought a session back.
    pub fn came(&mut self, now: Instant) {
        self.0 = Some(now);
    }

    /// A key went down in the main window (`close`: it is Cmd+W;
    /// `modifier`: it is Shift, Cmd or the like, which says nothing).
    /// Returns whether it is that second press, to be dropped.
    pub fn drops(&mut self, close: bool, modifier: bool, now: Instant) -> bool {
        let Some(came) = self.0 else {
            return false;
        };
        if now.saturating_duration_since(came) >= BACK_TWICE {
            self.0 = None;
            return false;
        }
        if modifier {
            return false;
        }
        if !close {
            self.0 = None;
        }
        close
    }
}

/// Whether a key pressed in the main window is one that `Back` keeps
/// from acting just after Cmd+W brought a session back: Cmd+W again,
/// which would end the session; and, if what came back is a session whose
/// program has ended (`exited`: only what it printed is left), Enter and
/// Escape, which would dismiss that at once, unread.
pub fn undoes_coming_back(key: Key, cmd: bool, exited: bool) -> bool {
    (cmd && key == Key::W) || (exited && matches!(key, Key::Enter | Key::NumpadEnter | Key::Escape))
}

/// How a session comes back to the main window when its own closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Return {
    /// It is shown there, in the place of the session that has the
    /// keyboard there.
    pub shown: bool,
    /// The main window comes forward and takes the keyboard.
    pub raise: bool,
}

/// A session's own window is closing and the session goes back to the
/// main one. If its window had the keyboard, the session is what the user
/// was at: it is shown in the main window, which takes the keyboard. If it
/// had not (its red button can be clicked while the keyboard is
/// elsewhere, in another app even), nothing is brought forward and
/// nothing on screen changes hands: the session goes back to its place in
/// the stack, and is shown only if the main window had nothing to show.
pub fn comes_back(had_keyboard: bool, main_shows_one: bool) -> Return {
    Return {
        shown: had_keyboard || !main_shows_one,
        raise: had_keyboard,
    }
}

/// A time during which what is typed is dropped: until a pause in the
/// typing (the first instant, put off by each key), and at most until the
/// second. It follows a session going away under the typist's hands.
pub type Quiet = Option<(Instant, Instant)>;

/// Whether something typed at `now` is dropped. `typing`: it is a key
/// going down or held, which puts the end of the quiet off by `pause`;
/// one coming up, or a modifier, does not.
pub fn quiet_drops(quiet: &mut Quiet, now: Instant, typing: bool, pause: Duration) -> bool {
    match *quiet {
        Some((until, most)) if now < until && now < most => {
            if typing {
                *quiet = Some((now + pause, most));
            }
            true
        }
        _ => {
            *quiet = None;
            false
        }
    }
}

/// Whether a waiting session's glow is held steady in the main window,
/// with only its countdown brought up to date now and then: one at full
/// size there, where the pulse cannot be seen, and one whose own window
/// can be seen, where the bar says the same and somebody is looking. The
/// preview of one whose own window is hidden pulses like any other: it
/// calls for someone.
pub fn glow_steady(at_full_size: bool, pop_visible: Option<bool>) -> bool {
    at_full_size || pop_visible == Some(true)
}

/// The least the session's name and title are cut to, in cells, for the
/// share of the context window in use to stay beside them. With less
/// room than that the percentage goes too, and the title has it all.
const TITLE_LEAST: usize = 12;

/// What a session's own window says of the other sessions that wait for
/// an answer: how many, in words. Never the bare number, which beside a
/// percentage reads as nothing at all.
pub fn waiting_words(count: usize) -> String {
    if count == 0 {
        String::new()
    } else {
        format!(" {count} waiting ")
    }
}

/// What is on the title's line of a session's own window, of all that
/// could be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TitleLine {
    /// The count of other sessions waiting is said.
    pub count: bool,
    /// The first of the forms of model and effort that is used (they come
    /// fullest first); None for neither.
    pub detail: Option<usize>,
    /// The name and title are cut to this many cells; None for whole, or
    /// for all the room there is once the percentage has gone too.
    pub cut: Option<usize>,
}

/// What gives way on the title's line as the window gets narrower, in
/// this order: the effort, the model, the count of sessions waiting, then
/// the title, down to a few words, and last the percentage.
///
/// `line` is the cells there are; `left` what the name and title take
/// whole; `fixed` what never gives way before the title does (the chip of
/// another machine, what is being paid, the percentage, and the gaps
/// between them); `count` the cells of the count, 0 if nobody waits; and
/// `details` the cells of each form of model and effort, fullest first.
pub fn title_line(
    line: usize,
    left: usize,
    fixed: usize,
    count: usize,
    details: &[usize],
) -> TitleLine {
    // The count stays while the title is whole beside it.
    let counted = count > 0 && left + fixed + count <= line;
    let taken = left + fixed + if counted { count } else { 0 };
    // Model and effort only beside both of those; and never back again
    // once the count has had to go for lack of room.
    let detail = if count > 0 && !counted {
        None
    } else {
        details.iter().position(|cells| taken + cells + 3 <= line)
    };
    let room = line.saturating_sub(fixed);
    let cut = (left > room && room >= TITLE_LEAST.min(left)).then_some(room);
    TitleLine {
        count: counted,
        detail,
        cut,
    }
}

/// How much of a picture is shown, from its top-left corner, across and
/// down, in a box of other proportions: all of it one way and as much the
/// other way as keeps its shapes as they are. A terminal's picture begins
/// at its top-left corner, so that is the part kept; stretched to the
/// box, its letters would be squeezed.
pub fn crop(picture: (f32, f32), frame: (f32, f32)) -> (f32, f32) {
    if picture.0 <= 0.0 || picture.1 <= 0.0 || frame.0 <= 0.0 || frame.1 <= 0.0 {
        return (1.0, 1.0);
    }
    let (wide, high) = (picture.0 / picture.1, frame.0 / frame.1);
    if wide > high {
        ((high / wide).min(1.0), 1.0)
    } else {
        (1.0, (wide / high).min(1.0))
    }
}

/// Where a session's own window first appears, in points from the
/// top-left of all the displays: by the main window's top-left corner,
/// each one a step further down and right than the last, and wholly on
/// the display the main window is on (`screen`: that display's corner and
/// size) wherever that leaves room for it.
pub fn first_place(
    main: (f64, f64),
    screen: ((f64, f64), (f64, f64)),
    size: (f64, f64),
    nth: usize,
) -> (f64, f64) {
    let step = 48.0 + 28.0 * (nth % 6) as f64;
    let ((left, top), (wide, high)) = screen;
    // (A window larger than the display starts at the display's corner.)
    let keep = |at: f64, from: f64, room: f64, len: f64| at.min(from + room - len).max(from);
    (
        keep(main.0 + step, left, wide, size.0),
        keep(main.1 + step, top, high, size.1),
    )
}

/// Where the button that pops a session out is, given the middle of the
/// close button at the window's top-right corner, the radius of both and
/// the display's scale: under the close button, down the window's edge.
/// (Beside it, it would lie on the end of the row of tags over the
/// window, and take clicks meant for the last of them.)
pub fn button_center(close: (f32, f32), radius: f32, scale: f32) -> (f32, f32) {
    (close.0, close.1 + 2.0 * radius + 6.0 * scale)
}

/// Whether the button takes a press at `point`: only if it was `drawn`
/// in the picture now on screen. It appears when the pointer comes by the
/// window's corner; but a click arrives as a move and a press with no
/// picture drawn between them, and the first move a window hears after
/// the keyboard was elsewhere is that one. A button nobody has seen is
/// not one to press by accident.
pub fn button_takes(drawn: bool, point: (f32, f32), center: (f32, f32), radius: f32) -> bool {
    let (dx, dy) = (point.0 - center.0, point.1 - center.1);
    drawn && dx * dx + dy * dy <= radius * radius
}

/// Who is at full size in the main window: the session with the keyboard
/// there, the one beside it when there are two columns, and which column
/// the first is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seats {
    pub active: Option<SessionId>,
    pub second: Option<SessionId>,
    pub focus_right: bool,
}

impl Seats {
    pub fn holds(&self, id: SessionId) -> bool {
        self.active == Some(id) || self.second == Some(id)
    }
}

/// The main window's seats once `leaving` has left them for a window of
/// its own. It stays in the `stack`, and its place there decides who
/// takes its seat, as when a session is closed: the one below it, or
/// failing that the one above, of those that are `free` (not in a window
/// of their own, and not in the other seat). With none, the other column
/// carries on alone; with nobody there either, the main window shows no
/// session at full size.
pub fn vacate(
    seats: Seats,
    stack: &[SessionId],
    leaving: SessionId,
    free: impl Fn(SessionId) -> bool,
) -> Seats {
    let mut seats = seats;
    if seats.second == Some(leaving) {
        seats.second = None;
    }
    if seats.active != Some(leaving) {
        return seats;
    }
    let second = seats.second;
    let free = |id: &SessionId| *id != leaving && Some(*id) != second && free(*id);
    let place = stack
        .iter()
        .position(|&id| id == leaving)
        .unwrap_or(stack.len());
    let below = stack.iter().skip(place + 1).copied().find(free);
    let above = stack.iter().take(place).rev().copied().find(free);
    if let Some(next) = below.or(above) {
        seats.active = Some(next);
    } else if let Some(other) = seats.second.take() {
        seats.active = Some(other);
        seats.focus_right = !seats.focus_right;
    } else {
        seats.active = None;
    }
    seats
}

/// Something focus can be on: one of the main window's columns, or a
/// session's own window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Column(usize),
    Pop(SessionId),
}

/// Where focus goes next from `from`, round everything on screen: the
/// main window's columns, left then right, then each session in a window
/// of its own, and back to the first. `columns` is how many of the main
/// window's columns have a session in them. Nowhere, if there is nowhere
/// else to go.
pub fn around(columns: usize, pops: &[SessionId], from: Stop) -> Option<Stop> {
    let stops: Vec<Stop> = (0..columns.min(2))
        .map(Stop::Column)
        .chain(pops.iter().copied().map(Stop::Pop))
        .collect();
    let next = match stops.iter().position(|stop| *stop == from) {
        Some(at) => stops[(at + 1) % stops.len()],
        // From somewhere that is not a stop (a main window with no
        // session up): to the first there is.
        None => *stops.first()?,
    };
    (next != from).then_some(next)
}

/// Which windows are to be drawn again because a session printed
/// something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Draws {
    pub main: bool,
    pub pop: bool,
}

/// What a session's output has drawn again. `hidden`: its preview is
/// scrolled out of the stack and it is not at full size in the main
/// window. `popped`: it is in a window of its own, which shows all it
/// prints as it prints it, wherever its preview is; the preview, which
/// keeps the picture it had, is no reason to draw the main window.
pub fn output_draws(changed: bool, hidden: bool, popped: bool) -> Draws {
    Draws {
        main: changed && !hidden && !popped,
        pop: changed && popped,
    }
}

/// How often a session's picture is brought up to date.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    /// As it changes: it is being read.
    Full,
    /// No more often than a preview is worth.
    Preview,
}

/// The pace for a session at full size in the main window (`up`), in a
/// window of its own (`popped`), or neither.
pub fn pace(up: bool, popped: bool) -> Pace {
    if up || popped {
        Pace::Full
    } else {
        Pace::Preview
    }
}

/// Whether the app is in front, as far as telling the user of waiting
/// sessions goes: some window of it has the keyboard.
pub fn in_front(main: bool, pops: impl IntoIterator<Item = bool>) -> bool {
    main || pops.into_iter().any(|focused| focused)
}

/// How long after a session came back from a window of its own an update
/// still waits: as long as after something was typed.
const BACK_LATELY: Duration = Duration::from_secs(30);

/// Whether an update waits rather than restart the app by itself: while
/// any session is in a window of its own (where it is is not remembered,
/// and it would come back in the main window), and for a while after the
/// last one came back (`back`: how long ago). Closing a window is
/// something the user did a moment ago, not a sign that nobody is there.
pub fn holds_update(open: usize, back: Option<Duration>) -> bool {
    open > 0 || back.is_some_and(|ago| ago < BACK_LATELY)
}

/// Whether the jump to the next waiting session passes a session by: it
/// is at full size already where it can be seen. One in a window of its
/// own that cannot be seen (minimized, covered, on another desktop) is
/// jumped to like any other, and its window brought forward.
pub fn in_view(in_main_window: bool, pop_visible: Option<bool>) -> bool {
    in_main_window || pop_visible == Some(true)
}

/// What closing one of the app's windows does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closing {
    /// The main window: the app quits.
    Quit,
    /// A session's own: the session goes back to the main window.
    Back(SessionId),
}

pub fn closing(win: Win) -> Closing {
    match win {
        Win::Main => Closing::Quit,
        Win::Pop(session) => Closing::Back(session),
    }
}

/// The earliest of the times the app's windows want to be drawn again
/// by: when the app is next to wake by itself.
pub fn next_wake(deadlines: impl IntoIterator<Item = Option<Instant>>) -> Option<Instant> {
    deadlines.into_iter().flatten().min()
}

/// Whether a window that asked to be drawn again by `deadline` is to be,
/// now that the app has woken for the time `reached`.
pub fn wake_due(deadline: Option<Instant>, reached: Instant) -> bool {
    deadline.is_some_and(|at| at <= reached)
}

/// The app's windows, each with what it is for and what is kept for it,
/// by the name the system knows it by. Events come with that name; what
/// the workspace asks for comes with what the window is for.
pub struct Windows<K, T> {
    list: Vec<(K, Win, T)>,
}

impl<K: PartialEq + Copy, T> Default for Windows<K, T> {
    fn default() -> Self {
        Self { list: Vec::new() }
    }
}

impl<K: PartialEq + Copy, T> Windows<K, T> {
    /// Keep a window. One already kept for the same thing is replaced,
    /// and given back.
    pub fn insert(&mut self, key: K, win: Win, kept: T) -> Option<T> {
        let old = self.remove(win);
        self.list.push((key, win, kept));
        old
    }

    /// What the window the system calls `key` is for. None for one that
    /// is not kept: an event for a window that has closed is nobody's.
    pub fn of(&self, key: K) -> Option<Win> {
        self.list
            .iter()
            .find(|(k, ..)| *k == key)
            .map(|(_, win, _)| *win)
    }

    pub fn get(&self, win: Win) -> Option<&T> {
        self.list
            .iter()
            .find(|(_, w, _)| *w == win)
            .map(|(.., kept)| kept)
    }

    pub fn get_mut(&mut self, win: Win) -> Option<&mut T> {
        self.list
            .iter_mut()
            .find(|(_, w, _)| *w == win)
            .map(|(.., kept)| kept)
    }

    pub fn remove(&mut self, win: Win) -> Option<T> {
        let at = self.list.iter().position(|(_, w, _)| *w == win)?;
        Some(self.list.remove(at).2)
    }

    pub fn iter(&self) -> impl Iterator<Item = (Win, &T)> {
        self.list.iter().map(|(_, win, kept)| (*win, kept))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (Win, &mut T)> {
        self.list.iter_mut().map(|(_, win, kept)| (*win, kept))
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::stage::{GREEN, ORANGE};

    fn cell() -> CellMetrics {
        CellMetrics {
            width: 16,
            height: 30,
            baseline: 23.0,
            underline_y: 26.0,
            strike_y: 15.0,
            stroke: 2.0,
        }
    }

    fn press(key: Key, mods: Mods) -> KeyInput {
        KeyInput {
            key,
            mods,
            action: KeyAction::Press,
            text: None,
            unshifted: None,
            consumed_mods: Mods::empty(),
        }
    }

    const LETTERS: [Key; 26] = [
        Key::A,
        Key::B,
        Key::C,
        Key::D,
        Key::E,
        Key::F,
        Key::G,
        Key::H,
        Key::I,
        Key::J,
        Key::K,
        Key::L,
        Key::M,
        Key::N,
        Key::O,
        Key::P,
        Key::Q,
        Key::R,
        Key::S,
        Key::T,
        Key::U,
        Key::V,
        Key::W,
        Key::X,
        Key::Y,
        Key::Z,
    ];

    #[test]
    fn a_session_is_never_on_screen_in_two_places() {
        // Whatever the stack, whoever is in the main window's seats and
        // whoever is already out, the session that leaves for a window of
        // its own is in neither seat afterwards, and nobody who is out
        // has been put in one.
        let stack: Vec<SessionId> = (1..=5).collect();
        for leaving in 1..=5u64 {
            for active in 0..=5u64 {
                for second in 0..=5u64 {
                    for out in 0..32u32 {
                        let popped = |id: SessionId| out & (1 << (id - 1)) != 0;
                        let seat = |id: u64| (id > 0).then_some(id);
                        let seats = Seats {
                            active: seat(active),
                            second: seat(second).filter(|_| second != active),
                            focus_right: false,
                        };
                        // (What is out is in no seat to begin with.)
                        if popped(leaving) || (1..=5).any(|id| popped(id) && seats.holds(id)) {
                            continue;
                        }
                        let after = vacate(seats, &stack, leaving, |id| !popped(id));
                        assert!(!after.holds(leaving), "{seats:?} -> {after:?}");
                        assert!(
                            !(1..=5).any(|id| popped(id) && after.holds(id)),
                            "{seats:?} -> {after:?}"
                        );
                        assert!(after.active != after.second || after.active.is_none());
                        // And a seat is left empty only when nobody is
                        // free to take it.
                        if seats.active == Some(leaving) && after.active.is_none() {
                            assert!(
                                (1..=5).all(|id| id == leaving || popped(id)),
                                "{seats:?} -> {after:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn popping_out_the_session_that_is_showing_shows_the_one_below_it_first() {
        let stack = [1, 2, 3, 4];
        let seats = Seats {
            active: Some(2),
            second: None,
            focus_right: false,
        };
        // The one below it in the stack, as when a session is closed.
        assert_eq!(vacate(seats, &stack, 2, |_| true).active, Some(3));
        // Not one that is out itself: the next that is not, or failing
        // any below, the one above.
        assert_eq!(vacate(seats, &stack, 2, |id| id != 3).active, Some(4));
        assert_eq!(vacate(seats, &stack, 2, |id| id < 2).active, Some(1));
        // With two columns the other one is left as it is.
        let two = Seats {
            second: Some(3),
            ..seats
        };
        let after = vacate(two, &stack, 2, |_| true);
        assert_eq!((after.active, after.second), (Some(4), Some(3)));
        // The one beside the focused window leaves its column empty, for
        // whoever fills it, and the focused one stays.
        let after = vacate(two, &stack, 3, |_| true);
        assert_eq!((after.active, after.second), (Some(2), None));
        // With nobody else free, the other column carries on alone.
        let after = vacate(two, &[2, 3], 2, |_| true);
        assert_eq!((after.active, after.second), (Some(3), None));
        assert!(after.focus_right);
        // And the last session there is leaves the main window showing
        // none.
        let after = vacate(seats, &[2], 2, |_| true);
        assert_eq!((after.active, after.second), (None, None));
    }

    #[test]
    fn cmd_w_in_a_pop_out_ends_nothing() {
        // It closes the window and brings the session back. So does the
        // key that popped it out. Neither is ever passed on to the main
        // window, where Cmd+W ends the session with the keyboard.
        let cmd = Mods::SUPER;
        assert_eq!(key_route(&press(Key::W, cmd)), KeyRoute::Back);
        assert_eq!(key_route(&press(Key::W, cmd | Mods::SHIFT)), KeyRoute::Back);
        assert_eq!(key_route(&press(Key::O, cmd | Mods::SHIFT)), KeyRoute::Back);
        // Held down, it does not go on to close whatever comes next.
        let held = KeyInput {
            action: KeyAction::Repeat,
            ..press(Key::W, cmd)
        };
        assert_eq!(key_route(&held), KeyRoute::Nothing);
        let up = KeyInput {
            action: KeyAction::Release,
            ..press(Key::W, cmd)
        };
        assert_eq!(key_route(&up), KeyRoute::Nothing);
    }

    #[test]
    fn keys_typed_in_a_pop_out_reach_only_its_session() {
        // Without Cmd every key is the session's, whatever else is held.
        for key in LETTERS.into_iter().chain([
            Key::Enter,
            Key::Escape,
            Key::Tab,
            Key::Backspace,
            Key::Digit1,
            Key::ArrowUp,
        ]) {
            for mods in [
                Mods::empty(),
                Mods::SHIFT,
                Mods::CTRL,
                Mods::ALT,
                Mods::CTRL | Mods::SHIFT,
            ] {
                for action in [KeyAction::Press, KeyAction::Repeat, KeyAction::Release] {
                    let input = KeyInput {
                        action,
                        ..press(key, mods)
                    };
                    assert_eq!(key_route(&input), KeyRoute::Session, "{key:?} {mods:?}");
                }
            }
        }
        // With Cmd, what is about this session stays here; only what is
        // about the stack or the app goes to the main window, and nothing
        // is typed into any session by it.
        let cmd = |key| key_route(&press(key, Mods::SUPER));
        assert_eq!(cmd(Key::C), KeyRoute::Copy);
        assert_eq!(cmd(Key::V), KeyRoute::Paste);
        assert_eq!(cmd(Key::P), KeyRoute::Prompts);
        assert_eq!(cmd(Key::Enter), KeyRoute::Accept);
        assert_eq!(cmd(Key::O), KeyRoute::Around);
        assert_eq!(cmd(Key::Q), KeyRoute::Quit);
        for key in [Key::N, Key::M, Key::R, Key::Comma, Key::D] {
            assert_eq!(cmd(key), KeyRoute::Main, "{key:?}");
        }
        assert_eq!(cmd(Key::T), KeyRoute::Beside { shell: true });
        assert_eq!(cmd(Key::J), KeyRoute::Jump);
        assert_eq!(cmd(Key::Digit1), KeyRoute::Show(0));
        assert_eq!(cmd(Key::Digit3), KeyRoute::Show(2));
        assert_eq!(cmd(Key::Digit9), KeyRoute::Show(8));
        // Find is not in a session's own window yet, and a session's
        // options are changed from the main one: those keys do nothing
        // here, rather than act on whichever session the main window has.
        for key in [Key::F, Key::G, Key::E, Key::I] {
            assert_eq!(cmd(key), KeyRoute::Nothing, "{key:?}");
        }
        // No shortcut with Cmd is ever typing.
        for key in LETTERS {
            assert_ne!(cmd(key), KeyRoute::Session, "{key:?}");
        }
    }

    #[test]
    fn a_popped_session_is_redrawn_at_full_rate_and_when_scrolled_out_of_the_stack() {
        // Its output draws its own window, wherever its preview is.
        for hidden in [false, true] {
            let draws = output_draws(true, hidden, true);
            assert!(draws.pop);
            // Its preview keeps the picture it had: the main window is
            // not drawn for it.
            assert!(!draws.main);
        }
        // And as it prints, not at the rate of a preview.
        assert_eq!(pace(false, true), Pace::Full);
        assert_eq!(pace(true, false), Pace::Full);
        assert_eq!(pace(false, false), Pace::Preview);
        // Nothing printed, nothing drawn.
        assert_eq!(
            output_draws(false, false, true),
            Draws {
                main: false,
                pop: false
            }
        );
    }

    #[test]
    fn the_update_does_not_restart_with_a_pop_out_open() {
        assert!(!holds_update(0, None));
        assert!(holds_update(1, None));
        assert!(holds_update(3, None));
        // Nor the moment the last one is closed: the user is right there.
        assert!(holds_update(0, Some(Duration::ZERO)));
        assert!(holds_update(0, Some(Duration::from_secs(29))));
        assert!(!holds_update(0, Some(Duration::from_secs(30))));
    }

    #[test]
    fn with_no_pop_out_every_rule_decides_as_the_main_window_always_did() {
        // With nothing popped out, every choice made for the main window
        // comes out as it did before there were windows to pop out into.
        // A session's output draws the main window unless it is out of
        // sight there.
        for changed in [false, true] {
            for hidden in [false, true] {
                let draws = output_draws(changed, hidden, false);
                assert_eq!(draws.main, changed && !hidden);
                assert!(!draws.pop);
            }
        }
        // Only a window at full size is drawn as it changes.
        assert_eq!(pace(true, false), Pace::Full);
        assert_eq!(pace(false, false), Pace::Preview);
        // The app is in front when the main window has the keyboard, and
        // an update waits for nothing more than it did.
        assert!(in_front(true, []));
        assert!(!in_front(false, []));
        assert!(!holds_update(0, None));
        // The jump to the next waiting session passes by what is at full
        // size, and nothing else.
        assert!(in_view(true, None));
        assert!(!in_view(false, None));
        // Focus goes between the two columns and nowhere else; with one
        // column it stays where it is.
        assert_eq!(around(2, &[], Stop::Column(0)), Some(Stop::Column(1)));
        assert_eq!(around(2, &[], Stop::Column(1)), Some(Stop::Column(0)));
        assert_eq!(around(1, &[], Stop::Column(0)), None);
    }

    #[test]
    fn closing_a_pop_out_brings_its_session_back_and_closing_the_main_window_quits() {
        assert_eq!(closing(Win::Pop(7)), Closing::Back(7));
        assert_eq!(closing(Win::Main), Closing::Quit);
    }

    #[test]
    fn focus_goes_round_everything_on_screen() {
        // One column and two windows of their own.
        let pops = [5, 9];
        assert_eq!(around(1, &pops, Stop::Column(0)), Some(Stop::Pop(5)));
        assert_eq!(around(1, &pops, Stop::Pop(5)), Some(Stop::Pop(9)));
        assert_eq!(around(1, &pops, Stop::Pop(9)), Some(Stop::Column(0)));
        // Two columns: left, right, then out, and back to the left.
        assert_eq!(around(2, &pops, Stop::Column(0)), Some(Stop::Column(1)));
        assert_eq!(around(2, &pops, Stop::Column(1)), Some(Stop::Pop(5)));
        assert_eq!(around(2, &pops, Stop::Pop(9)), Some(Stop::Column(0)));
        // A main window with no session up is no stop: from the one
        // window there is, there is nowhere to go.
        assert_eq!(around(0, &[5], Stop::Pop(5)), None);
        assert_eq!(around(0, &pops, Stop::Pop(9)), Some(Stop::Pop(5)));
        // And from that empty main window, to the first there is.
        assert_eq!(around(0, &pops, Stop::Column(0)), Some(Stop::Pop(5)));
        assert_eq!(around(0, &[], Stop::Column(0)), None);
    }

    #[test]
    fn the_app_is_in_front_while_any_of_its_windows_has_the_keyboard() {
        assert!(in_front(false, [false, true]));
        assert!(in_front(true, [false]));
        assert!(!in_front(false, [false, false]));
    }

    #[test]
    fn the_jump_to_a_waiting_session_passes_by_a_pop_out_only_while_it_can_be_seen() {
        assert!(in_view(false, Some(true)));
        assert!(!in_view(false, Some(false)));
    }

    #[test]
    fn the_bar_has_the_colour_of_the_glow_and_draws_back_with_it() {
        let working = Glow {
            color: ORANGE,
            edge: ORANGE,
            intensity: 0.75,
            progress: 1.0,
            animated: false,
        };
        let shown = bar(working, false);
        assert_eq!(shown.color, ORANGE);
        assert_eq!(shown.edge, None);
        assert_eq!(shown.progress, 1.0);
        // Work going on moves nothing: no frame is drawn for it.
        assert!(!shown.counting);

        // Waiting: green, steady where a preview pulses, and as much of
        // it left as of the preview's edge.
        let waiting = Glow {
            color: GREEN,
            edge: GREEN,
            intensity: 0.71,
            progress: 0.4,
            animated: true,
        };
        let shown = bar(waiting, false);
        assert_eq!(shown.color, GREEN);
        assert_eq!(shown.level, BAR_STEADY);
        assert_eq!(shown.progress, 0.4);
        assert!(shown.counting);
        // The pulse does not reach the bar: at another moment of it the
        // bar is the same.
        let later = Glow {
            intensity: 0.97,
            ..waiting
        };
        assert_eq!(bar(later, false), shown);

        // Its own turn over while subagents work on: the green, with a
        // line in the colour of work under it.
        let on_agents = Glow {
            edge: ORANGE,
            intensity: 0.5,
            animated: false,
            ..waiting
        };
        let shown = bar(on_agents, false);
        assert_eq!((shown.color, shown.edge), (GREEN, Some(ORANGE)));
        assert!(shown.counting);

        // A connection that is down: faint. And nothing to say: no bar.
        assert_eq!(bar(waiting, true).level, BAR_OFFLINE);
        let dark = bar(Glow::NONE, false);
        assert_eq!(dark.level, 0.0);
        assert!(!dark.counting);
    }

    #[test]
    fn a_tall_narrow_window_is_nearly_all_terminal() {
        // 820 by 1180 points on a display of scale 2, with a title bar.
        let viewport = (1640, 2360);
        let place = Place::new(viewport, 2.0, 56.0, 184.0, cell());
        let (left, top) = place.origin();
        // The terminal is inside the window, under the title bar's row
        // and the bar, on whole pixels.
        assert!(top >= 56.0 && left >= 0.0);
        assert_eq!((left.fract(), top.fract()), (0.0, 0.0));
        assert!(left + place.tile.0 <= viewport.0 as f32);
        assert!(top + place.tile.1 <= viewport.1 as f32);
        // It has all the columns the width holds, less a little at the
        // sides, and all the rows but for the strips above and below.
        assert!(place.grid.cols >= 98, "{:?}", place.grid);
        assert!(place.grid.rows >= 73, "{:?}", place.grid);
        // The bar is at the very top, and the title's line is under it,
        // clear of the window's own buttons, inside the title bar's row.
        assert_eq!(place.bar_h, 8.0);
        assert!(place.title_y > place.bar_h && place.title_y < 56.0);
        assert_eq!(place.title_left, 184.0);
        // Under the terminal there is room for the tag.
        let under = viewport.1 as f32 - (top + place.tile.1);
        assert!(under >= place.label_h + place.label_gap, "{under}");
    }

    #[test]
    fn a_window_with_no_title_bar_keeps_a_row_for_the_title() {
        let place = Place::new((1000, 800), 1.0, 0.0, 92.0, cell());
        let (left, top) = place.origin();
        assert!(top >= place.bar_h + place.label_h);
        assert!(place.title_y > place.bar_h && place.title_y < top);
        // With no buttons to keep clear of, the title starts over the
        // terminal's edge.
        assert!(place.title_left < 92.0 && place.title_left >= left);
    }

    #[test]
    fn a_window_too_small_for_anything_still_has_a_terminal() {
        for viewport in [(1, 1), (40, 30), (300, 60)] {
            let place = Place::new(viewport, 2.0, 56.0, 184.0, cell());
            assert!(place.grid.cols >= 2 && place.grid.rows >= 1);
            assert!(place.title_right >= place.title_left);
        }
    }

    #[test]
    fn an_event_goes_to_the_window_it_names_and_to_no_other() {
        let mut windows: Windows<u32, &str> = Windows::default();
        assert!(windows.is_empty());
        windows.insert(10, Win::Main, "main");
        windows.insert(11, Win::Pop(3), "storefront");
        windows.insert(12, Win::Pop(4), "billing-api");
        assert_eq!(windows.of(10), Some(Win::Main));
        assert_eq!(windows.of(11), Some(Win::Pop(3)));
        assert_eq!(windows.of(12), Some(Win::Pop(4)));
        // One the app does not keep: nobody's.
        assert_eq!(windows.of(13), None);
        // A window that has closed takes no more events, and the others
        // are as they were.
        assert_eq!(windows.remove(Win::Pop(3)), Some("storefront"));
        assert_eq!(windows.of(11), None);
        assert_eq!(windows.get(Win::Pop(3)), None);
        assert_eq!(windows.get(Win::Pop(4)), Some(&"billing-api"));
        assert_eq!(windows.of(10), Some(Win::Main));
        // A session popped out again has its new window, and only that.
        assert_eq!(
            windows.insert(14, Win::Pop(4), "again"),
            Some("billing-api")
        );
        assert_eq!(windows.of(12), None);
        assert_eq!(windows.of(14), Some(Win::Pop(4)));
        assert_eq!(windows.iter().count(), 2);
    }

    #[test]
    fn the_app_wakes_for_the_window_that_is_due_first_and_draws_only_what_is_due() {
        let now = Instant::now();
        let (soon, later) = (
            now + Duration::from_millis(50),
            now + Duration::from_secs(1),
        );
        assert_eq!(next_wake([Some(later), None, Some(soon)]), Some(soon));
        assert_eq!(next_wake([None, None]), None);
        // Woken for the first, the one that asked for later is left.
        assert!(wake_due(Some(soon), soon));
        assert!(!wake_due(Some(later), soon));
        assert!(!wake_due(None, soon));
    }

    #[test]
    fn a_key_that_leads_to_a_session_raises_only_the_window_that_session_is_in() {
        let (a, b) = (1, 2);
        // Pressed in a's window for b, which is in a window of its own:
        // that window, and never the main one on the way.
        assert_eq!(raised_for(Win::Pop(a), Some(b), true), Some(Win::Pop(b)));
        // For one in the main window: the main window.
        assert_eq!(raised_for(Win::Pop(a), Some(b), false), Some(Win::Main));
        // For the session of the window it was pressed in: nothing moves.
        assert_eq!(raised_for(Win::Pop(a), Some(a), true), None);
        // For no session at all (no such place in the stack, nobody
        // waiting): nothing moves either.
        assert_eq!(raised_for(Win::Pop(a), None, false), None);
        // From the main window, one of its own sessions raises nothing.
        assert_eq!(raised_for(Win::Main, Some(b), false), None);
        assert_eq!(raised_for(Win::Main, Some(b), true), Some(Win::Pop(b)));
    }

    #[test]
    fn a_shortcut_that_moved_the_keyboard_does_nothing_more_until_its_key_comes_up() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut held = Held::default();
        // Nothing has moved the keyboard: every key is somebody's.
        assert!(!held.drops(Key::W, false, at(0)));
        // Cmd+W closed a session's own window. Still down, it repeats in
        // the main window, where the first repeat looks like a press and
        // would end the session: it is dropped, and so are those after.
        held.moved(Key::W, Some(Win::Main), at(0));
        for ms in [400, 480, 560, 1500, 2900] {
            assert!(held.drops(Key::W, false, at(ms)), "{ms}");
        }
        // Other keys are not its business.
        assert!(!held.drops(Key::A, false, at(2950)));
        // It comes up: that is nobody's news, and the next press is new.
        assert!(held.drops(Key::W, true, at(2960)));
        assert!(!held.drops(Key::W, false, at(2990)));
    }

    #[test]
    fn a_held_shortcut_is_over_three_seconds_after_it_was_pressed_however_it_repeats() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut held = Held::default();
        held.moved(Key::W, Some(Win::Main), at(0));
        // Repeating all the while does not keep it going.
        for ms in (100..3000).step_by(100) {
            assert!(held.drops(Key::W, false, at(ms)), "{ms}");
        }
        assert!(!held.drops(Key::W, false, at(3000)));
        assert!(!held.drops(Key::W, false, at(3100)));
        // Nor is anything left of it for a press long after.
        let mut held = Held::default();
        held.moved(Key::O, None, at(0));
        assert!(!held.drops(Key::O, false, at(3000)));
    }

    #[test]
    fn cmd_coming_up_ends_a_held_shortcut_only_on_the_word_of_the_window_with_the_keyboard() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        // Cmd+Shift+O in the main window popped session 4 out, and its
        // window has the keyboard. The main window, losing it, is told
        // that every modifier is up: that is not Cmd coming up.
        let mut held = Held::default();
        held.moved(Key::O, Some(Win::Pop(4)), at(0));
        held.cmd(Win::Main, false);
        assert!(held.drops(Key::O, false, at(100)));
        // Nor is it on the word of some third window.
        held.cmd(Win::Pop(9), false);
        assert!(held.drops(Key::O, false, at(150)));
        // Cmd is still down where the keyboard is: nothing ends.
        held.cmd(Win::Pop(4), true);
        assert!(held.drops(Key::O, false, at(200)));
        // It comes up there: the shortcut is over.
        held.cmd(Win::Pop(4), false);
        assert!(!held.drops(Key::O, false, at(300)));
        // The other way: Cmd+W in session 4's window brought it back, the
        // window is gone and the main one has the keyboard.
        let mut held = Held::default();
        held.moved(Key::W, Some(Win::Main), at(0));
        held.cmd(Win::Pop(4), false);
        assert!(held.drops(Key::W, false, at(100)));
        held.cmd(Win::Main, false);
        assert!(!held.drops(Key::W, false, at(200)));
        // Where the keyboard went is not known: any window's word will do.
        let mut held = Held::default();
        held.moved(Key::W, None, at(0));
        held.cmd(Win::Pop(2), false);
        assert!(!held.drops(Key::W, false, at(100)));
    }

    #[test]
    fn cmd_w_twice_from_a_pop_out_brings_the_session_back_and_ends_nothing() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        // With no session just brought back, Cmd+W is the main window's.
        let mut back = Back::default();
        assert!(!back.drops(true, false, at(0)));
        // The first press brought the session back. The second, in the
        // main window by then, is the same intent: dropped. A third too.
        back.came(at(0));
        assert!(back.drops(true, false, at(300)));
        assert!(back.drops(true, false, at(700)));
        // Cmd going down or up between them says nothing.
        back.came(at(0));
        assert!(!back.drops(false, true, at(200)));
        assert!(back.drops(true, false, at(300)));
        // A deliberate Cmd+W later closes what it always closed.
        back.came(at(0));
        assert!(!back.drops(true, false, at(1500)));
        assert!(!back.drops(true, false, at(1600)));
        // And so does one after anything else was pressed: that key is
        // let through, and the Cmd+W after it is a new thought.
        back.came(at(0));
        assert!(!back.drops(false, false, at(200)));
        assert!(!back.drops(true, false, at(400)));
    }

    #[test]
    fn enter_after_cmd_w_does_not_dismiss_a_failed_session_that_just_came_back() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        // Cmd+W again, whatever came back.
        assert!(undoes_coming_back(Key::W, true, false));
        assert!(undoes_coming_back(Key::W, true, true));
        assert!(!undoes_coming_back(Key::W, false, true));
        // Enter and Escape only when what came back has ended: into a
        // session that runs they are typing like any other.
        for key in [Key::Enter, Key::NumpadEnter, Key::Escape] {
            assert!(undoes_coming_back(key, false, true), "{key:?}");
            assert!(!undoes_coming_back(key, false, false), "{key:?}");
        }
        assert!(!undoes_coming_back(Key::A, false, true));
        // Such a key is dropped for the same moment as Cmd+W is, and under
        // the same conditions.
        let mut back = Back::default();
        back.came(at(0));
        let enter = undoes_coming_back(Key::Enter, false, true);
        assert!(back.drops(enter, false, at(400)));
        assert!(!back.drops(enter, false, at(1500)));
        back.came(at(0));
        assert!(!back.drops(undoes_coming_back(Key::A, false, true), false, at(200)));
        assert!(!back.drops(enter, false, at(400)));
    }

    #[test]
    fn a_session_brought_back_takes_the_keyboard_only_if_its_window_had_it() {
        // Its window had the keyboard (Cmd+W, or the red button of the
        // window in front): it is shown in the main window, which comes
        // forward.
        assert_eq!(
            comes_back(true, true),
            Return {
                shown: true,
                raise: true
            }
        );
        // The red button of a window that had not, while the user types
        // in another window or another app: nothing comes forward, and
        // the main window goes on showing what it showed.
        assert_eq!(
            comes_back(false, true),
            Return {
                shown: false,
                raise: false
            }
        );
        // Unless it showed nothing, every session being out: then the one
        // that comes back is shown, still without taking the keyboard.
        assert_eq!(
            comes_back(false, false),
            Return {
                shown: true,
                raise: false
            }
        );
    }

    #[test]
    fn a_new_session_asked_for_in_a_pop_out_starts_beside_that_windows_session() {
        let cmd = Mods::SUPER;
        // Cmd+T and Cmd+Shift+N are about the session they are pressed
        // in: its folder, its machine.
        assert_eq!(
            key_route(&press(Key::T, cmd)),
            KeyRoute::Beside { shell: true }
        );
        assert_eq!(
            key_route(&press(Key::N, cmd | Mods::SHIFT)),
            KeyRoute::Beside { shell: false }
        );
        // Cmd+N opens the panel that asks where, which is the main
        // window's.
        assert_eq!(key_route(&press(Key::N, cmd)), KeyRoute::Main);
    }

    #[test]
    fn a_pop_out_opens_by_the_main_windows_corner_on_the_main_windows_display() {
        let size = FIRST_SIZE;
        // A display to the right of the first one, with the main window
        // on it: the new window is on that display, a step in from the
        // main window's corner.
        let second = ((1512.0, 0.0), (2560.0, 1440.0));
        let (x, y) = first_place((1700.0, 120.0), second, size, 0);
        assert_eq!((x, y), (1748.0, 168.0));
        // Each further one a step on, so that none hides another whole.
        let (x2, y2) = first_place((1700.0, 120.0), second, size, 1);
        assert!(x2 > x && y2 > y);
        // A main window in the display's far corner, or reaching off it:
        // the new window is still wholly on the display.
        for main in [(3900.0, 1300.0), (4500.0, 2000.0), (-400.0, -300.0)] {
            for nth in 0..8 {
                let (x, y) = first_place(main, second, size, nth);
                assert!(x >= 1512.0 && x + size.0 <= 1512.0 + 2560.0, "{main:?}");
                assert!(y >= 0.0 && y + size.1 <= 1440.0, "{main:?}");
            }
        }
        // A display to the left of the first has places below zero.
        let left = ((-1920.0, 0.0), (1920.0, 1080.0));
        let (x, y) = first_place((-1900.0, 40.0), left, size, 0);
        assert_eq!((x, y), (-1852.0, 88.0));
        // On a display smaller than the window, it starts at the corner.
        let small = ((0.0, 0.0), (600.0, 500.0));
        assert_eq!(first_place((100.0, 100.0), small, size, 0), (0.0, 0.0));
    }

    #[test]
    fn a_frozen_preview_is_cropped_to_its_frame_and_never_stretched() {
        // The same proportions: all of it.
        assert_eq!(crop((1200.0, 800.0), (300.0, 200.0)), (1.0, 1.0));
        // The frame is narrower than the picture (two windows came on in
        // the main window): its left part, at full height.
        let (across, down) = crop((1200.0, 800.0), (150.0, 200.0));
        assert_eq!(down, 1.0);
        assert!((across - 0.5).abs() < 1e-6);
        // What is shown has the frame's proportions: nothing is squeezed.
        assert!((1200.0 * across / (800.0 * down) - 150.0 / 200.0).abs() < 1e-4);
        // The frame is wider: its top part, at full width.
        let (across, down) = crop((600.0, 800.0), (300.0, 200.0));
        assert_eq!(across, 1.0);
        assert!((600.0 * across / (800.0 * down) - 300.0 / 200.0).abs() < 1e-4);
        // Nothing to go by: the picture as it is.
        assert_eq!(crop((0.0, 800.0), (300.0, 200.0)), (1.0, 1.0));
    }

    #[test]
    fn typing_is_held_back_in_every_window_after_the_session_it_was_for_has_gone() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let pause = Duration::from_millis(400);
        let mut quiet: Quiet = Some((at(400), at(1500)));
        // Keys that follow at once are dropped, and put the end off.
        assert!(quiet_drops(&mut quiet, at(100), true, pause));
        assert!(quiet_drops(&mut quiet, at(450), true, pause));
        // One coming up is dropped too, without putting anything off.
        assert!(quiet_drops(&mut quiet, at(800), false, pause));
        // A pause in the typing ends it.
        assert!(!quiet_drops(&mut quiet, at(900), true, pause));
        assert_eq!(quiet, None);
        // Typing that never pauses is let through in the end.
        let mut quiet: Quiet = Some((at(400), at(1500)));
        for ms in (100..1500).step_by(100) {
            assert!(quiet_drops(&mut quiet, at(ms), true, pause), "{ms}");
        }
        assert!(!quiet_drops(&mut quiet, at(1500), true, pause));
        // With none there is nothing to drop.
        assert!(!quiet_drops(&mut None, at(0), true, pause));
    }

    #[test]
    fn a_waiting_session_whose_own_window_can_be_seen_does_not_pulse_in_the_stack() {
        // At full size in the main window: steady, as it always was.
        assert!(glow_steady(true, None));
        // In the stack, in no window of its own: it pulses.
        assert!(!glow_steady(false, None));
        // In a window of its own that can be seen: steady, as the bar
        // there is. (Pulsing, it had the main window drawn at full rate
        // for as long as the session waited.)
        assert!(glow_steady(false, Some(true)));
        // That window hidden: nobody is looking at it, and it calls.
        assert!(!glow_steady(false, Some(false)));
    }

    #[test]
    fn the_button_that_pops_a_session_out_is_clear_of_the_tags_and_is_pressed_only_when_shown() {
        // The close button sits on the window's top-right corner, and the
        // tags are in the row over the window's top edge, ending beside
        // it. Under the close button, the other is wholly below that
        // edge, whatever the display.
        for scale in [1.0_f32, 2.0, 3.0] {
            let r = 11.0 * scale;
            for corner in [(650.0_f32, 60.0_f32), (1290.0, 56.0), (2422.0, 112.0)] {
                let (x, y) = button_center(corner, r, scale);
                assert_eq!(x, corner.0);
                // Its top is under the close button's bottom, which is
                // under the window's top edge: no point of it is in the
                // row of tags.
                assert!(y - r > corner.1 + r, "{scale} {corner:?}");
                // A press on the end of the last tag (left of the close
                // button, in the row over the edge) is not on it.
                for tag in [
                    (corner.0 - 2.0 * r, corner.1 - 4.0 * scale),
                    (corner.0 - r - 1.0, corner.1 - 1.0),
                    (corner.0 - 3.0 * r, corner.1 - r),
                ] {
                    assert!(!button_takes(true, tag, (x, y), r), "{scale} {tag:?}");
                }
                // Shown, it takes a press on it; not shown, none.
                assert!(button_takes(true, (x + r * 0.5, y - r * 0.5), (x, y), r));
                assert!(!button_takes(false, (x, y), (x, y), r));
                assert!(!button_takes(true, (x + r + 1.0, y), (x, y), r));
            }
        }
    }

    #[test]
    fn the_title_line_gives_way_effort_first_then_model_the_count_the_title_and_the_percentage_last()
     {
        // A name and title of 40 cells; an API chip and a percentage with
        // their gaps, 14; " 2 waiting ", 11; "Opus 5.5 · high" and
        // "Opus 5.5".
        let (left, fixed, count) = (40, 14, 11);
        let details = [15, 8];
        let at = |line: usize| title_line(line, left, fixed, count, &details);
        // Room for it all.
        assert_eq!(
            at(90),
            TitleLine {
                count: true,
                detail: Some(0),
                cut: None
            }
        );
        // The effort goes first, then the model.
        assert_eq!(at(82).detail, Some(1));
        assert!(at(82).count);
        assert_eq!(at(75).detail, None);
        assert!(at(75).count && at(75).cut.is_none());
        // Then the count; and the model does not come back in its room.
        assert_eq!(
            at(64),
            TitleLine {
                count: false,
                detail: None,
                cut: None
            }
        );
        // Then the title is cut, to what is left beside the percentage.
        assert_eq!(at(50).cut, Some(36));
        assert_eq!(at(26).cut, Some(12));
        // And when not even a few words of it fit beside the percentage,
        // that goes: the title has all the room.
        assert_eq!(at(25).cut, None);
        // Narrowing never brings anything back.
        let mut last = at(120);
        for line in (10..120).rev() {
            let now = at(line);
            assert!(!now.count || last.count, "{line}");
            assert!(
                now.detail.is_none() || last.detail.is_some_and(|was| was <= now.detail.unwrap()),
                "{line}"
            );
            last = now;
        }
        // The count is never a bare number: in words, or not there.
        assert_eq!(waiting_words(1), " 1 waiting ");
        assert_eq!(waiting_words(12), " 12 waiting ");
        assert_eq!(waiting_words(0), "");
        // Nobody waiting: model and effort as the room allows, the title
        // whole first.
        assert_eq!(title_line(70, left, fixed, 0, &details).detail, Some(1));
        assert_eq!(title_line(60, left, fixed, 0, &details).detail, None);
        // A short title is never cut for the sake of it.
        assert_eq!(title_line(30, 8, fixed, 0, &details).cut, None);
    }
}
