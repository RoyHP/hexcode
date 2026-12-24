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
    session::{Grid, Key, KeyAction, KeyInput, Mods, SessionId, is_modifier},
    stage::{Glow, LABEL_SCALE},
};

/// One of the app's windows: the main one, the one a session was popped
/// out into, or Adjutant's (see `adjutant`), which shows no session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Win {
    Main,
    Pop(SessionId),
    Adjutant,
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
    /// Adjutant's window is wanted: `quiet`, with the keyboard left where it is, as
    /// the app opens it again where it was open before. And it is no longer.
    OpenAdjutant {
        quiet: bool,
    },
    CloseAdjutant,
}

/// A window as it first opens, in points, and the least it can be made.
pub const FIRST_SIZE: (f64, f64) = (720.0, 860.0);
pub const LEAST_SIZE: (f64, f64) = (380.0, 260.0);
/// The same of Adjutant's.
pub const ADJUTANT_FIRST: (f64, f64) = (1500.0, 940.0);
pub const ADJUTANT_LEAST: (f64, f64) = (460.0, 360.0);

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
    /// The find bar opens in this window, over this session.
    Find,
    /// What was last looked for is looked for here, and the nearest match
    /// gone to: the next older one, or the next newer.
    FindAgain {
        older: bool,
    },
    /// What is selected in this session is looked for in it.
    FindSelection,
    /// This session's options open in this window.
    Options,
    /// Typing is let through to a session billed per token.
    Accept,
    /// Focus goes on to the next thing on screen.
    Around,
    /// The main window comes forward, with the changes of this session's
    /// project open in it.
    Changes,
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
        Key::N | Key::M | Key::R | Key::Comma | Key::D | Key::U => KeyRoute::Main,
        Key::B => KeyRoute::Changes,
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
        // Find and the session's options are about this one session, as
        // they are about the focused one in the main window.
        Key::F => KeyRoute::Find,
        Key::G => KeyRoute::FindAgain { older: !shift },
        Key::E => KeyRoute::FindSelection,
        Key::I => KeyRoute::Options,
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

/// The size of a button on a preview at its largest, and the least it is
/// ever drawn at (smaller, it is not a thing to hit, and is left out):
/// radii, in points.
pub const BUTTON_RADIUS: f32 = 11.0;
pub const BUTTON_LEAST: f32 = 7.0;

/// What is kept between a preview's two buttons, and between them and
/// the preview's edges, in points.
pub const BUTTON_GAP: f32 = 3.0;

/// The buttons on a session's preview in the stack, while the pointer is
/// over it: the one that closes the session, in the preview's top-right
/// corner, and the one that takes the session out into a window of its
/// own (or brings it back). Middles are measured from the preview's
/// top-left corner, in pixels; one that is not shown is None.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreviewButtons {
    pub radius: f32,
    pub close: Option<(f32, f32)>,
    pub pop: Option<(f32, f32)>,
}

impl PreviewButtons {
    /// The square each button takes (left, top, width, height): the
    /// close button's, then the other's.
    pub fn rects(&self) -> [Option<(f32, f32, f32, f32)>; 2] {
        let r = self.radius;
        [self.close, self.pop].map(|at| at.map(|(x, y)| (x - r, y - r, 2.0 * r, 2.0 * r)))
    }

    /// The rectangle that holds every button shown, if any is.
    pub fn bounds(&self) -> Option<(f32, f32, f32, f32)> {
        let mut all = self.rects().into_iter().flatten();
        let first = all.next()?;
        Some(all.fold(first, |(x, y, w, h), (bx, by, bw, bh)| {
            let (right, bottom) = ((x + w).max(bx + bw), (y + h).max(by + bh));
            let (left, top) = (x.min(bx), y.min(by));
            (left, top, right - left, bottom - top)
        }))
    }

    /// Whether the second button is beside the first and not under it.
    pub fn beside(&self) -> bool {
        matches!((self.close, self.pop), (Some(close), Some(pop)) if close.1 == pop.1)
    }
}

/// Where a preview's buttons are and how big, for a preview of `size`
/// pixels on a display of the given scale.
///
/// They are a preview's own, and must leave it one: a click on a preview
/// shows its session and a drag moves it, and neither can be done on a
/// preview that is mostly buttons. So the buttons and the edge they keep
/// from the preview's own (`BUTTON_GAP`) never reach past the middle of
/// the preview, across or down, and their squares together never cover
/// more than a third of it. Within that they are as large as they can be,
/// up to `BUTTON_RADIUS`: one under the other while that is the larger
/// way (it is on any preview a hundred points high), else side by side,
/// the close button outermost. On a preview too small for two of the
/// least size there is only the close button.
///
/// That one is let past the middle where it must be. A session has to be
/// closable with the mouse from any preview that can hold the button at
/// all; and it asks twice, so a press on it that was meant for the
/// preview costs nothing. On a preview too small for it by the rule above
/// it is there all the same, at the least size and its gap from the top
/// and the right edge, wherever that is inside the preview: one of
/// seventeen points or more each way. What is left of the preview, under
/// it, still shows the session. On a preview smaller than that there is
/// none: the keys remain. (Two buttons are clear of whatever is put in a
/// preview's lower half at every size; the close button alone is on any
/// preview thirty-four points high.)
pub fn preview_buttons(size: (f32, f32), scale: f32) -> PreviewButtons {
    let (w, h) = size;
    let gap = BUTTON_GAP * scale;
    let most = (BUTTON_RADIUS * scale).round();
    let least = BUTTON_LEAST * scale;
    // (A quarter of a pixel's leave, so that a preview drawn a hair
    // under a round size is laid out as one of that size.)
    let fit = |limits: [f32; 3]| {
        let limit = limits.into_iter().fold(most, f32::min);
        (limit + 0.25).floor().max(0.0)
    };
    let third = |squares: f32| (w * h / (12.0 * squares)).max(0.0).sqrt();
    let under = fit([
        (h / 2.0 - 2.0 * gap) / 4.0,
        (w / 2.0 - gap) / 2.0,
        third(2.0),
    ]);
    let beside = fit([
        (h / 2.0 - gap) / 2.0,
        (w / 2.0 - 2.0 * gap) / 4.0,
        third(2.0),
    ]);
    let alone = fit([(h / 2.0 - gap) / 2.0, (w / 2.0 - gap) / 2.0, third(1.0)]);
    let corner = |r: f32| (w - gap - r, gap + r);
    if under >= least && under >= beside {
        let (x, y) = corner(under);
        PreviewButtons {
            radius: under,
            close: Some((x, y)),
            pop: Some((x, y + 2.0 * under + gap)),
        }
    } else if beside >= least {
        let (x, y) = corner(beside);
        PreviewButtons {
            radius: beside,
            close: Some((x, y)),
            pop: Some((x - 2.0 * beside - gap, y)),
        }
    } else if alone >= least {
        PreviewButtons {
            radius: alone,
            close: Some(corner(alone)),
            pop: None,
        }
    } else if w.min(h) + 0.25 >= gap + 2.0 * least {
        PreviewButtons {
            radius: least,
            close: Some(corner(least)),
            pop: None,
        }
    } else {
        PreviewButtons {
            radius: 0.0,
            close: None,
            pop: None,
        }
    }
}

/// How long a close button waits for its second press, from its first.
pub const ARMED_FOR: Duration = Duration::from_secs(3);

/// How long after a close button ends its session a press arms no close
/// button, counted again from each press or release over the stack that
/// comes in that time: a flurry of clicks goes on after the second, and
/// the stack slides another session's button under the pointer, which
/// the third would arm and the fourth close. Nor does one arm while the
/// stack is still moving. So a flurry ends one session however long it
/// goes on, wherever its clicks land.
pub const SETTLES: Duration = Duration::from_millis(400);

/// How far a close button may be from where it was armed and still be
/// the same button to the eye, in pixels.
const ARMED_SLACK: f32 = 1.5;

/// What came of a press on a close button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed {
    /// It waits for a second press now, and says so.
    Armed,
    /// The second press: the session ends.
    Ends,
    /// Too soon after one ended a session, or while the stack moves:
    /// nothing comes of it.
    Settling,
}

/// The close button that has been pressed once and waits for a second
/// press before it ends its session: whose it is, when it was pressed (a
/// press is counted from when the button is let go on it, which is when
/// it does anything), and where it was. Ending a
/// session cannot be taken
/// back, and a preview's close button is small and beside another, so
/// one press only arms it; it shows that it is armed, and anything that
/// is not a second press on it puts it back as it was. There is never
/// more than one, and never one that cannot be seen. (Only a preview has
/// one: a session at full size is closed from its preview, or by the
/// key.) And when it last ended a session, or heard a press after one
/// (see `SETTLES`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Armed(Option<Waiting>, Option<Instant>);

#[derive(Clone, Copy, Debug)]
struct Waiting {
    session: SessionId,
    first: Instant,
    at: (f32, f32),
}

impl Armed {
    /// A press on a session's close button, which is at `at`: `now` is
    /// when the mouse button was let go on it, however long it was held.
    /// (Counted from when it went down, a press held a while would arm
    /// the button for what was left of its time only, or for none.) The
    /// first arms it (and so disarms any other); the next on the same
    /// button ends its session, however soon it comes: a quick double
    /// click closes. The button waits `ARMED_FOR` from the first press
    /// and no longer; a press after that finds it put back, and arms it
    /// afresh. A press that would arm one while the stack is not `still`,
    /// or within `SETTLES` of a session ended (see `heard`), does nothing
    /// but put off when one can.
    pub fn press(
        &mut self,
        session: SessionId,
        now: Instant,
        at: (f32, f32),
        still: bool,
    ) -> Pressed {
        match self.0 {
            Some(waiting) if waiting.session == session && now < waiting.first + ARMED_FOR => {
                self.0 = None;
                self.1 = Some(now);
                Pressed::Ends
            }
            _ if !still || self.settling(now) => {
                self.1 = Some(now);
                Pressed::Settling
            }
            _ => {
                self.0 = Some(Waiting {
                    session,
                    first: now,
                    at,
                });
                Pressed::Armed
            }
        }
    }

    /// Whether it is too soon after a session ended for a press to arm a
    /// close button.
    fn settling(&self, now: Instant) -> bool {
        self.1.is_some_and(|ended| now < ended + SETTLES)
    }

    /// A press or a release over the stack, wherever it lands there (on
    /// a preview sliding up, between two): while it is too soon after a
    /// session ended, it is too soon again from now.
    pub fn heard(&mut self, now: Instant) {
        if self.settling(now) {
            self.1 = Some(now);
        }
    }

    /// The session whose close button is armed.
    pub fn which(&self) -> Option<SessionId> {
        self.0.map(|waiting| waiting.session)
    }

    /// When it stops waiting, if nothing else disarms it first: the
    /// window is to be drawn again then.
    pub fn until(&self) -> Option<Instant> {
        self.0.map(|waiting| waiting.first + ARMED_FOR)
    }

    /// Put it back as it was: a key was pressed or something typed, the
    /// window lost the keyboard, the pointer left. Returns whether one
    /// was armed.
    pub fn disarm(&mut self) -> bool {
        self.0.take().is_some()
    }

    /// A mouse button went down: `on` the close button of this session,
    /// if it is on one. Anywhere but on the armed one disarms it. Returns
    /// whether it did.
    pub fn pressed_on(&mut self, on: Option<SessionId>) -> bool {
        if self.which().is_some() && self.which() != on {
            return self.disarm();
        }
        false
    }

    /// The window is being drawn: `shown` is the session whose close
    /// button is in the picture, if there is one, and where that is. The
    /// armed one stays armed only while it is that button, where it was,
    /// and has not waited too long: so it is never armed out of sight
    /// (the pointer left its preview, a panel covers it), nor after the
    /// stack moved under the pointer and put another session's button
    /// there. Returns whether it was disarmed.
    pub fn tend(&mut self, now: Instant, shown: Option<(SessionId, (f32, f32))>) -> bool {
        let Some(waiting) = self.0 else {
            return false;
        };
        let there = shown.is_some_and(|(session, here)| {
            session == waiting.session
                && (here.0 - waiting.at.0).abs() <= ARMED_SLACK
                && (here.1 - waiting.at.1).abs() <= ARMED_SLACK
        });
        if there && now < waiting.first + ARMED_FOR {
            return false;
        }
        self.0 = None;
        true
    }
}

/// What an armed close button says beside itself, in `cols` cells of
/// room there on its preview: the question, with less around it in a
/// narrow preview, or only its mark, or nothing (the button alone, lit).
pub fn armed_words(cols: usize) -> &'static str {
    match cols {
        n if n >= 8 => " close? ",
        n if n >= 6 => "close?",
        n if n >= 3 => " ? ",
        _ => "",
    }
}

/// The left edge of an armed close button's words on a preview too
/// narrow to hold them: `width` of them, over the middle of the preview
/// (which is from `preview.0` to `preview.1`) and so out past its sides,
/// but never out of the stack's column, which is `column` likewise.
pub fn note_left(preview: (f32, f32), column: (f32, f32), width: f32) -> f32 {
    let middle = (preview.0 + preview.1 - width) / 2.0;
    middle.min(column.1 - width).max(column.0)
}

/// Whether a click on the preview of a session that is out in a window
/// of its own does nothing yet. Such a click shows the session, which is
/// to bring its window forward; but while that window has the keyboard
/// the main one hears nothing of the pointer, so the buttons on the
/// preview (one of which brings the session back) cannot be seen or
/// pressed, and a click meant to get at them would only send the
/// keyboard straight back. So a click that arrives with the pointer,
/// the preview not yet `seen` under it in a picture, is taken for the
/// main window alone, which has the keyboard by it: the buttons show,
/// and the next click is one on what is seen.
pub fn click_waits(out: bool, seen: bool) -> bool {
    out && !seen
}

/// Whether the button takes a press at `point`: only if it was `drawn`
/// in the picture now on screen. It appears when the pointer comes over
/// its preview; but a click arrives as a move and a press with no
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

/// What a session's output has drawn again. `retitled`: what its label
/// in the stack shows of its terminal's title changed.
/// `hidden`: its preview is scrolled out of the stack and it is not at
/// full size in the main window. `popped`: it is in a window of its own,
/// which shows all it prints as it prints it, wherever its preview is;
/// the preview, which keeps the picture it had, is no reason to draw the
/// main window. Its label is: that is in the main window wherever the
/// session is.
pub fn output_draws(changed: bool, retitled: bool, hidden: bool, popped: bool) -> Draws {
    Draws {
        main: !hidden && ((changed && !popped) || retitled),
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
    /// Adjutant's: only the window goes.
    Adjutant,
}

pub fn closing(win: Win) -> Closing {
    match win {
        Win::Main => Closing::Quit,
        Win::Pop(session) => Closing::Back(session),
        Win::Adjutant => Closing::Adjutant,
    }
}

/// The earliest of the times the app's windows want to be drawn again
/// by: when the app is next to wake by itself.
pub fn next_wake(deadlines: impl IntoIterator<Item = Option<Instant>>) -> Option<Instant> {
    deadlines.into_iter().flatten().min()
}

/// How long a window waits to try its frame again after the frame
/// found no surface to draw on, the first time in a row; and the most it
/// waits, however many times in a row that comes.
pub const RETRY_FIRST: Duration = Duration::from_millis(250);
pub const RETRY_MOST: Duration = Duration::from_secs(4);

/// How long a window waits to try its frame again, the frame having
/// found no surface to draw on. `last`: how long it waited before this
/// try, which found none either; none when the frame before got one.
/// Each wait in a row is twice the last, up to `RETRY_MOST`: what keeps a
/// surface from being had may last, and the app is not woken four times
/// a second all that while. (A frame that came of the window being due
/// has had its deadline cleared on waking, and with none set again
/// nothing would draw the window until something else happened.)
pub fn retry_frame(last: Option<Duration>) -> Duration {
    last.map_or(RETRY_FIRST, |last| (last * 2).min(RETRY_MOST))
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

/// What has the keyboard in a session's own window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Front {
    /// The prompt picker, open over everything.
    Picker,
    /// The session's options, likewise.
    Options,
    /// The find bar: what is typed is looked for.
    Find,
    Session,
}

/// Which of what is open in a session's own window takes what is typed
/// there. A panel lies over the find bar, as in the main window, and the
/// bar takes typing back when the panel closes; under both is the
/// session, which hears nothing while either is open.
pub fn front(picker: bool, options: bool, find: bool) -> Front {
    if picker {
        Front::Picker
    } else if options {
        Front::Options
    } else if find {
        Front::Find
    } else {
        Front::Session
    }
}

/// What comes of a key pressed while the find bar is open in a session's
/// own window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindKey {
    /// Not the bar's: it does what it does with no bar open.
    Pass,
    /// The bar's, and nothing comes of it: the session never hears it.
    Nothing,
    /// To the next older match, or the next newer one.
    Step {
        older: bool,
    },
    /// What the bar says is selected, to be typed over.
    Select,
    /// What is selected in the terminal is looked for.
    Selection,
    Close,
    Backspace,
    /// What the bar says is taken away, all of it.
    Clear,
    /// The clipboard is pasted into the bar.
    Paste,
    /// What the key types is added to what is looked for.
    Type,
}

/// What a key does while the find bar is open in a session's own window:
/// the same as in the main window, key for key. The bar has the keyboard,
/// so nothing typed reaches the session; a shortcut that is not the bar's
/// own passes, and does what it always does. `went_down_here` says the
/// key went down while the bar was open (one held since before is not
/// typing in it), `option_as_alt` that Option makes a command for the
/// program of a key and not a letter to look for.
pub fn find_key(input: &KeyInput, went_down_here: bool, option_as_alt: bool) -> FindKey {
    // A key let go here went down before the bar was open: whoever heard
    // it go down hears it come up.
    if input.action == KeyAction::Release {
        return FindKey::Pass;
    }
    let pressed = input.action == KeyAction::Press;
    let shift = input.mods.contains(Mods::SHIFT);
    if input.mods.contains(Mods::SUPER) {
        return match input.key {
            Key::G => FindKey::Step { older: !shift },
            Key::F | Key::A if pressed => FindKey::Select,
            Key::E if pressed => FindKey::Selection,
            // The bar is what is closed, not the window it is in.
            Key::W if pressed => FindKey::Close,
            Key::Backspace => FindKey::Clear,
            Key::V if pressed => FindKey::Paste,
            Key::F | Key::A | Key::E | Key::W | Key::V => FindKey::Nothing,
            _ => FindKey::Pass,
        };
    }
    if is_modifier(input.key) || !(pressed || went_down_here) {
        return FindKey::Nothing;
    }
    let ctrl = input.mods.contains(Mods::CTRL);
    let alt = input.mods.contains(Mods::ALT) && option_as_alt;
    match input.key {
        Key::Escape if pressed => FindKey::Close,
        Key::Escape => FindKey::Nothing,
        Key::Enter | Key::NumpadEnter => FindKey::Step { older: !shift },
        Key::ArrowUp => FindKey::Step { older: true },
        Key::ArrowDown => FindKey::Step { older: false },
        Key::Backspace => FindKey::Backspace,
        Key::U if ctrl => FindKey::Clear,
        _ if !ctrl && !alt && input.text.is_some() => FindKey::Type,
        _ => FindKey::Nothing,
    }
}

/// How many cells across there is room for a find bar in a terminal
/// `tile_w` wide: all of it but the space the bar keeps from the
/// terminal's edges (`inset`, each side) and inside its own (`pad`).
/// There is no close button to stay clear of in a window of one session.
pub fn find_room(tile_w: f32, cell_w: u32, inset: f32, pad: f32) -> usize {
    let room = (tile_w - 2.0 * inset - 2.0 * pad) / cell_w.max(1) as f32;
    room.max(0.0) as usize
}

/// The top-left corner of a find bar of the given size: in the top right
/// of the terminal, whose own corner and size are given, and under
/// whatever is said across its top (`said` high: that a session is billed
/// per token, say). In a narrow window the bar is nearly as wide as the
/// terminal, and would hide all of that.
pub fn find_corner(
    origin: (f32, f32),
    tile: (f32, f32),
    size: (f32, f32),
    said: f32,
    inset: f32,
) -> (f32, f32) {
    (
        (origin.0 + tile.0 - inset - size.0).round(),
        (origin.1 + said + inset).round(),
    )
}

/// The part of the terminal a find bar lies over: so many rows at the
/// top, from such a column on. A match gone to is brought out from under
/// it. `first` is where the terminal's first cell is.
pub fn find_covers(
    corner: (f32, f32),
    size: (f32, f32),
    first: (f32, f32),
    cell: (u32, u32),
) -> (u16, u16) {
    let rows = ((corner.1 + size.1 - first.1) / cell.1.max(1) as f32).ceil();
    let from = ((corner.0 - first.0) / cell.0.max(1) as f32).floor();
    (rows.max(0.0) as u16, from.max(0.0) as u16)
}

/// What the tag for a session's options says under the terminal of the
/// session's own window, after the tag for the prompts, in `cols` cells
/// of room there: nothing for a session that has none to change (a shell,
/// one that has ended), and the key alone where the two tags with their
/// words would not fit side by side.
pub fn options_tag(cols: usize, offered: bool) -> &'static str {
    match cols {
        _ if !offered => "",
        n if n >= 30 => " options ⌘I ",
        n if n >= 20 => " ⌘I ",
        _ => "",
    }
}

/// What a panel keeps clear of the edges of a session's own window, in
/// points, each side.
const PANEL_MARGIN: f32 = 4.0;

/// The factor a session's options are drawn at in its own window, and
/// their top-left corner: at their own size wherever the window holds
/// them (which the window as it first opens does), and shrunk to fit
/// where it does not, as a panel is in a main window too small for it.
/// They are never laid out narrower: what they say is in columns.
pub fn options_fit(view: (f32, f32), size: (f32, f32), scale: f32) -> (f32, (f32, f32)) {
    let margin = 2.0 * PANEL_MARGIN * scale;
    let fit = ((view.0 - margin) / size.0.max(1.0))
        .min((view.1 - margin) / size.1.max(1.0))
        .clamp(0.05, 1.0);
    (
        fit,
        (
            ((view.0 - size.0 * fit) / 2.0).floor(),
            ((view.1 - size.1 * fit) / 2.0).floor(),
        ),
    )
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
        for key in [Key::N, Key::M, Key::R, Key::Comma, Key::D, Key::U] {
            assert_eq!(cmd(key), KeyRoute::Main, "{key:?}");
        }
        assert_eq!(cmd(Key::T), KeyRoute::Beside { shell: true });
        assert_eq!(cmd(Key::J), KeyRoute::Jump);
        assert_eq!(cmd(Key::Digit1), KeyRoute::Show(0));
        assert_eq!(cmd(Key::Digit3), KeyRoute::Show(2));
        assert_eq!(cmd(Key::Digit9), KeyRoute::Show(8));
        // Find and the session's options are this window's own, for the
        // session in it, and never the main window's.
        assert_eq!(cmd(Key::F), KeyRoute::Find);
        assert_eq!(cmd(Key::G), KeyRoute::FindAgain { older: true });
        assert_eq!(
            key_route(&press(Key::G, Mods::SUPER | Mods::SHIFT)),
            KeyRoute::FindAgain { older: false }
        );
        assert_eq!(cmd(Key::E), KeyRoute::FindSelection);
        assert_eq!(cmd(Key::I), KeyRoute::Options);
        // The changes are of this session's project, in the main window.
        assert_eq!(cmd(Key::B), KeyRoute::Changes);
        // A shortcut that means nothing anywhere means nothing here.
        for key in [Key::K, Key::L, Key::X, Key::Z] {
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
            let draws = output_draws(true, false, hidden, true);
            assert!(draws.pop);
            // Its preview keeps the picture it had: the main window is
            // not drawn for it.
            assert!(!draws.main);
            // A new title is: its label in the stack may show it, and the
            // label is in the main window, unless it is out of sight.
            let draws = output_draws(true, true, hidden, true);
            assert!(draws.pop);
            assert_eq!(draws.main, !hidden);
        }
        // And as it prints, not at the rate of a preview.
        assert_eq!(pace(false, true), Pace::Full);
        assert_eq!(pace(true, false), Pace::Full);
        assert_eq!(pace(false, false), Pace::Preview);
        // Nothing printed, nothing drawn.
        assert_eq!(
            output_draws(false, false, false, true),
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
                let draws = output_draws(changed, false, hidden, false);
                assert_eq!(draws.main, changed && !hidden);
                assert!(!draws.pop);
                // (A title comes with something printed: it changes
                // nothing here.)
                if changed {
                    assert_eq!(output_draws(true, true, hidden, false), draws);
                }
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
        assert_eq!(closing(Win::Adjutant), Closing::Adjutant);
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
    fn a_frame_that_found_no_surface_is_tried_again_later_each_time_in_a_row() {
        let ms = Duration::from_millis;
        // A quarter of a second the first time, twice as long each time
        // after, and never more than four seconds, however long it goes on.
        let mut last = None;
        let waits: Vec<Duration> = (0..7)
            .map(|_| {
                let wait = retry_frame(last);
                last = Some(wait);
                wait
            })
            .collect();
        assert_eq!(
            waits,
            [
                ms(250),
                ms(500),
                ms(1000),
                ms(2000),
                ms(4000),
                ms(4000),
                ms(4000)
            ]
        );
        // A frame that gets a surface starts it over (the window forgets
        // its last wait).
        assert_eq!(retry_frame(None), ms(250));
        // Never at once.
        assert!(retry_frame(None) > Duration::ZERO);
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
    fn a_previews_buttons_are_pressed_only_when_shown_and_a_press_on_one_is_not_on_the_other() {
        // Under the close button or beside it, at whatever size: a press
        // anywhere on one of the two is never on the other.
        for (size, scale) in [
            ((156.0_f32, 100.0_f32), 1.0_f32),
            ((312.0, 200.0), 2.0),
            ((120.0, 78.0), 1.0),
            ((71.0, 46.0), 1.0),
            ((142.0, 92.0), 2.0),
        ] {
            let b = preview_buttons(size, scale);
            let (r, close, other) = (b.radius, b.close.unwrap(), b.pop.unwrap());
            for (dx, dy) in [(0.0, 0.0), (r, 0.0), (-r, 0.0), (0.0, r), (0.0, -r)] {
                let on_close = (close.0 + dx, close.1 + dy);
                assert!(button_takes(true, on_close, close, r));
                assert!(!button_takes(true, on_close, other, r), "{size:?}");
                let on_other = (other.0 + dx, other.1 + dy);
                assert!(button_takes(true, on_other, other, r));
                assert!(!button_takes(true, on_other, close, r), "{size:?}");
            }
            // Shown, it takes a press on it; not shown, none: a click
            // that arrives with the pointer finds no button.
            assert!(button_takes(
                true,
                (other.0 + r * 0.5, other.1 - r * 0.5),
                other,
                r
            ));
            assert!(!button_takes(false, other, other, r));
            assert!(!button_takes(false, close, close, r));
            assert!(!button_takes(true, (other.0 + r + 1.0, other.1), other, r));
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

    fn typed(key: Key, mods: Mods, text: &str) -> KeyInput {
        KeyInput {
            text: Some(text.to_owned()),
            ..press(key, mods)
        }
    }

    #[test]
    fn what_is_typed_in_a_pop_out_goes_to_the_panel_then_the_find_bar_then_the_session() {
        assert_eq!(front(false, false, false), Front::Session);
        assert_eq!(front(false, false, true), Front::Find);
        // A panel lies over the bar, and the bar is still there under it.
        assert_eq!(front(false, true, true), Front::Options);
        assert_eq!(front(true, false, true), Front::Picker);
        assert_eq!(front(true, true, false), Front::Picker);
        assert_eq!(front(false, true, false), Front::Options);
    }

    #[test]
    fn nothing_typed_with_the_find_bar_open_in_a_pop_out_reaches_its_session() {
        // Every key by itself is the bar's, whatever it is.
        for key in LETTERS.into_iter().chain([
            Key::Enter,
            Key::Escape,
            Key::Tab,
            Key::Backspace,
            Key::Digit1,
            Key::ArrowUp,
            Key::ArrowDown,
        ]) {
            for mods in [Mods::empty(), Mods::SHIFT, Mods::CTRL, Mods::ALT] {
                for action in [KeyAction::Press, KeyAction::Repeat] {
                    for here in [true, false] {
                        let input = KeyInput {
                            action,
                            ..typed(key, mods, "x")
                        };
                        assert_ne!(find_key(&input, here, false), FindKey::Pass, "{key:?}");
                    }
                }
            }
        }
        // A letter is looked for; with Control it is not, nor with Option
        // where Option is Alt.
        assert_eq!(
            find_key(&typed(Key::A, Mods::empty(), "a"), true, false),
            FindKey::Type
        );
        assert_eq!(
            find_key(&typed(Key::A, Mods::SHIFT, "A"), true, false),
            FindKey::Type
        );
        assert_eq!(
            find_key(&typed(Key::A, Mods::CTRL, "a"), true, false),
            FindKey::Nothing
        );
        assert_eq!(
            find_key(&typed(Key::A, Mods::ALT, "å"), true, false),
            FindKey::Type
        );
        assert_eq!(
            find_key(&typed(Key::A, Mods::ALT, "å"), true, true),
            FindKey::Nothing
        );
        // A key with no text types nothing.
        assert_eq!(
            find_key(&press(Key::Tab, Mods::empty()), true, false),
            FindKey::Nothing
        );
        // A key held since before the bar was open is not typing in it,
        // and the session does not hear it either.
        let held = KeyInput {
            action: KeyAction::Repeat,
            ..typed(Key::A, Mods::empty(), "a")
        };
        assert_eq!(find_key(&held, false, false), FindKey::Nothing);
        assert_eq!(find_key(&held, true, false), FindKey::Type);
        // Let go, it is whoever heard it go down that hears it come up.
        let up = KeyInput {
            action: KeyAction::Release,
            ..press(Key::A, Mods::empty())
        };
        assert_eq!(find_key(&up, false, false), FindKey::Pass);
    }

    #[test]
    fn the_find_bars_own_keys_are_the_same_in_a_pop_out_as_in_the_main_window() {
        let plain = |key| find_key(&press(key, Mods::empty()), true, false);
        let cmd = |key| find_key(&press(key, Mods::SUPER), true, false);
        assert_eq!(plain(Key::Escape), FindKey::Close);
        assert_eq!(plain(Key::Enter), FindKey::Step { older: true });
        assert_eq!(
            find_key(&press(Key::Enter, Mods::SHIFT), true, false),
            FindKey::Step { older: false }
        );
        assert_eq!(plain(Key::ArrowUp), FindKey::Step { older: true });
        assert_eq!(plain(Key::ArrowDown), FindKey::Step { older: false });
        assert_eq!(plain(Key::Backspace), FindKey::Backspace);
        assert_eq!(
            find_key(&press(Key::U, Mods::CTRL), true, false),
            FindKey::Clear
        );
        assert_eq!(cmd(Key::G), FindKey::Step { older: true });
        assert_eq!(
            find_key(&press(Key::G, Mods::SUPER | Mods::SHIFT), true, false),
            FindKey::Step { older: false }
        );
        assert_eq!(cmd(Key::F), FindKey::Select);
        assert_eq!(cmd(Key::A), FindKey::Select);
        assert_eq!(cmd(Key::E), FindKey::Selection);
        assert_eq!(cmd(Key::Backspace), FindKey::Clear);
        assert_eq!(cmd(Key::V), FindKey::Paste);
        // Cmd+W closes the bar and not the window: the session stays out.
        assert_eq!(cmd(Key::W), FindKey::Close);
        // Escape held on after it closed the bar closes nothing more.
        let again = KeyInput {
            action: KeyAction::Repeat,
            ..press(Key::Escape, Mods::empty())
        };
        assert_eq!(find_key(&again, true, false), FindKey::Nothing);
        // Cmd+G held goes on from match to match; the others act once.
        let hold = |key| {
            find_key(
                &KeyInput {
                    action: KeyAction::Repeat,
                    ..press(key, Mods::SUPER)
                },
                true,
                false,
            )
        };
        assert_eq!(hold(Key::G), FindKey::Step { older: true });
        for key in [Key::F, Key::A, Key::E, Key::W, Key::V] {
            assert_eq!(hold(key), FindKey::Nothing, "{key:?}");
        }
        // Every other shortcut does what it does with no bar open: the
        // options, the picker, going back, the main window's own.
        for key in [
            Key::I,
            Key::P,
            Key::O,
            Key::Q,
            Key::C,
            Key::N,
            Key::T,
            Key::J,
            Key::Digit1,
        ] {
            assert_eq!(cmd(key), FindKey::Pass, "{key:?}");
        }
    }

    #[test]
    fn the_find_bar_sits_in_the_top_right_of_a_pop_outs_terminal_and_fits_a_narrow_one() {
        // A terminal 672 wide in cells of 8: all but the bar's own edges.
        assert_eq!(find_room(672.0, 8, 6.0, 5.0), 81);
        // The narrowest window there is still has room for some bar.
        assert_eq!(find_room(352.0, 8, 6.0, 5.0), 41);
        // And none at all is no room, not a wrapped number.
        assert_eq!(find_room(10.0, 8, 6.0, 5.0), 0);
        assert_eq!(find_room(672.0, 0, 6.0, 5.0), 650);
        // Its right edge keeps the inset from the terminal's, its top
        // from the terminal's top, whatever the size of either.
        let corner = find_corner((14.0, 36.0), (672.0, 850.0), (378.0, 25.0), 0.0, 6.0);
        assert_eq!(corner, (302.0, 42.0));
        assert_eq!(corner.0 + 378.0 + 6.0, 14.0 + 672.0);
        let narrow = find_corner((14.0, 36.0), (392.0, 550.0), (338.0, 25.0), 0.0, 6.0);
        assert!(narrow.0 >= 14.0 && narrow.0 + 338.0 <= 14.0 + 392.0);
        // Under a line said across the terminal's top, not over it.
        let under = find_corner((14.0, 36.0), (392.0, 550.0), (338.0, 25.0), 15.0, 6.0);
        assert_eq!(under, (narrow.0, narrow.1 + 15.0));
    }

    #[test]
    fn a_match_under_the_find_bar_in_a_pop_out_is_known_to_be_covered() {
        // The bar above: 25 high from 42, over cells of 8 by 15 that
        // start at (19, 41). It covers the first two rows from the
        // thirty-sixth column on.
        assert_eq!(
            find_covers((302.0, 42.0), (378.0, 25.0), (19.0, 41.0), (8, 15)),
            (2, 35)
        );
        // A bar as wide as the terminal covers its rows from the start.
        assert_eq!(
            find_covers((10.0, 42.0), (680.0, 25.0), (19.0, 41.0), (8, 15)),
            (2, 0)
        );
        // Cells of no size (no font yet) divide nothing by zero.
        assert_eq!(
            find_covers((302.0, 42.0), (378.0, 25.0), (19.0, 41.0), (0, 0)).1,
            283
        );
    }

    #[test]
    fn a_close_button_ends_its_session_on_the_second_press_and_not_the_first() {
        let t = Instant::now();
        let ms = Duration::from_millis;
        let at = (100.0, 50.0);
        let mut armed = Armed::default();
        assert_eq!(armed.which(), None);
        assert_eq!(armed.until(), None);
        // The first press arms it, and it waits three seconds.
        assert_eq!(armed.press(4, t, at, true), Pressed::Armed);
        assert_eq!(armed.which(), Some(4));
        assert_eq!(armed.until(), Some(t + ARMED_FOR));
        // The second ends the session, and nothing is armed after it.
        assert_eq!(armed.press(4, t + ms(900), at, true), Pressed::Ends);
        assert_eq!(armed.which(), None);
        // So a third press only arms again.
        assert_eq!(armed.press(4, t + ms(1500), at, true), Pressed::Armed);
        // A second press that is plainly meant, early and late.
        for after in [600, 2900] {
            let mut armed = Armed::default();
            assert_eq!(armed.press(4, t, at, true), Pressed::Armed);
            assert_eq!(
                armed.press(4, t + ms(after), at, true),
                Pressed::Ends,
                "{after}"
            );
        }
    }

    /// A stack of five previews, one under another, as the main window
    /// lays them out and moves them (with the stack's own springs), and the
    /// pointer resting on the first one's close button: `clicks`, so many
    /// milliseconds from the first, go to it as the window sends them on
    /// (a press or release anywhere over the stack is heard; one on a
    /// close button, but for the moment after a close when the stack is
    /// left alone, is a press on it). Returns how many sessions were
    /// closed, and after which click each was.
    fn clicked(clicks: &[u64]) -> Vec<usize> {
        use crate::stage::{Motion, Pose};
        const APART: f32 = 131.0;
        const GUARD: Duration = Duration::from_millis(400);
        let pose = |y: f32| Pose {
            x: 0.0,
            y,
            z: 0.0,
            scale: 1.0,
            dim: 0.0,
        };
        let pointer = 20.0;
        let mut stack: Vec<(SessionId, Motion)> = (1..=5)
            .map(|id| (id, Motion::at(pose((id - 1) as f32 * APART))))
            .collect();
        let start = Instant::now();
        let mut armed = Armed::default();
        let (mut closed, mut swapped) = (Vec::new(), None::<Instant>);
        let mut next = 0;
        let frame = 1.0 / 60.0;
        for tick in 0..600 {
            let now = start + Duration::from_secs_f32(tick as f32 * frame);
            for (_, motion) in &mut stack {
                motion.step(frame);
            }
            // What is under the pointer: a preview, and its close button
            // if the pointer is on that (it is near the preview's top).
            let under = stack.iter().find_map(|(id, motion)| {
                let top = motion.pose().y;
                let button = top + pointer;
                (top <= pointer && pointer <= top + 102.0).then_some((
                    *id,
                    (0.0, button),
                    (button - pointer).abs() <= 11.0,
                ))
            });
            armed.tend(now, under.map(|(id, at, _)| (id, at)));
            while next < clicks.len() && start + Duration::from_millis(clicks[next]) <= now {
                next += 1;
                // Pressed and let go: both are heard over the stack.
                armed.heard(now);
                armed.heard(now);
                if swapped.is_some_and(|at| now < at + GUARD) {
                    continue;
                }
                let Some((id, at, true)) = under else {
                    continue;
                };
                let still = stack.iter().all(|(_, motion)| motion.placed());
                if armed.press(id, now, at, still) == Pressed::Ends {
                    closed.push(next);
                    swapped = Some(now);
                    stack.retain(|(other, _)| *other != id);
                    for (place, (_, motion)) in stack.iter_mut().enumerate() {
                        motion.set_target(pose(place as f32 * APART));
                    }
                }
            }
        }
        closed
    }

    #[test]
    fn a_burst_of_clicks_on_a_close_button_ends_one_session_as_the_stack_moves_up() {
        // A double click, however quick, closes at its second click.
        for apart in [0, 80, 170] {
            assert_eq!(clicked(&[0, apart]), [2], "{apart}");
        }
        // A burst, the stack sliding the next preview up under it: one.
        for (count, apart) in [(6, 150), (6, 200), (6, 250), (10, 130), (10, 160)]
            .into_iter()
            .chain([(10, 190), (10, 220), (10, 250), (6, 70), (10, 100)])
        {
            let clicks: Vec<u64> = (0..count).map(|click| click * apart).collect();
            assert_eq!(clicked(&clicks), [2], "{count} clicks {apart} ms apart");
        }
        // And when the stack has come to rest and the clicks have stopped
        // a while, a double click closes the next one.
        assert_eq!(clicked(&[0, 100, 200, 300, 1300, 1400]), [2, 6]);
    }

    #[test]
    fn a_quick_double_click_on_a_close_button_ends_its_session() {
        let t = Instant::now();
        let ms = Duration::from_millis;
        let at = (0.0, 0.0);
        // However soon the second press comes, it closes.
        for apart in [0, 80, 170, 360, 499] {
            let mut armed = Armed::default();
            assert_eq!(armed.press(4, t, at, true), Pressed::Armed);
            assert_eq!(
                armed.press(4, t + ms(apart), at, true),
                Pressed::Ends,
                "{apart}"
            );
            assert_eq!(armed.which(), None);
        }
        // A flurry of clicks: the first two end the session, and those
        // that come on quickly after (on another session's button, which
        // the stack has moved under the pointer by then) do nothing, so
        // the flurry ends no second session.
        let mut armed = Armed::default();
        assert_eq!(armed.press(4, t, at, true), Pressed::Armed);
        assert_eq!(armed.press(4, t + ms(170), at, true), Pressed::Ends);
        for after in [340, 510, 680, 850, 1020, 1390] {
            assert_eq!(
                armed.press(5, t + ms(after), at, true),
                Pressed::Settling,
                "{after}"
            );
            assert_eq!(armed.which(), None);
        }
        // A while after the last, a press arms the next one as ever, and
        // a quick second press closes it.
        let calm = t + ms(1390) + SETTLES;
        assert_eq!(armed.press(5, calm, at, true), Pressed::Armed);
        assert_eq!(armed.which(), Some(5));
        assert_eq!(armed.press(5, calm + ms(150), at, true), Pressed::Ends);
        // The button still waits three seconds and no longer: a press
        // after that arms it afresh, and the one after that closes.
        let mut armed = Armed::default();
        armed.press(4, t, at, true);
        assert_eq!(armed.press(4, t + ms(3000), at, true), Pressed::Armed);
        assert_eq!(armed.until(), Some(t + ms(3000) + ARMED_FOR));
        assert_eq!(armed.press(4, t + ms(3150), at, true), Pressed::Ends);
    }

    #[test]
    fn an_armed_close_button_is_put_back_by_everything_but_a_second_press_on_it() {
        let t = Instant::now();
        let ms = Duration::from_millis;
        let at = (100.0, 50.0);
        let arm = || {
            let mut armed = Armed::default();
            armed.press(4, t, at, true);
            armed
        };
        // Time: after three seconds a press arms it afresh.
        let mut armed = arm();
        assert!(!armed.tend(t + ms(2999), Some((4, at))));
        assert!(armed.tend(t + ARMED_FOR, Some((4, at))));
        assert_eq!(armed.which(), None);
        let mut armed = arm();
        assert_eq!(armed.press(4, t + ms(3100), at, true), Pressed::Armed);
        assert_eq!(armed.until(), Some(t + ms(3100) + ARMED_FOR));
        // The pointer left its preview, or a panel opened over it: no
        // close button is in the picture.
        let mut armed = arm();
        assert!(armed.tend(t + ms(500), None));
        assert_eq!(armed.which(), None);
        // Another session's button is shown: the pointer went to it.
        let mut armed = arm();
        assert!(armed.tend(t + ms(500), Some((5, (100.0, 120.0)))));
        // The stack moved under the pointer: the same session's button,
        // somewhere else; or another session's, in the very place.
        let mut armed = arm();
        assert!(armed.tend(t + ms(500), Some((4, (100.0, 80.0)))));
        let mut armed = arm();
        assert!(armed.tend(t + ms(500), Some((5, at))));
        // A pixel's wobble in where it is drawn is not a move; nor is the
        // pointer moving off the button, on the same preview.
        let mut armed = arm();
        assert!(!armed.tend(t + ms(500), Some((4, (101.0, 49.0)))));
        assert_eq!(armed.which(), Some(4));
        // A key, something typed, the keyboard gone elsewhere, the
        // pointer out of the window.
        let mut armed = arm();
        assert!(armed.disarm());
        assert!(!armed.disarm());
        assert_eq!(armed.press(4, t + ms(900), at, true), Pressed::Armed);
        // A press of the mouse anywhere else, or on another button.
        let mut armed = arm();
        assert!(armed.pressed_on(None));
        assert_eq!(armed.which(), None);
        let mut armed = arm();
        assert!(armed.pressed_on(Some(5)));
        let mut armed = arm();
        assert!(!armed.pressed_on(Some(4)));
        assert_eq!(armed.which(), Some(4));
        // With nothing armed, none of these is anything.
        let mut none = Armed::default();
        assert!(!none.tend(t, None));
        assert!(!none.pressed_on(None));
        assert!(!none.disarm());
    }

    #[test]
    fn arming_one_close_button_disarms_any_other() {
        let t = Instant::now();
        let ms = Duration::from_millis;
        let mut armed = Armed::default();
        armed.press(4, t, (0.0, 0.0), true);
        // A press on another arms that one: it is not a second press.
        assert_eq!(
            armed.press(5, t + ms(600), (0.0, 70.0), true),
            Pressed::Armed
        );
        assert_eq!(armed.which(), Some(5));
        // And the first is as it was: a press on it is a first press.
        assert_eq!(
            armed.press(4, t + ms(1200), (0.0, 0.0), true),
            Pressed::Armed
        );
        assert_eq!(armed.which(), Some(4));
    }

    #[test]
    fn a_previews_buttons_are_full_size_where_there_is_room_and_one_under_the_other() {
        // A preview as the stack shows one in a wide window: the close
        // button in the corner, the other under it, as large as they get.
        for scale in [1.0_f32, 2.0] {
            let size = (156.0 * scale, 100.0 * scale);
            let b = preview_buttons(size, scale);
            assert_eq!(b.radius, 11.0 * scale);
            assert_eq!(b.close, Some((142.0 * scale, 14.0 * scale)));
            assert_eq!(b.pop, Some((142.0 * scale, 39.0 * scale)));
            assert!(!b.beside());
            assert_eq!(
                b.bounds(),
                Some((131.0 * scale, 3.0 * scale, 22.0 * scale, 47.0 * scale))
            );
        }
        // Lower than that, they are side by side, still full size: the
        // close button outermost.
        let b = preview_buttons((120.0, 78.0), 1.0);
        assert_eq!(b.radius, 11.0);
        assert_eq!(b.close, Some((106.0, 14.0)));
        assert_eq!(b.pop, Some((81.0, 14.0)));
        assert!(b.beside());
    }

    #[test]
    fn a_small_previews_buttons_shrink_and_then_go_rather_than_take_it_over() {
        // Two to a row in a full stack: both, smaller, side by side.
        let b = preview_buttons((71.0, 46.0), 1.0);
        assert_eq!(b.radius, 7.0);
        assert_eq!(b.close, Some((61.0, 10.0)));
        assert_eq!(b.pop, Some((44.0, 10.0)));
        // Smaller still: no room for two that can be hit, so only the
        // close button.
        let b = preview_buttons((52.0, 37.0), 1.0);
        assert_eq!((b.radius, b.pop), (8.0, None));
        assert_eq!(b.close, Some((41.0, 11.0)));
        assert_eq!(b.rects(), [Some((33.0, 3.0, 16.0, 16.0)), None]);
        // Too small for that by the rule that keeps buttons to a
        // preview's corner: the close button all the same, as small as
        // it gets, in the corner with its gap. In a window split in two
        // the previews of a full stack are like this, and each has to be
        // closable with the mouse.
        for size in [(40.0, 30.0), (24.0, 37.0), (26.0, 37.0), (18.0, 37.0)] {
            let b = preview_buttons(size, 1.0);
            assert_eq!((b.radius, b.pop), (7.0, None), "{size:?}");
            assert_eq!(b.close, Some((size.0 - 10.0, 10.0)), "{size:?}");
        }
        let b = preview_buttons((36.0, 74.0), 2.0);
        assert_eq!(b.rects(), [Some((2.0, 6.0, 28.0, 28.0)), None]);
        // It is there on any preview that holds it: seventeen points
        // each way. On a smaller one there is none; the keys remain.
        assert!(preview_buttons((17.0, 17.0), 1.0).close.is_some());
        for size in [(16.0, 37.0), (40.0, 16.0), (0.0, 0.0)] {
            let b = preview_buttons(size, 1.0);
            assert_eq!((b.close, b.pop, b.bounds()), (None, None, None));
        }
    }

    #[test]
    fn an_armed_close_buttons_words_overhang_a_narrow_preview_but_not_the_stack() {
        // Over the middle of the preview, out past both its sides.
        assert_eq!(note_left((48.0, 72.0), (34.0, 151.0), 46.0), 37.0);
        // Against the side of the column where that would leave it.
        assert_eq!(note_left((36.0, 60.0), (34.0, 151.0), 46.0), 34.0);
        assert_eq!(note_left((126.0, 150.0), (34.0, 151.0), 46.0), 105.0);
        // On a preview that holds them they are over its middle too.
        assert_eq!(note_left((40.0, 100.0), (34.0, 151.0), 46.0), 47.0);
    }

    #[test]
    fn a_press_held_on_a_close_button_counts_from_when_it_is_let_go() {
        let t = Instant::now();
        let ms = Duration::from_millis;
        let at = (0.0, 0.0);
        let shown = Some((4, at));
        // A click arms it. A second press goes down a second later and
        // is held for two and a half: the button is put back under it,
        // having waited its three seconds; and letting go then arms it
        // afresh, for all of three seconds and not for a sliver of them.
        let mut armed = Armed::default();
        assert_eq!(armed.press(4, t, at, true), Pressed::Armed);
        assert!(!armed.pressed_on(Some(4)));
        assert!(!armed.tend(t + ms(2999), shown));
        assert!(armed.tend(t + ms(3000), shown));
        assert_eq!(armed.press(4, t + ms(3500), at, true), Pressed::Armed);
        assert_eq!(armed.until(), Some(t + ms(3500) + ARMED_FOR));
        // (A click right after it closes, as any second press does.)
        let mut quick = armed;
        assert_eq!(quick.press(4, t + ms(3650), at, true), Pressed::Ends);
        assert!(!armed.tend(t + ms(6400), shown));
        assert!(armed.tend(t + ms(6500), shown));
        // A first press held for more than three seconds: armed when it
        // is let go, and still armed in the picture drawn then.
        let mut armed = Armed::default();
        assert!(!armed.tend(t + ms(3200), None));
        assert_eq!(armed.press(4, t + ms(3200), at, true), Pressed::Armed);
        assert!(!armed.tend(t + ms(3200), shown));
        assert!(!armed.tend(t + ms(6199), shown));
        assert_eq!(armed.until(), Some(t + ms(3200) + ARMED_FOR));
        // A first press held for two seconds, then a click 300 ms after
        // letting go: the button waits three seconds from the letting go,
        // so the click closes.
        let mut armed = Armed::default();
        assert_eq!(armed.press(4, t + ms(2000), at, true), Pressed::Armed);
        assert_eq!(armed.until(), Some(t + ms(2000) + ARMED_FOR));
        assert_eq!(armed.press(4, t + ms(2300), at, true), Pressed::Ends);
    }

    #[test]
    fn two_buttons_keep_to_a_previews_corner_and_the_close_button_alone_to_the_preview() {
        for scale in [1.0_f32, 2.0, 3.0] {
            let gap = BUTTON_GAP * scale;
            let least = BUTTON_LEAST * scale;
            // (A quarter of a pixel's leave on each button: see the rule.)
            let slack = 1.0;
            for w in (8..400).step_by(3).map(|w| w as f32 * scale) {
                for h in (8..260).step_by(3).map(|h| h as f32 * scale) {
                    let b = preview_buttons((w, h), scale);
                    // The least a preview is that holds the close button
                    // and its gap from the top and the right edge.
                    let holds = w.min(h) + 0.25 >= gap + 2.0 * least;
                    let Some((x, y, bw, bh)) = b.bounds() else {
                        // None at all only where not even that fits.
                        assert_eq!((b.close, b.pop), (None, None));
                        assert!(!holds, "{w}x{h}");
                        continue;
                    };
                    assert!(holds, "{w}x{h}");
                    assert!(b.radius >= least, "{w}x{h}");
                    assert!(b.radius <= BUTTON_RADIUS * scale, "{w}x{h}");
                    // In the top-right corner, the gap kept from the top
                    // and the right edge; and the close button is never
                    // the one left out.
                    assert_eq!((x + bw, y), (w - gap, gap), "{w}x{h}");
                    assert!(b.close.is_some(), "{w}x{h}");
                    let squares = b.rects().into_iter().flatten().count() as f32;
                    let covered = squares * (2.0 * b.radius).powi(2);
                    let quarter = x >= w / 2.0 - slack && y + bh <= h / 2.0 + slack;
                    let third = covered <= w * h / 3.0 + 4.0 * b.radius + 1.0;
                    if let (Some(close), Some(pop)) = (b.close, b.pop) {
                        // Two: in the preview's top-right quarter, their
                        // squares no more than a third of it, apart by
                        // the gap.
                        assert!(quarter && third, "{w}x{h}");
                        let apart = (close.0 - pop.0).abs().max((close.1 - pop.1).abs());
                        assert_eq!(apart, 2.0 * b.radius + gap, "{w}x{h}");
                    } else if !(quarter && third) {
                        // The close button alone, where it cannot keep
                        // to that: the least there is, wholly inside the
                        // preview, whatever share of it that is (at the
                        // very most 14 points square of 17, two thirds;
                        // of a preview 37 points high, a third).
                        assert_eq!(b.radius, least, "{w}x{h}");
                        assert!(x >= -0.25 && y + bh <= h + 0.25, "{w}x{h}");
                        assert!(covered <= w * h * 0.68 + slack, "{w}x{h}");
                        if h >= 37.0 * scale {
                            assert!(covered <= w * h / 3.0 + slack, "{w}x{h}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn an_armed_close_button_asks_in_words_where_there_is_room_for_them() {
        assert_eq!(armed_words(40), " close? ");
        assert_eq!(armed_words(8), " close? ");
        // A small preview: the word, with nothing round it.
        assert_eq!(armed_words(7), "close?");
        assert_eq!(armed_words(6), "close?");
        assert_eq!(armed_words(5), " ? ");
        assert_eq!(armed_words(3), " ? ");
        assert_eq!(armed_words(2), "");
        assert_eq!(armed_words(0), "");
        // Whatever it says fits in the room it was given.
        for cols in 0..40 {
            assert!(armed_words(cols).chars().count() <= cols, "{cols}");
        }
    }

    #[test]
    fn the_first_click_on_the_preview_of_a_session_that_is_out_only_brings_the_keyboard() {
        // It arrived with the pointer, the main window having heard
        // nothing of it while the session's own had the keyboard: the
        // session's window is not brought forward again.
        assert!(click_waits(true, false));
        // The preview seen under the pointer, buttons and all: a click
        // on it shows the session, as ever.
        assert!(!click_waits(true, true));
        // A session in the main window is shown by any click.
        assert!(!click_waits(false, false));
        assert!(!click_waits(false, true));
    }

    #[test]
    fn the_tag_for_a_sessions_options_is_there_only_for_a_session_that_has_some() {
        assert_eq!(options_tag(80, true), " options ⌘I ");
        assert_eq!(options_tag(30, true), " options ⌘I ");
        // Beside " prompts ⌘P " there is room for the key alone.
        assert_eq!(options_tag(29, true), " ⌘I ");
        assert_eq!(options_tag(20, true), " ⌘I ");
        assert_eq!(options_tag(19, true), "");
        // A shell has no options, however wide its window.
        for cols in [0, 19, 20, 30, 200] {
            assert_eq!(options_tag(cols, false), "");
        }
    }

    #[test]
    fn a_sessions_options_are_full_size_in_the_window_as_it_opens_and_shrink_in_a_narrow_one() {
        // 84 cells of 8 and the panel's own edges, in the window as it
        // first opens and in one a little narrower: nothing is shrunk.
        let size = (692.0, 420.0);
        let (fit, at) = options_fit((FIRST_SIZE.0 as f32, FIRST_SIZE.1 as f32), size, 1.0);
        assert_eq!(fit, 1.0);
        assert_eq!(at, (14.0, 220.0));
        assert_eq!(options_fit((700.0, 900.0), size, 1.0).0, 1.0);
        // In a narrow window it is shrunk until it is inside, and stays
        // in the middle.
        let (fit, at) = options_fit((420.0, 600.0), size, 1.0);
        assert!(fit < 1.0 && fit > 0.55, "{fit}");
        assert!(at.0 >= 4.0 && at.0 + size.0 * fit <= 416.5, "{at:?}");
        assert!(at.1 > 0.0 && at.1 + size.1 * fit < 600.0);
        // A low window shrinks it by its height.
        let (fit, _) = options_fit((720.0, 260.0), size, 1.0);
        assert!((fit - 252.0 / 420.0).abs() < 1e-6);
        // On a display of double scale the same holds in its pixels.
        assert_eq!(options_fit((1400.0, 1800.0), (1384.0, 840.0), 2.0).0, 1.0);
        // And a window of no size at all gives a factor that can be
        // drawn with.
        assert!(options_fit((0.0, 0.0), size, 1.0).0 > 0.0);
    }
}
