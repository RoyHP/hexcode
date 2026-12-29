//! One terminal session: a child process on a PTY plus the terminal state
//! that interprets its output.
//!
//! All libghostty types live here and are `!Send`, so a session stays on the
//! thread that created it. The renderer only sees the plain [`Frame`] data
//! produced by [`Session::take_frame`].

use std::{
    cell::{Cell as StdCell, RefCell},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Result, anyhow};
use libghostty_vt::{
    RenderState, Terminal, TerminalOptions, fmt, focus, key, mouse, paste,
    render::{CellIterator, CursorVisualStyle, Dirty, RowIterator},
    screen::{Cell as GridCell, CellContentTag, CellWide, GridRef, Screen, TrackedGridRef},
    selection::{
        self, Selection,
        gesture::{DragEvent, Geometry, Gesture, PressEvent, ReleaseEvent},
    },
    style::{RgbColor, StyleColor, Underline},
    terminal::{
        ClipboardLocation, ColorScheme, ConformanceLevel, DeviceAttributeFeature, DeviceAttributes,
        DeviceType, Mode, Point, PointCoordinate, PointSpace, PrimaryDeviceAttributes,
        ScrollViewport, SecondaryDeviceAttributes, SizeReportSize, TertiaryDeviceAttributes,
    },
};
use portable_pty::PtySize;

pub use libghostty_vt::key::{Action as KeyAction, Key, Mods};
pub use libghostty_vt::mouse::{Action as MouseAction, Button as MouseButton};

use crate::{
    billing::Leave,
    links::{self, Link, Span},
    pictures::sought::Sought,
    protocol::{self, Size},
    pty::{Pty, SpawnSpec, Waker},
    remote::{Chunk, LinkState, RemoteLink},
    search::{self, Match, Needle, ViewRow},
    theme::{self, Theme},
};

/// Where a session's program runs.
/// How long what the disk said of a path is gone by.
const FILE_SEEN_FOR: Duration = Duration::from_secs(1);
/// How many paths that is remembered of at once.
const FILE_SEEN_MOST: usize = 4;

/// A path looked for on disk: as it was written, when it was looked
/// for, and what was found, with whether that is a file.
type Seen = (String, Instant, Option<(PathBuf, bool)>);

enum Backend {
    /// On this machine, on a PTY we own.
    Local(Pty),
    /// On another machine, under the agent.
    Remote(RemoteLink),
}

impl Backend {
    fn try_read(&self) -> Option<Chunk> {
        match self {
            Self::Local(pty) => pty.try_read().map(|data| Chunk {
                data,
                replay: false,
            }),
            Self::Remote(link) => link.try_read(),
        }
    }

    fn write(&self, data: &[u8]) {
        match self {
            Self::Local(pty) => pty.write(data),
            Self::Remote(link) => link.write(data),
        }
    }

    /// Send the terminal's answer to a query the program made.
    fn answer(&self, data: &[u8]) {
        match self {
            Self::Local(pty) => pty.answer(data),
            Self::Remote(link) => link.write(data),
        }
    }

    fn resize(&self, grid: Grid) {
        match self {
            Self::Local(pty) => pty.resize(grid.pty_size()),
            Self::Remote(link) => link.resize(grid.wire_size()),
        }
    }

    fn is_eof(&self) -> bool {
        match self {
            Self::Local(pty) => pty.is_eof(),
            Self::Remote(link) => link.is_eof(),
        }
    }

    fn exit_code(&mut self) -> Option<u32> {
        match self {
            Self::Local(pty) => pty.exit_code(Duration::from_millis(100)),
            Self::Remote(link) => link.exit_code(),
        }
    }
}

/// How long an application may hold synchronized output before we draw
/// anyway, so a crashed program cannot freeze the display.
const SYNC_TIMEOUT: Duration = Duration::from_millis(1000);
/// Upper bound on output parsed per pump, to keep the UI responsive while a
/// child floods the terminal.
const PUMP_BUDGET: usize = 2 * 1024 * 1024;
/// A session that ends sooner than this probably failed to start.
const QUICK_EXIT: Duration = Duration::from_secs(3);
/// Scrollback budget per session. libghostty takes this in bytes, not lines.
const SCROLLBACK_BYTES: usize = 10 * 1024 * 1024;
/// While something is being looked for and the program prints, the count
/// of matches is brought up to date this often and no oftener: all the
/// text is read again each time. (The highlights are worked out with
/// every frame, from what is on screen.)
const SEARCH_SETTLE: Duration = Duration::from_millis(100);
/// How many rows of a wrapped line are read above what is on screen, to
/// find where the line starts, and below it, to find where a match ends.
const SEARCH_ROWS_ABOVE: usize = 256;
const SEARCH_ROWS_BELOW: usize = 64;

pub type SessionId = u64;

/// Terminal grid geometry in cells and physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    pub cols: u16,
    pub rows: u16,
    pub cell_w: u32,
    pub cell_h: u32,
    /// Blank border around the grid inside the terminal's texture.
    pub pad: u32,
    /// Pixels kept clear above the first row, besides the border: room
    /// for a line about the session, which must not lie over anything its
    /// program draws.
    pub top: u32,
}

impl Grid {
    /// The largest grid that fits a texture of the given pixel size.
    pub fn fit(width: u32, height: u32, cell_w: u32, cell_h: u32, pad: u32) -> Self {
        let cols = (width.saturating_sub(2 * pad) / cell_w.max(1)).clamp(2, 1000) as u16;
        let rows = (height.saturating_sub(2 * pad) / cell_h.max(1)).clamp(1, 1000) as u16;
        Self {
            cols,
            rows,
            cell_w,
            cell_h,
            pad,
            top: 0,
        }
    }

    /// The same grid with its first `rows` rows given up and kept clear:
    /// the terminal has that many fewer rows, and begins that much lower
    /// in a texture of the same size. (It keeps a row, whatever is asked.)
    pub fn with_clear_rows(self, rows: u16) -> Self {
        let rows = rows.min(self.rows.saturating_sub(1));
        Self {
            rows: self.rows - rows,
            top: self.top + u32::from(rows) * self.cell_h,
            ..self
        }
    }

    /// How large the terminal's texture is, in pixels.
    pub fn pixel_size(&self) -> (u32, u32) {
        (
            u32::from(self.cols) * self.cell_w + 2 * self.pad,
            u32::from(self.rows) * self.cell_h + 2 * self.pad + self.top,
        )
    }

    /// The column and row a point in the terminal's texture is in. Either
    /// may be outside the grid: the point is on the border, or on what is
    /// kept clear above the first row.
    pub fn cell_of(&self, x: f32, y: f32) -> (f32, f32) {
        (
            ((x - self.pad as f32) / self.cell_w as f32).floor(),
            ((y - (self.pad + self.top) as f32) / self.cell_h as f32).floor(),
        )
    }

    /// The size as sent to a remote session.
    pub fn wire_size(&self) -> Size {
        let size = self.pty_size();
        Size {
            cols: size.cols,
            rows: size.rows,
            pixel_width: size.pixel_width,
            pixel_height: size.pixel_height,
        }
    }

    fn pty_size(&self) -> PtySize {
        PtySize {
            rows: self.rows,
            cols: self.cols,
            pixel_width: (u32::from(self.cols) * self.cell_w).min(u32::from(u16::MAX)) as u16,
            pixel_height: (u32::from(self.rows) * self.cell_h).min(u32::from(u16::MAX)) as u16,
        }
    }
}

/// A key event, independent of the windowing library.
#[derive(Clone, Debug)]
pub struct KeyInput {
    pub key: Key,
    pub mods: Mods,
    pub action: KeyAction,
    /// Text the key produced, if any (never control characters).
    pub text: Option<String>,
    /// The character the key produces with no modifiers held.
    pub unshifted: Option<char>,
    /// Modifiers that were used up producing `text`.
    pub consumed_mods: Mods,
}

impl KeyInput {
    /// What it types, if anything: a shortcut does not, whatever is on it.
    pub fn typed(&self) -> Option<&str> {
        let shortcut = self.mods.intersects(Mods::CTRL | Mods::SUPER);
        self.text.as_deref().filter(|_| !shortcut)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct MouseInput {
    pub action: MouseAction,
    pub button: Option<MouseButton>,
    pub mods: Mods,
    /// Position in physical pixels relative to the terminal texture.
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CellText {
    None,
    Char(char),
    Cluster(Box<str>),
}

pub mod cell_flags {
    pub const BOLD: u8 = 1 << 0;
    pub const ITALIC: u8 = 1 << 1;
    pub const WIDE: u8 = 1 << 2;
    pub const STRIKE: u8 = 1 << 3;
    pub const OVERLINE: u8 = 1 << 4;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UnderlineStyle {
    #[default]
    None,
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

/// How many cells a character occupies when the app lays out its own text
/// (labels and panels): two for East Asian wide characters and emoji.
pub fn char_cells(c: char) -> u16 {
    let c = c as u32;
    let wide = matches!(
        c,
        0x1100..=0x115F
            | 0x2E80..=0x303E
            | 0x3041..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xA000..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE4F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F300..=0x1F64F
            | 0x1F900..=0x1F9FF
            | 0x20000..=0x3FFFD
    );
    if wide { 2 } else { 1 }
}

/// The number of cells some text occupies.
pub fn text_cells(text: &str) -> usize {
    text.chars().map(|c| usize::from(char_cells(c))).sum()
}

/// Whether a key is somebody typing: one that goes down or is held down, and
/// not one let go nor a modifier by itself.
pub fn is_typing(input: &KeyInput) -> bool {
    input.action != KeyAction::Release && !is_modifier(input.key)
}

/// Whether a key is a modifier (Shift, Control, Option, Command, …).
pub fn is_modifier(key: Key) -> bool {
    matches!(
        key,
        Key::ShiftLeft
            | Key::ShiftRight
            | Key::ControlLeft
            | Key::ControlRight
            | Key::AltLeft
            | Key::AltRight
            | Key::MetaLeft
            | Key::MetaRight
            | Key::CapsLock
            | Key::Fn
    )
}

/// One drawable cell. Cells with neither text nor a background are omitted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub x: u16,
    pub text: CellText,
    pub fg: [u8; 3],
    pub bg: Option<[u8; 3]>,
    pub flags: u8,
    pub underline: UnderlineStyle,
    /// Colour of the underline (the text colour unless set separately).
    pub underline_color: [u8; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Bar,
    Underline,
    Hollow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub x: u16,
    pub y: u16,
    pub shape: CursorShape,
    pub color: [u8; 3],
    /// The colour of the text under a block of it; None for that of what
    /// is behind the text.
    pub text: Option<[u8; 3]>,
}

/// Text an input method is composing, drawn over the terminal at its
/// cursor and not sent to the program (see `compose`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Composing {
    /// The row it is in, and each character of it in its cells:
    /// underlined, in the terminal's own colours, over what is there.
    pub y: u16,
    pub cells: Vec<Cell>,
    /// The column of the input method's caret, drawn as a bar in the
    /// cursor's colour, if it said where that is.
    pub caret: Option<u16>,
    pub caret_color: [u8; 3],
}

/// What changed on screen since the previous frame.
#[derive(Clone, Debug)]
pub struct Frame {
    pub rows: u16,
    /// When set, `changed` holds every row and stale rows must be dropped.
    pub full: bool,
    pub changed: Vec<(u16, Vec<Cell>)>,
    pub bg: [u8; 3],
    pub cursor: Option<Cursor>,
    /// What an input method is composing, while it is.
    pub composing: Option<Composing>,
}

#[derive(Clone, Debug, Default)]
pub struct PumpResult {
    /// Terminal state changed and a new frame should be drawn.
    pub changed: bool,
    /// A session on another machine: its connection went or came back,
    /// or the reason it is down changed. More than its own picture
    /// depends on that.
    pub link_changed: bool,
    /// The budget ran out; call `pump` again soon.
    pub more: bool,
    pub bell: bool,
    pub title_changed: bool,
    /// The path the pointer came to a moment ago has turned out to be a
    /// link: its file has been found.
    pub pointed_out: bool,
    /// Text the running program asked to put on the clipboard (OSC 52).
    pub clipboard: Option<String>,
    /// Remote sessions: hook events, each with its number (they are counted
    /// from 1 for as long as the session is there) and how long ago it
    /// happened.
    pub hooks: Vec<(u64, Duration, String)>,
}

/// State shared with the terminal's effect callbacks.
struct Shared {
    replies: RefCell<Vec<u8>>,
    title_changed: StdCell<bool>,
    bell: StdCell<bool>,
    size: StdCell<SizeReportSize>,
    clipboard: RefCell<Option<String>>,
    /// Whether the theme's background is a light one: what a program
    /// that asks is told of the colours (see `Theme::is_light`).
    light: StdCell<bool>,
}

pub struct Session {
    pub id: SessionId,
    backend: Backend,
    /// What is being looked for in the terminal, while something is.
    /// (Before the terminal, so that it goes first.)
    search: Option<Search>,
    /// Goes up whenever what the terminal holds may have changed.
    content: u64,
    term: Terminal<'static, 'static>,
    render_state: RenderState<'static>,
    row_it: RowIterator<'static>,
    cell_it: CellIterator<'static>,
    key_enc: key::Encoder<'static>,
    key_ev: key::Event<'static>,
    mouse_enc: mouse::Encoder<'static>,
    mouse_ev: mouse::Event<'static>,
    gesture: Gesture<'static>,
    press_ev: PressEvent<'static>,
    drag_ev: DragEvent<'static>,
    release_ev: ReleaseEvent<'static>,
    /// A selection is showing.
    selected: bool,
    /// What the selection covered when it was made. If the program later
    /// rewrites those cells, the selection is dropped rather than left
    /// highlighting (and copying) text nobody chose.
    selected_text: Option<String>,
    /// The cell the pointer is on, while it is somewhere a link could be
    /// clicked, and the link there. The link is underlined.
    pointer_cell: Option<(u16, u16)>,
    pointer_link: Option<Link>,
    /// The folders a path written in this terminal may be in, the
    /// likeliest first. With none, no path in it is a link: its files are
    /// on another machine.
    file_bases: Vec<PathBuf>,
    /// The last path looked for on disk, when, and the file it was found
    /// to be: the pointer resting on a path asks again and again, and the
    /// disk is not asked each time.
    file_seen: RefCell<Vec<Seen>>,
    /// The paths that were cut off on the screen, and the looking for their
    /// files: with the waker, for a session on this Mac.
    sought: RefCell<Sought>,
    waker: Option<Waker>,
    shared: Rc<Shared>,
    grid: Grid,
    title: String,
    focused: bool,
    needs_frame: bool,
    force_full: bool,
    /// The colours of text and of what is behind it, where a cell gives
    /// none of its own, that the last frame was built with. They are in
    /// every row as it was built, and a program may change them (OSC 10
    /// and 11, and 110 and 111), or turn the screen about (CSI ?5h), with
    /// no row marked as changed: then every row is built again.
    frame_colours: Option<([u8; 3], [u8; 3])>,
    sync_since: Option<Instant>,
    buttons_down: u8,
    option_as_alt: bool,
    /// What was typed into it since it was last asked to forget that ends
    /// in something other than a space or a new line.
    typed_up_to: bool,
    /// Remote sessions: the connection state last reported.
    link_state: Option<(LinkState, Option<String>)>,
    started: Instant,
    exit: Option<Exit>,
    /// The program was asked to stop so that the session can be started
    /// again: its end is expected, and is not written up as one to read.
    stopping: bool,
    /// The colours it is drawn in. The terminal holds most of them; a
    /// selection's and the text under the cursor are put on here.
    theme: Theme,
    /// What an input method is composing for this session, while it is,
    /// and where its caret is in it (in bytes): drawn at the cursor, and
    /// never sent.
    composing: Option<(String, Option<usize>)>,
    /// The cell the system's windows for typing (an input method's
    /// candidates, dictation's microphone) are put by, as of the last
    /// frame: where what is composed begins, or else the cursor, whether
    /// it is shown or not.
    ime_cell: Option<(u16, u16)>,
}

/// How a session ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exit {
    /// Keep showing the terminal until the user dismisses it.
    pub keep: bool,
}

fn rgb(c: RgbColor) -> [u8; 3] {
    [c.r, c.g, c.b]
}

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let f = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2])]
}

/// What a program that asks is told of the colours.
fn scheme(light: bool) -> ColorScheme {
    if light {
        ColorScheme::Light
    } else {
        ColorScheme::Dark
    }
}

/// Give a terminal a theme's colours, as its own: what a program sets
/// for itself (OSC 4, 10, 11, 12) still goes over them.
fn paint(term: &mut Terminal<'static, 'static>, theme: &Theme) -> Result<()> {
    term.set_default_bg_color(Some(theme::color(theme.background)))
        .and_then(|t| t.set_default_fg_color(Some(theme::color(theme.foreground))))
        .and_then(|t| t.set_default_cursor_color(theme.cursor.map(theme::color)))
        .and_then(|t| t.set_default_color_palette(theme.palette_256()))
        .map_err(|e| anyhow!("colour terminal: {e}"))?;
    Ok(())
}

/// Whether each of the background, the text and the cursor is shown in
/// the terminal's own colour, not one a program gave it.
fn own_colours(term: &Terminal<'static, 'static>) -> [bool; 3] {
    let same = |shown: std::result::Result<Option<RgbColor>, libghostty_vt::Error>,
                own: std::result::Result<Option<RgbColor>, libghostty_vt::Error>| {
        matches!((shown, own), (Ok(a), Ok(b)) if a == b)
    };
    [
        same(term.bg_color(), term.default_bg_color()),
        same(term.fg_color(), term.default_fg_color()),
        same(term.cursor_color(), term.default_cursor_color()),
    ]
}

/// Give a terminal another theme, as `paint` does, minding one thing. A
/// program that puts a colour back to the terminal's own (OSC 110, 111,
/// 112, as many do on leaving) is given a copy of what the terminal's own
/// was then, as if it had set that colour itself: under a new theme it
/// would stay the old one. So a colour that was the terminal's own before
/// and is not after is put back once more, to the new theme's. One a
/// program really set stays as it set it.
fn repaint(term: &mut Terminal<'static, 'static>, theme: &Theme) -> Result<()> {
    let was = own_colours(term);
    paint(term, theme)?;
    let now = own_colours(term);
    // (Read by the terminal as if the program had said it: nothing goes to
    // the program.)
    let resets: [&[u8]; 3] = [b"\x1b]111\x1b\\", b"\x1b]110\x1b\\", b"\x1b]112\x1b\\"];
    for ((was, now), reset) in was.into_iter().zip(now).zip(resets) {
        if was && !now {
            term.vt_write(reset);
        }
    }
    Ok(())
}

fn size_report(grid: Grid) -> SizeReportSize {
    SizeReportSize {
        rows: grid.rows,
        columns: grid.cols,
        cell_width: grid.cell_w,
        cell_height: grid.cell_h,
    }
}

/// A paste with nothing in it, as a program that has pastes marked is sent
/// one.
const EMPTY_PASTE: &[u8] = b"\x1b[200~\x1b[201~";

/// Whether text that was put into a session ends in something that what
/// comes next would be run together with: not in a space or a new line,
/// and not in nothing.
fn ends_in_a_word(text: &str) -> bool {
    (text.chars().next_back()).is_some_and(|c| !c.is_whitespace() && !c.is_control())
}

/// What the end of Claude Code's screen shows, where something typed would
/// go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// A list to choose from: a question.
    Choices,
    /// Where a prompt is typed.
    Prompt,
    /// Neither, as far as is known.
    Neither,
    /// It is half drawn, and may be about to be either.
    Drawing,
}

impl Shown {
    /// Whether what is typed may be the answer to a question.
    pub fn may_ask(self) -> bool {
        matches!(self, Self::Choices | Self::Drawing)
    }
}

/// What rows of a screen show, by how Claude Code draws them. A list to
/// choose from has a pointer at a choice with a number (`❯ 1. Yes`), and the
/// next is under it, or the one before it over it. Where a prompt is typed
/// has that pointer too, right under a line across: under a list that is
/// done with it is the last, and what is typed there may itself be a list.
fn shown_in(rows: &[String]) -> Shown {
    let edge = |c: char| c.is_whitespace() || c == '\u{2502}';
    let plain = |row: &String| row.trim_start_matches(edge).to_owned();
    let rows: Vec<String> = rows.iter().map(plain).collect();
    let pointer = |row: &String| row.starts_with(['\u{276f}', '>']);
    let Some(at) = rows.iter().rposition(pointer) else {
        return Shown::Neither;
    };
    let number = |text: &str| text.trim_start().split_once('.')?.0.parse::<u32>().ok();
    let Some(here) = number(rows[at].trim_start_matches(['\u{276f}', '>'])) else {
        return Shown::Prompt;
    };
    let numbers = |rows: &[String]| {
        rows.iter()
            .filter_map(|row| number(row))
            .collect::<Vec<_>>()
    };
    let (over, under) = (numbers(&rows[..at]), numbers(&rows[at + 1..]));
    let before = here.checked_sub(1).filter(|before| *before > 0);
    let after = here.saturating_add(1);
    let line_across = |row: &String| row.starts_with(['\u{2500}', '\u{256d}']);
    let list = match rows[..at].last() {
        // (A list may go on under a line too: the one before it is then the
        // last over that.)
        Some(row) if line_across(row) => before.is_some() && over.last().copied() == before,
        _ => under.contains(&after) || before.is_some_and(|before| over.contains(&before)),
    };
    if list { Shown::Choices } else { Shown::Prompt }
}

/// The box that a prompt is typed in, in rows of a screen that show one (see
/// `shown_in`): what is in it, a line to a row. It has a line across right over the
/// pointer and another under it, and none is found where either is missing: what else
/// may have a pointer (a shell's prompt, a list with no numbers) takes what is typed
/// for something else.
#[cfg(test)]
fn box_in(rows: &[String]) -> Option<String> {
    box_of(rows, rows)
}

/// The same, with what is in it read from other rows of the same screen: `words` may
/// have less in them than `rows`, which say where the box is.
fn box_of(rows: &[String], words: &[String]) -> Option<String> {
    let edge = |c: char| c.is_whitespace() || c == '\u{2502}';
    let plain: Vec<&str> = rows.iter().map(|row| row.trim_matches(edge)).collect();
    let line_across = |row: &&str| row.starts_with(['\u{2500}', '\u{256d}', '\u{2570}']);
    let pointer = |row: &&str| row.starts_with(['\u{276f}', '>']);
    // (The last that is so: something else may be ruled off under it. And the pointer
    // is the box's own: what is typed in it may have others in it.)
    let lines: Vec<usize> = (0..plain.len())
        .filter(|at| line_across(&plain[*at]))
        .collect();
    let (over, under) = lines
        .windows(2)
        .rev()
        .map(|pair| (pair[0], pair[1]))
        .find(|(over, under)| over + 1 < *under && pointer(&plain[over + 1]))?;
    let words: Vec<&str> = words.iter().map(|row| row.trim_matches(edge)).collect();
    let first = words.get(over + 1)?;
    let first = first.trim_start_matches(['\u{276f}', '>']).trim();
    let rest = words.get(over + 2..under)?.iter().copied();
    let rows: Vec<&str> = std::iter::once(first).chain(rest).collect();
    Some(rows.join("\n").trim().to_owned())
}

/// Whether what is typed after this key would be run together with what
/// it typed. A key that types nothing (an arrow, a shortcut, Backspace)
/// has nothing it could be run together with: where the cursor is then,
/// nobody here knows.
fn key_types_up_to(input: &KeyInput) -> bool {
    input.typed().is_some_and(ends_in_a_word)
}

/// Have a terminal keep what its program asks to put on the clipboard.
///
/// Programs copy with OSC 52, notably Claude Code when it runs on another
/// machine and cannot reach this one's pasteboard.
fn watch_clipboard(term: &mut Terminal<'static, 'static>, shared: &Rc<Shared>) -> Result<()> {
    let s = shared.clone();
    term.on_clipboard_write(move |_t, write| {
        // Only the system clipboard: a write to the X11-style primary
        // selection must not replace what the user copied.
        if write.location() != ClipboardLocation::Standard {
            return Ok(());
        }
        // No more than a session may copy at once: more is not copied at
        // all, and what was asked for before it stands.
        let text = write
            .contents()
            .find(|c| c.mime.starts_with("text/plain") && protocol::clipboard_fits(c.data))
            .map(|c| c.data.to_owned());
        if text.is_some() {
            *s.clipboard.borrow_mut() = text;
        }
        Ok(())
    })
    .map_err(|e| anyhow!("{e}"))?;
    Ok(())
}

/// Feed a chunk of a program's output to its terminal, and give what the
/// chunk asked to have copied.
///
/// Output replayed after a reconnection, or on joining a session that was
/// already running, asks for nothing: the program stopped waiting for
/// answers to its queries long ago, and sending them now would arrive as
/// if typed; and what it copied then was wanted then, not in the place of
/// whatever is on the clipboard now.
fn take_in(
    term: &mut Terminal<'static, 'static>,
    shared: &Shared,
    chunk: &Chunk,
) -> Option<String> {
    term.vt_write(&chunk.data);
    let copied = shared.clipboard.borrow_mut().take();
    if chunk.replay {
        shared.replies.borrow_mut().clear();
        return None;
    }
    copied
}

impl Session {
    pub fn spawn(
        id: SessionId,
        spec: &SpawnSpec,
        grid: Grid,
        option_as_alt: bool,
        theme: &Theme,
        waker: Waker,
    ) -> Result<Self> {
        let pty = Pty::spawn(spec, grid.pty_size(), waker.clone())?;
        let session = Self::new(id, Backend::Local(pty), grid, option_as_alt, theme)?;
        Ok(Self {
            waker: Some(waker),
            ..session
        })
    }

    /// A session whose program runs on another machine.
    pub fn remote(
        id: SessionId,
        link: RemoteLink,
        grid: Grid,
        option_as_alt: bool,
        theme: &Theme,
    ) -> Result<Self> {
        Self::new(id, Backend::Remote(link), grid, option_as_alt, theme)
    }

    fn new(
        id: SessionId,
        backend: Backend,
        grid: Grid,
        option_as_alt: bool,
        theme: &Theme,
    ) -> Result<Self> {
        let shared = Rc::new(Shared {
            replies: RefCell::new(Vec::new()),
            title_changed: StdCell::new(false),
            bell: StdCell::new(false),
            size: StdCell::new(size_report(grid)),
            clipboard: RefCell::new(None),
            light: StdCell::new(theme.is_light()),
        });

        let mut term = Terminal::new(TerminalOptions {
            cols: grid.cols,
            rows: grid.rows,
            max_scrollback: SCROLLBACK_BYTES,
        })
        .map_err(|e| anyhow!("create terminal: {e}"))?;
        term.resize(grid.cols, grid.rows, grid.cell_w, grid.cell_h)
            .map_err(|e| anyhow!("size terminal: {e}"))?;
        paint(&mut term, theme)?;
        // Treat multi-codepoint emoji (flags, skin tones) as one cell
        // cluster, as Ghostty does by default.
        term.set_mode(Mode::GRAPHEME_CLUSTER, true)
            .map_err(|e| anyhow!("configure terminal: {e}"))?;

        // Without these effects, programs that probe the terminal at startup
        // (Claude Code does) get no answers and fall back to degraded modes.
        {
            let s = shared.clone();
            term.on_pty_write(move |_t, data| s.replies.borrow_mut().extend_from_slice(data))
                .map_err(|e| anyhow!("{e}"))?;
            let s = shared.clone();
            term.on_bell(move |_t| s.bell.set(true))
                .map_err(|e| anyhow!("{e}"))?;
            let s = shared.clone();
            term.on_title_changed(move |_t| s.title_changed.set(true))
                .map_err(|e| anyhow!("{e}"))?;
            let s = shared.clone();
            term.on_size(move |_t| Some(s.size.get()))
                .map_err(|e| anyhow!("{e}"))?;
            watch_clipboard(&mut term, &shared)?;
            term.on_xtversion(|_t| Some(concat!("hexcode ", env!("CARGO_PKG_VERSION"))))
                .map_err(|e| anyhow!("{e}"))?;
            let s = shared.clone();
            term.on_color_scheme(move |_t| Some(scheme(s.light.get())))
                .map_err(|e| anyhow!("{e}"))?;
            term.on_device_attributes(|_t| {
                Some(DeviceAttributes {
                    primary: PrimaryDeviceAttributes::new(
                        ConformanceLevel::VT220,
                        &[
                            DeviceAttributeFeature::COLUMNS_132,
                            DeviceAttributeFeature::SELECTIVE_ERASE,
                            DeviceAttributeFeature::ANSI_COLOR,
                            DeviceAttributeFeature::CLIPBOARD,
                        ],
                    ),
                    secondary: SecondaryDeviceAttributes {
                        device_type: DeviceType::VT220,
                        firmware_version: 1,
                        rom_cartridge: 0,
                    },
                    tertiary: TertiaryDeviceAttributes::default(),
                })
            })
            .map_err(|e| anyhow!("{e}"))?;
        }

        let e = |e| anyhow!("create terminal helper: {e}");
        Ok(Self {
            id,
            backend,
            typed_up_to: false,
            link_state: None,
            search: None,
            content: 0,
            term,
            render_state: RenderState::new().map_err(e)?,
            row_it: RowIterator::new().map_err(e)?,
            cell_it: CellIterator::new().map_err(e)?,
            key_enc: key::Encoder::new().map_err(e)?,
            key_ev: key::Event::new().map_err(e)?,
            mouse_enc: mouse::Encoder::new().map_err(e)?,
            mouse_ev: mouse::Event::new().map_err(e)?,
            gesture: Gesture::new().map_err(e)?,
            press_ev: PressEvent::new().map_err(e)?,
            drag_ev: DragEvent::new().map_err(e)?,
            release_ev: ReleaseEvent::new().map_err(e)?,
            selected: false,
            selected_text: None,
            pointer_cell: None,
            pointer_link: None,
            file_bases: Vec::new(),
            file_seen: RefCell::new(Vec::new()),
            sought: RefCell::default(),
            waker: None,
            shared,
            grid,
            title: String::new(),
            focused: false,
            needs_frame: true,
            force_full: true,
            frame_colours: None,
            sync_since: None,
            buttons_down: 0,
            option_as_alt,
            started: Instant::now(),
            exit: None,
            stopping: false,
            theme: theme.clone(),
            composing: None,
            ime_cell: None,
        })
    }

    /// Draw the terminal in another theme's colours from the next frame
    /// on, all of it. A program that asked to be told when the colours
    /// go from dark to light or back (mode 2031) is told.
    pub fn set_theme(&mut self, theme: &Theme) {
        if self.theme == *theme {
            return;
        }
        let same = self.theme.same_colours(theme);
        self.theme = theme.clone();
        if same {
            return;
        }
        if let Err(e) = repaint(&mut self.term, theme) {
            log::warn!("{e:#}");
        }
        let light = theme.is_light();
        if self.shared.light.replace(light) != light && self.mode(Mode::COLOR_SCHEME_REPORT) {
            let mut report = [0; 16];
            match scheme(light).encode_report(&mut report) {
                Ok(length) => {
                    self.shared
                        .replies
                        .borrow_mut()
                        .extend_from_slice(&report[..length]);
                    self.flush_replies();
                }
                Err(e) => log::warn!("could not tell of the colours: {e}"),
            }
        }
        self.invalidate();
    }

    /// Whether what the terminal shows behind its text, and its text, are
    /// in its theme's colours: not when its program set its own.
    pub fn in_theme_colours(&self) -> bool {
        let theme = &self.theme;
        self.term.bg_color().ok().flatten() == Some(theme::color(theme.background))
            && self.term.fg_color().ok().flatten() == Some(theme::color(theme.foreground))
    }

    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    pub fn grid(&self) -> Grid {
        self.grid
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    /// For a remote session, the state of its connection and, when it is
    /// down, why.
    /// Whether a program started inside this one (a command in a shell)
    /// has the terminal. Only known for a session on this machine.
    pub fn job_running(&self) -> bool {
        match &self.backend {
            Backend::Local(pty) => pty.job_running(),
            Backend::Remote(_) => false,
        }
    }

    /// The program that has the terminal now, and the folder it is
    /// working in. Only known for a session on this machine.
    pub fn front(&self) -> Option<(String, PathBuf)> {
        match &self.backend {
            Backend::Local(pty) => pty.front(),
            Backend::Remote(_) => None,
        }
    }

    /// Whether an editor that runs in a terminal has this one now, started
    /// by the program in it (Claude Code's own prompt, taken into an
    /// editor with Ctrl+G). Only known for a session on this machine.
    pub fn editing(&self) -> bool {
        match &self.backend {
            Backend::Local(pty) => pty.editing(),
            Backend::Remote(_) => false,
        }
    }

    /// Whether its screen is still being brought up to date, after it was
    /// joined or its connection was down.
    pub fn replaying(&self) -> bool {
        match &self.backend {
            Backend::Local(_) => false,
            Backend::Remote(link) => link.replaying(),
        }
    }

    /// How long this has been a session of the app's: since its program
    /// was started, or it was joined.
    pub fn age(&self) -> Duration {
        self.started.elapsed()
    }

    /// So much time has gone by since then.
    #[cfg(test)]
    pub fn aged(&mut self, by: Duration) {
        self.started = self.started.checked_sub(by).unwrap();
    }

    /// Whether the program was started by this session, as opposed to
    /// having been found already running on another machine and joined.
    pub fn spawned(&self) -> bool {
        match &self.backend {
            Backend::Local(_) => true,
            Backend::Remote(link) => link.spawned(),
        }
    }

    /// The agent's name for a session on another machine.
    pub fn remote_id(&self) -> Option<&str> {
        match &self.backend {
            Backend::Remote(link) => Some(link.id()),
            Backend::Local(_) => None,
        }
    }

    /// End a session on another machine when this is dropped, rather than
    /// leave it running for a later run of the app to rejoin.
    pub fn end(&self) {
        if let Backend::Remote(link) = &self.backend {
            link.end();
        }
    }

    /// Ask the session's program to stop while the session stays: it is
    /// being started again, and whatever takes its place waits to see
    /// this one end (see [`exit`](Self::exit)). On another machine the
    /// agent is asked to end the session there. `hard` is for a program
    /// on this Mac that was asked and has not gone.
    pub fn stop(&mut self, hard: bool) {
        self.stopping = true;
        match &mut self.backend {
            Backend::Local(pty) => pty.stop(hard),
            Backend::Remote(link) => link.stop(),
        }
    }

    /// A [`stop`](Self::stop) of a session on another machine that an
    /// earlier run of the app asked for, and may have got as far as
    /// saying there: it is said again, and cannot be taken back.
    pub fn stop_again(&mut self) {
        self.stopping = true;
        if let Backend::Remote(link) = &self.backend {
            link.stop_again();
        }
    }

    /// Take back a [`stop`](Self::stop) that has not gone out to the
    /// other machine: the session is as it was before it was asked to
    /// end. Returns false if it has gone out, or may have: then it stands.
    /// (A program on this Mac has always been asked.)
    pub fn unstop(&mut self) -> bool {
        let withdrawn = match &self.backend {
            Backend::Remote(link) => link.unstop(),
            Backend::Local(_) => true,
        };
        if withdrawn {
            self.stopping = false;
        }
        withdrawn
    }

    /// Whether a request to end the session has gone out to the other
    /// machine, or may have: from then on it may be ending. (A program
    /// on this Mac is asked the moment it is to stop.)
    pub fn stop_sent(&self) -> bool {
        match &self.backend {
            Backend::Remote(link) => link.stop_sent(),
            Backend::Local(_) => self.stopping,
        }
    }

    /// Whether the session's program is known to be alive still. That is
    /// only ever known of one on this Mac.
    pub fn alive(&mut self) -> bool {
        match &mut self.backend {
            Backend::Local(pty) => pty.alive(),
            Backend::Remote(_) => false,
        }
    }

    /// Whether word that the session is over means that its program has
    /// gone. It does on this Mac; on another machine it does when it came
    /// from an agent that had seen the program out (see `Frame::Exit`).
    /// An older agent's word means only that the program was asked, and
    /// so does finding the session gone with nothing said of how.
    pub fn sees_out(&self) -> bool {
        match &self.backend {
            Backend::Local(_) => true,
            Backend::Remote(link) => link.sees_out(),
        }
    }

    /// Whether there has been a session to show: always, but for one on
    /// another machine that has never yet been reached.
    pub fn ever_connected(&self) -> bool {
        match &self.backend {
            Backend::Local(_) => true,
            Backend::Remote(link) => link.welcomed(),
        }
    }

    pub fn link(&self) -> Option<(LinkState, Option<String>)> {
        match &self.backend {
            Backend::Remote(link) => Some((link.state(), link.problem())),
            Backend::Local(_) => None,
        }
    }

    /// How long a word takes to the session's machine and back, in milliseconds,
    /// if it is on another and that is known.
    pub fn delay(&self) -> Option<u32> {
        match &self.backend {
            Backend::Remote(link) => link.delay(),
            Backend::Local(_) => None,
        }
    }

    /// Set once the child process has gone.
    pub fn exit(&self) -> Option<Exit> {
        self.exit
    }

    pub fn needs_frame(&self) -> bool {
        self.needs_frame
    }

    /// Show what an input method is composing at the cursor, with its
    /// caret `caret` bytes in (None for nothing being composed). Nothing
    /// is sent to the program; the next frame shows it, if it changed.
    pub fn set_composing(&mut self, text: Option<&str>, caret: Option<usize>) {
        let same = match (&self.composing, text) {
            (None, None) => true,
            (Some((shown, at)), Some(text)) => shown == text && *at == caret,
            _ => false,
        };
        if same {
            return;
        }
        // Composing is typing: the terminal goes back to where the typing
        // goes, as it does for a key, and the text is shown there.
        if self.composing.is_none() && text.is_some() {
            self.scroll_to_bottom();
        }
        self.composing = text.map(|text| (text.to_owned(), caret));
        self.needs_frame = true;
    }

    /// What is being composed here, while something is.
    pub fn composing(&self) -> Option<&str> {
        self.composing.as_ref().map(|(text, _)| text.as_str())
    }

    /// The cell the system's windows for typing go by: see `ime_cell`.
    pub fn ime_cell(&self) -> Option<(u16, u16)> {
        self.ime_cell
    }

    /// Whether the last that is said in each turn is wanted, of a session on another
    /// machine. (One on this Mac is asked by its hooks: see `HookServer::want_last`.)
    pub fn want_last(&self, wanted: bool) {
        if let Backend::Remote(link) = &self.backend {
            link.want_last(wanted);
        }
    }

    /// Where a prompt is typed in Claude Code, if that is what the end of the screen
    /// shows: what is in it already. (In an empty one there may be a suggestion: see
    /// `prompt_typed`.)
    pub fn prompt_box(&self) -> Option<String> {
        if self.shown() != Shown::Prompt {
            return None;
        }
        let rows = self.end_rows();
        box_of(&rows, &rows)
    }

    /// The same without what Claude Code only suggests there, which is faint: what
    /// somebody has typed, or had put back.
    pub fn prompt_typed(&self) -> Option<String> {
        if self.shown() != Shown::Prompt {
            return None;
        }
        let bar = self.term.scrollbar().ok()?;
        let (end, shown) = (bar.total as usize, bar.len as usize);
        let rows = end.saturating_sub(shown)..end;
        let words: Vec<String> = rows.filter_map(|row| self.kept_row_typed(row)).collect();
        box_of(&self.end_rows(), &words)
    }

    /// A row of all there is, with nothing where its letters are faint. (The first of a
    /// suggestion has the cursor on it, and is turned round and not faint.)
    fn kept_row_typed(&self, row: usize) -> Option<String> {
        let text = self.kept_row_text(row)?;
        let styled = |x: usize| {
            let at = self.term.grid_ref(screen_point(x as u16, row)).ok()?;
            let styled = at.cell().ok()?.has_styling().unwrap_or(false);
            let style = at.style().ok().filter(|_| styled)?;
            Some((style.faint, style.inverse))
        };
        let faint = |x: usize| x < text.cells.len() && styled(x).is_some_and(|(faint, _)| faint);
        let hint =
            |x: usize| faint(x) || styled(x).is_some_and(|(_, inverse)| inverse) && faint(x + 1);
        let cells = text.cells.iter().enumerate();
        Some(
            cells
                .map(|(x, c)| if *c != ' ' && hint(x) { ' ' } else { *c })
                .collect(),
        )
    }

    /// Kitty keyboard flags the running program has enabled (0 = legacy).
    pub fn kitty_keyboard_flags(&self) -> u8 {
        self.term
            .kitty_keyboard_flags()
            .map(|f| f.bits())
            .unwrap_or(0)
    }

    /// Whether the program is in the middle of a synchronized update: what it shows is not
    /// to be drawn until that ends (see `take_frame`).
    pub fn holds_its_output(&self) -> bool {
        self.mode(Mode::SYNC_OUTPUT)
    }

    fn mode(&self, mode: Mode) -> bool {
        self.term.mode(mode).unwrap_or(false)
    }

    fn flush_replies(&mut self) {
        let mut replies = self.shared.replies.borrow_mut();
        if !replies.is_empty() {
            self.backend.answer(&replies);
            replies.clear();
        }
    }

    /// Feed pending child output into the terminal.
    pub fn pump(&mut self) -> PumpResult {
        let mut result = PumpResult::default();
        let mut total = 0;
        // Read the flag before draining: everything the child wrote is in
        // the buffer by the time it is set.
        let eof = self.backend.is_eof();
        while let Some(chunk) = self.backend.try_read() {
            if let Some(copied) = take_in(&mut self.term, &self.shared, &chunk) {
                result.clipboard = Some(copied);
            }
            // (Nothing to send after a replay: see `take_in`.)
            self.flush_replies();
            total += chunk.data.len();
            result.changed = true;
            if total >= PUMP_BUDGET {
                result.more = true;
                break;
            }
        }
        self.flush_replies();
        // A path that was cut off has been found to be a file's, or none; and
        // the next may be looked for.
        let now = Instant::now();
        if self.sought.get_mut().hear(now) {
            if self.refresh_link(false) {
                result.changed = true;
                let rested = self.sought.get_mut().rested().is_some();
                result.pointed_out = rested && self.pointer_link.is_some();
            }
            // (Or not yet: a frame sees to when.)
            result.changed |= self.seek(now).is_some();
        }

        if self.shared.title_changed.replace(false) {
            self.title = self.term.title().unwrap_or("").to_owned();
            result.title_changed = true;
        }
        result.bell = self.shared.bell.replace(false);
        if let Backend::Remote(link) = &self.backend {
            result.hooks = link.take_hooks();
            let state = Some((link.state(), link.problem()));
            if state != self.link_state {
                self.link_state = state;
                result.changed = true;
                result.link_changed = true;
            }
        }

        if !result.more && eof && self.exit.is_none() {
            let code = self.backend.exit_code();
            // A clean exit after a real session just closes. Anything else
            // (a crash, or a command that failed at once) stays on screen
            // so its last output can be read.
            let keep = code != Some(0) || self.started.elapsed() < QUICK_EXIT;
            if keep && !self.stopping {
                let status = code.map_or("unknown status".to_owned(), |c| format!("status {c}"));
                let note = format!(
                    "\x1b[0m\x1b[?25l\r\n\x1b[2m[exited with {status} \u{b7} press Enter to close]\x1b[0m"
                );
                self.term.vt_write(note.as_bytes());
            }
            self.exit = Some(Exit { keep });
            result.changed = true;
        }
        if result.changed {
            self.needs_frame = true;
            self.content += 1;
            // The program may have redrawn what was selected.
            if self.selected_text.is_some() && self.selection_text() != self.selected_text {
                self.clear_selection();
            }
        }
        result
    }

    /// Change the grid size, reflowing content and notifying the child.
    pub fn resize(&mut self, grid: Grid) {
        if grid == self.grid {
            return;
        }
        self.grid = grid;
        self.shared.size.set(size_report(grid));
        if let Err(e) = self
            .term
            .resize(grid.cols, grid.rows, grid.cell_w, grid.cell_h)
        {
            log::warn!("terminal resize failed: {e}");
        }
        self.flush_replies();
        self.backend.resize(grid);
        self.needs_frame = true;
        self.force_full = true;
        self.content += 1;
    }

    /// Ask for every row in the next frame (e.g. after the renderer lost its
    /// cached rows).
    pub fn invalidate(&mut self) {
        self.needs_frame = true;
        self.force_full = true;
        self.invalidate_marks();
    }

    /// Collect what changed since the last frame.
    ///
    /// Returns `None` while the application holds synchronized output; the
    /// caller should keep showing the previous frame and try again later.
    pub fn take_frame(&mut self) -> Result<Option<Frame>> {
        if self.mode(Mode::SYNC_OUTPUT) {
            let since = *self.sync_since.get_or_insert_with(Instant::now);
            if since.elapsed() < SYNC_TIMEOUT {
                return Ok(None);
            }
            // The application held the screen too long (it probably died):
            // end the hold for good, or every later frame would wait too.
            if let Err(e) = self.term.set_mode(Mode::SYNC_OUTPUT, false) {
                log::warn!("could not end synchronized output: {e}");
            }
        }
        self.sync_since = None;
        // What is under a pointer at rest may have changed with the text.
        if self.pointer_cell.is_some() {
            self.refresh_link(false);
        }
        self.needs_frame = false;

        let e = |e| anyhow!("read render state: {e}");
        let snapshot = self.render_state.update(&self.term).map_err(e)?;
        let dirty = snapshot.dirty().map_err(e)?;
        let colors = snapshot.colors().map_err(e)?;
        let default_fg = rgb(colors.foreground);
        let default_bg = rgb(colors.background);
        // (The palette needs no such care: the terminal marks every row
        // changed when it changes. The screen turned about, CSI ?5h and
        // ?5l, is seen here: the terminal marks no row for it, and gives
        // these two the other way round.)
        let colours = Some((default_fg, default_bg));
        let full = self.force_full || dirty == Dirty::Full || self.frame_colours != colours;
        self.force_full = false;
        self.frame_colours = colours;

        let mut frame = Frame {
            rows: snapshot.rows().map_err(e)?,
            full,
            changed: Vec::new(),
            bg: default_bg,
            cursor: None,
            composing: None,
        };

        // Where the cursor is, shown or not: a program that draws a cursor
        // of its own may hide the terminal's and still keep it where the
        // typing goes, which is where what is composed is shown.
        let viewport = snapshot.cursor_viewport().map_err(e)?;
        if snapshot.cursor_visible().map_err(e)?
            && let Some(vp) = viewport
        {
            let shape = if !self.focused {
                CursorShape::Hollow
            } else {
                match snapshot.cursor_visual_style().map_err(e)? {
                    CursorVisualStyle::Bar => CursorShape::Bar,
                    CursorVisualStyle::Underline => CursorShape::Underline,
                    CursorVisualStyle::BlockHollow => CursorShape::Hollow,
                    _ => CursorShape::Block,
                }
            };
            frame.cursor = Some(Cursor {
                // On the second half of a wide character, cover the whole
                // character from its first cell.
                x: if vp.at_wide_tail {
                    vp.x.saturating_sub(1)
                } else {
                    vp.x
                },
                y: vp.y,
                shape,
                color: colors.cursor.map_or(default_fg, rgb),
                // The theme's colour for the text under it goes with its
                // own cursor colour: not with one a program set (OSC 12),
                // which it may not show on.
                text: self
                    .theme
                    .cursor_text
                    .filter(|_| colors.cursor.map(rgb) == self.theme.cursor),
            });
        }

        self.ime_cell = viewport.map(|vp| (vp.x, vp.y));
        if let (Some((text, caret)), Some(vp)) = (&self.composing, viewport)
            && let Some(placed) = crate::compose::place(text, *caret, vp.x, self.grid.cols)
        {
            let cells = placed
                .pieces
                .iter()
                .map(|piece| {
                    let mut chars = piece.text.chars();
                    let text = match (chars.next(), chars.next()) {
                        (Some(c), None) => CellText::Char(c),
                        _ => CellText::Cluster(piece.text.as_str().into()),
                    };
                    Cell {
                        x: piece.x,
                        text,
                        fg: default_fg,
                        bg: Some(default_bg),
                        flags: if piece.cells > 1 { cell_flags::WIDE } else { 0 },
                        underline: UnderlineStyle::Single,
                        underline_color: default_fg,
                    }
                })
                .collect();
            self.ime_cell = placed.pieces.first().map(|piece| (piece.x, vp.y));
            frame.composing = Some(Composing {
                y: vp.y,
                cells,
                caret: placed.caret,
                caret_color: colors.cursor.map_or(default_fg, rgb),
            });
        }

        // The link pointed at is underlined, all of it.
        let linked = self
            .pointer_link
            .as_ref()
            .map_or(&[][..], |link| &link.spans);
        // While something is looked for, what is selected in each row is
        // noted too: a selection shows through the highlights.
        let marking = self.search.is_some();
        let mut selected_cols: Vec<Option<(u16, u16)>> = Vec::new();
        if full || dirty == Dirty::Partial || marking {
            let mut text = String::new();
            let mut rows = self.row_it.update(&snapshot).map_err(e)?;
            let mut y: u16 = 0;
            while let Some(row) = rows.next() {
                if marking {
                    let range = row.selection().ok().flatten();
                    selected_cols.push(range.map(|range| (range.start_x, range.end_x + 1)));
                }
                if full || row.dirty().map_err(e)? {
                    let mut cells = Vec::new();
                    let mut cell_iter = self.cell_it.update(row).map_err(e)?;
                    let mut x: u16 = 0;
                    while let Some(cell) = cell_iter.next() {
                        let len = cell.graphemes_len().map_err(e)?;
                        let mut bg = cell.bg_color().map_err(e)?.map(rgb);
                        let mut fg = default_fg;
                        let mut flags = 0u8;
                        let mut underline = UnderlineStyle::None;
                        let mut underline_color = None;
                        let mut visible = len > 0;
                        let selected = cell.is_selected().map_err(e)?;

                        if len > 0 || selected {
                            fg = cell.fg_color().map_err(e)?.map_or(default_fg, rgb);
                            if cell.has_styling().map_err(e)? {
                                let style = cell.style().map_err(e)?;
                                if style.inverse {
                                    let old_bg = bg.unwrap_or(default_bg);
                                    bg = Some(fg);
                                    fg = old_bg;
                                }
                                if style.faint {
                                    fg = mix(fg, bg.unwrap_or(default_bg), 0.5);
                                }
                                if style.bold {
                                    flags |= cell_flags::BOLD;
                                }
                                if style.italic {
                                    flags |= cell_flags::ITALIC;
                                }
                                if style.strikethrough {
                                    flags |= cell_flags::STRIKE;
                                }
                                if style.overline {
                                    flags |= cell_flags::OVERLINE;
                                }
                                underline = match style.underline {
                                    Underline::None => UnderlineStyle::None,
                                    Underline::Double => UnderlineStyle::Double,
                                    Underline::Curly => UnderlineStyle::Curly,
                                    Underline::Dotted => UnderlineStyle::Dotted,
                                    Underline::Dashed => UnderlineStyle::Dashed,
                                    _ => UnderlineStyle::Single,
                                };
                                underline_color = match style.underline_color {
                                    StyleColor::None => None,
                                    StyleColor::Rgb(c) => Some(rgb(c)),
                                    StyleColor::Palette(i) => {
                                        Some(rgb(colors.palette[usize::from(i.0)]))
                                    }
                                };
                                if style.invisible {
                                    visible = false;
                                }
                            }
                            // A theme may say how a selection looks; without
                            // one it turns the cell's colours about.
                            if selected {
                                match self.theme.selection {
                                    Some(behind) => {
                                        bg = Some(behind);
                                        fg = self.theme.selection_text.unwrap_or(fg);
                                    }
                                    None => {
                                        let old_bg = bg.unwrap_or(default_bg);
                                        bg = Some(fg);
                                        fg = old_bg;
                                    }
                                }
                            }
                        }

                        let cell_text = if visible {
                            text.clear();
                            cell.graphemes_utf8(&mut text).map_err(e)?;
                            if matches!(cell.raw_cell().and_then(|c| c.wide()), Ok(CellWide::Wide))
                            {
                                flags |= cell_flags::WIDE;
                            }
                            let mut chars = text.chars();
                            match (chars.next(), chars.next()) {
                                (Some(' '), None) | (None, _) => CellText::None,
                                (Some(c), None) => CellText::Char(c),
                                _ => CellText::Cluster(text.as_str().into()),
                            }
                        } else {
                            CellText::None
                        };

                        if underline == UnderlineStyle::None
                            && linked.iter().any(|span| span.contains(y, x))
                        {
                            underline = UnderlineStyle::Single;
                        }
                        let decorated = underline != UnderlineStyle::None
                            || flags & (cell_flags::STRIKE | cell_flags::OVERLINE) != 0;
                        if cell_text != CellText::None || bg.is_some() || decorated {
                            cells.push(Cell {
                                x,
                                text: cell_text,
                                fg,
                                bg,
                                flags,
                                underline,
                                underline_color: underline_color.unwrap_or(fg),
                            });
                        }
                        x += 1;
                    }
                    frame.changed.push((y, cells));
                    row.set_dirty(false).map_err(e)?;
                }
                y += 1;
            }
        }
        snapshot.set_dirty(Dirty::Clean).map_err(e)?;
        if let Some(search) = &mut self.search {
            let cursor = frame.cursor.map(|cursor| (cursor.x, cursor.y));
            search.mark(&self.term, self.grid, cursor, &selected_cols, linked);
        }
        Ok(Some(frame))
    }

    pub fn set_focused(&mut self, focused: bool) {
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        self.needs_frame = true;
        if self.mode(Mode::FOCUS_EVENT) {
            let event = if focused {
                focus::Event::Gained
            } else {
                focus::Event::Lost
            };
            let mut buf = [0u8; 8];
            if let Ok(n) = event.encode(&mut buf) {
                self.backend.write(&buf[..n]);
            }
        }
    }

    fn scroll_to_bottom(&mut self) {
        self.term.scroll_viewport(ScrollViewport::Bottom);
        self.needs_frame = true;
    }

    /// A key for the program. Like every way of sending the program what
    /// the user does, it takes leave to (see [`Leave`]).
    pub fn key(&mut self, input: &KeyInput, _leave: Leave) {
        self.key_enc.set_options_from_terminal(&self.term);
        self.key_enc.set_macos_option_as_alt(if self.option_as_alt {
            key::OptionAsAlt::True
        } else {
            key::OptionAsAlt::False
        });
        self.key_ev
            .set_action(input.action)
            .set_key(input.key)
            .set_mods(input.mods)
            .set_consumed_mods(input.consumed_mods)
            .set_composing(false)
            .set_utf8(input.text.as_deref())
            .set_unshifted_codepoint(input.unshifted.unwrap_or('\0'));

        let mut out = Vec::with_capacity(32);
        match self.key_enc.encode_to_vec(&self.key_ev, &mut out) {
            Ok(()) => {
                // A modifier on its own (Cmd on the way to Cmd+C, say) is
                // not typing, even when the program asks to hear about it.
                let typing = input.action != KeyAction::Release && !is_modifier(input.key);
                if !out.is_empty() && typing {
                    // Typing dismisses a selection, as in other terminals.
                    self.clear_selection();
                }
                if !out.is_empty() {
                    if typing {
                        self.scroll_to_bottom();
                        self.typed_up_to = key_types_up_to(input);
                    }
                    self.backend.write(&out);
                }
            }
            Err(e) => log::warn!("key encode failed: {e}"),
        }
    }

    /// Committed text from an input method.
    pub fn text(&mut self, text: &str, _leave: Leave) {
        self.typed_up_to = ends_in_a_word(text);
        self.clear_selection();
        self.scroll_to_bottom();
        self.backend.write(text.as_bytes());
    }

    /// Put text at the program's cursor without any chance of submitting
    /// it: used for canned prompts, where Enter stays with the user.
    pub fn insert(&mut self, text: &str, leave: Leave) {
        if self.mode(Mode::BRACKETED_PASTE) {
            // The program takes a paste as text, line breaks and all.
            self.paste(text, leave);
        } else {
            // Without that, a line break would arrive as Enter.
            let flat: String = text
                .chars()
                .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
                .collect();
            self.paste(flat.trim_end(), leave);
        }
    }

    pub fn paste(&mut self, text: &str, _leave: Leave) {
        if text.is_empty() {
            return;
        }
        self.typed_up_to = ends_in_a_word(text);
        self.clear_selection();
        let bracketed = self.mode(Mode::BRACKETED_PASTE);
        let mut data = text.as_bytes().to_vec();
        let mut buf = vec![0u8; data.len() + 16];
        let written = match paste::encode(&mut data, bracketed, &mut buf) {
            Ok(n) => Ok(n),
            Err(libghostty_vt::Error::OutOfSpace { required }) => {
                buf.resize(required.max(data.len() * 2 + 16), 0);
                data.copy_from_slice(text.as_bytes());
                paste::encode(&mut data, bracketed, &mut buf)
            }
            Err(e) => Err(e),
        };
        match written {
            Ok(n) => {
                self.scroll_to_bottom();
                self.backend.write(&buf[..n]);
            }
            Err(e) => log::warn!("paste encode failed: {e}"),
        }
    }

    /// An empty paste, for a program that has pastes marked and only for
    /// such a one: it is how a terminal tells Claude Code that something
    /// was pasted that is no text, and Claude Code then looks at the
    /// clipboard itself, for a picture.
    pub fn paste_nothing(&mut self, _leave: Leave) {
        if !self.marks_pastes() {
            return;
        }
        self.typed_up_to = false;
        self.clear_selection();
        self.scroll_to_bottom();
        self.backend.write(EMPTY_PASTE);
    }

    /// Whether the program has asked for what is pasted to be marked as
    /// that (bracketed paste).
    ///
    /// Nothing that arrives by itself is ever sent to such a program
    /// outside those marks: what is not a paste is a key to it, and a
    /// space chooses in a menu.
    pub fn marks_pastes(&self) -> bool {
        self.mode(Mode::BRACKETED_PASTE)
    }

    /// Whether the last that was typed, pasted or composed into it, since
    /// `forget_typed`, is something that what comes next would be run
    /// together with: it did not end in a space or a new line. (After a
    /// key that types nothing it is not: that may have moved the cursor,
    /// or been for a menu.)
    pub fn typed_up_to(&self) -> bool {
        self.typed_up_to
    }

    pub fn forget_typed(&mut self) {
        self.typed_up_to = false;
    }

    fn encoder_size(&self) -> mouse::EncoderSize {
        let g = self.grid;
        let (screen_width, screen_height) = g.pixel_size();
        mouse::EncoderSize {
            screen_width,
            screen_height,
            cell_width: g.cell_w,
            cell_height: g.cell_h,
            padding_top: g.pad + g.top,
            padding_bottom: g.pad,
            padding_right: g.pad,
            padding_left: g.pad,
        }
    }

    fn encode_mouse(&mut self, input: MouseInput) {
        let size = self.encoder_size();
        self.mouse_enc
            .set_options_from_terminal(&self.term)
            .set_size(size)
            .set_any_button_pressed(self.buttons_down > 0)
            .set_track_last_cell(true);
        self.mouse_ev
            .set_action(input.action)
            .set_button(input.button)
            .set_mods(input.mods)
            .set_position(mouse::Position {
                x: input.x,
                y: input.y,
            });
        let mut out = Vec::with_capacity(16);
        match self.mouse_enc.encode_to_vec(&self.mouse_ev, &mut out) {
            Ok(()) => self.backend.write(&out),
            Err(e) => log::warn!("mouse encode failed: {e}"),
        }
    }

    // ---- selection ------------------------------------------------------

    /// The grid cell under a point in the terminal's texture.
    fn cell_at(&self, x: f32, y: f32) -> PointCoordinate {
        let g = self.grid;
        let (col, row) = g.cell_of(x, y);
        PointCoordinate {
            x: col.clamp(0.0, f32::from(g.cols - 1)) as u16,
            y: row.clamp(0.0, f32::from(g.rows - 1)) as u32,
        }
    }

    fn selection_changed(&mut self, selected: bool) {
        self.selected = selected;
        self.selected_text = None;
        self.needs_frame = true;
        self.force_full = true;
    }

    /// A press that starts a selection: one click places the anchor, two
    /// select a word, three a line.
    pub fn select_press(&mut self, x: f32, y: f32) {
        let at = self.cell_at(x, y);
        let result = (|| {
            let cell = self.term.grid_ref(Point::Viewport(at))?;
            self.press_ev
                .set_position(f64::from(x), f64::from(y))?
                .set_time(self.started.elapsed())?
                .set_repeat_interval(Duration::from_millis(500))?
                .set_repeat_distance(f64::from(self.grid.cell_w))?;
            let selection = self.press_ev.apply(&mut self.gesture, &self.term, cell)?;
            self.term.set_selection(selection.as_ref())?;
            Ok::<bool, libghostty_vt::Error>(selection.is_some())
        })();
        match result {
            Ok(selected) => self.selection_changed(selected),
            Err(e) => log::warn!("selection press failed: {e}"),
        }
    }

    /// The pointer moved with the button held.
    pub fn select_drag(&mut self, x: f32, y: f32) {
        let at = self.cell_at(x, y);
        let g = self.grid;
        let geometry = Geometry {
            columns: u32::from(g.cols),
            cell_width: g.cell_w,
            padding_left: g.pad,
            screen_height: g.pixel_size().1,
        };
        let result = (|| {
            let cell = self.term.grid_ref(Point::Viewport(at))?;
            self.drag_ev.set_position(f64::from(x), f64::from(y))?;
            let selection = self
                .drag_ev
                .apply(&mut self.gesture, &self.term, cell, geometry)?;
            if selection.is_some() {
                self.term.set_selection(selection.as_ref())?;
            }
            Ok::<bool, libghostty_vt::Error>(selection.is_some())
        })();
        match result {
            Ok(true) => self.selection_changed(true),
            // Dragged back to where it started: nothing is selected now.
            Ok(false) => self.clear_selection(),
            Err(e) => log::warn!("selection drag failed: {e}"),
        }
    }

    pub fn select_release(&mut self, x: f32, y: f32) {
        let at = self.cell_at(x, y);
        let result = (|| {
            let cell = self.term.grid_ref(Point::Viewport(at))?;
            self.release_ev
                .apply(&mut self.gesture, &self.term, Some(cell))
        })();
        if let Err(e) = result {
            log::warn!("selection release failed: {e}");
        }
        self.selected_text = self.selection_text();
    }

    pub fn clear_selection(&mut self) {
        if self.selected {
            if let Err(e) = self.term.set_selection(None) {
                log::warn!("could not clear selection: {e}");
            }
            self.gesture.reset(&self.term);
            self.selection_changed(false);
        }
    }

    /// The selected text, with wrapped lines rejoined and trailing blanks
    /// removed.
    pub fn selection_text(&self) -> Option<String> {
        if !self.selected {
            return None;
        }
        let options = selection::FormatOptions::new()
            .with_emit_format(fmt::Format::Plain)
            .with_unwrap(true)
            .with_trim(true);
        match self.term.format_selection_alloc(None, options) {
            Ok(Some(bytes)) => Some(String::from_utf8_lossy(&bytes).into_owned()),
            Ok(None) => None,
            Err(e) => {
                log::warn!("could not read selection: {e}");
                None
            }
        }
    }

    // ---- links ----------------------------------------------------------

    /// The grid cell under a point in the terminal's texture, if the point
    /// is on a cell at all (the border around the grid is not).
    fn cell_under(&self, x: f32, y: f32) -> Option<(u16, u16)> {
        let g = self.grid;
        let (col, row) = g.cell_of(x, y);
        let inside = col >= 0.0 && row >= 0.0 && col < f32::from(g.cols) && row < f32::from(g.rows);
        inside.then_some((col as u16, row as u16))
    }

    fn grid_ref(&self, x: u16, y: u16) -> Option<GridRef<'_>> {
        let at = PointCoordinate { x, y: u32::from(y) };
        self.term.grid_ref(Point::Viewport(at)).ok()
    }

    /// A row number as the link finder counts them, if it is on screen.
    fn screen_row(&self, row: usize) -> Option<u16> {
        u16::try_from(row).ok().filter(|row| *row < self.grid.rows)
    }

    /// Whether a cell carries the given hyperlink target. `buf` is room to
    /// read the cell's own into: as long as the target, and no longer.
    fn has_target(&self, x: u16, y: u16, target: &str, buf: &mut [u8]) -> bool {
        let Some(at) = self.grid_ref(x, y) else {
            return false;
        };
        at.cell()
            .and_then(|cell| cell.has_hyperlink())
            .unwrap_or(false)
            && at
                .hyperlink_uri(buf)
                .is_ok_and(|len| buf.get(..len) == Some(target.as_bytes()))
    }

    /// Whether the text in a cell cannot be seen: it is styled invisible,
    /// or in the colour of what is behind it. Such text is no part of a
    /// link, which goes only where it can be read to go.
    fn unseen(&self, at: &GridRef<'_>, cell: GridCell) -> bool {
        if !cell.has_styling().unwrap_or(false) {
            return false;
        }
        at.style().is_ok_and(|style| {
            let same = match (style.fg_color, style.bg_color) {
                (StyleColor::None, _) => false,
                (StyleColor::Rgb(fg), StyleColor::None) => {
                    self.term.bg_color().ok().flatten() == Some(fg)
                }
                (fg, bg) => fg == bg,
            };
            style.invisible || same
        })
    }

    /// The target of the hyperlink a program put on a cell (OSC 8), if it
    /// put one there. One too long to be a link reads as none.
    fn cell_target(&self, x: u16, y: u16) -> Option<String> {
        let at = self.grid_ref(x, y)?;
        if !at.cell().and_then(|cell| cell.has_hyperlink()).ok()? {
            return None;
        }
        let mut buf = [0u8; links::MAX_TARGET];
        let len = at.hyperlink_uri(&mut buf).ok()?;
        let target = std::str::from_utf8(&buf[..len]).ok()?;
        (!target.is_empty()).then(|| target.to_owned())
    }

    /// The stretches of a row whose cells carry the given target.
    fn target_runs(&self, row: usize, target: &str) -> Option<Vec<(u16, u16)>> {
        let y = self.screen_row(row)?;
        let mut runs: Vec<(u16, u16)> = Vec::new();
        let any = self
            .grid_ref(0, y)?
            .row()
            .and_then(|row| row.has_hyperlink());
        if !any.unwrap_or(true) {
            return Some(runs);
        }
        let mut buf = vec![0u8; target.len()];
        for x in 0..self.grid.cols {
            if !self.has_target(x, y, target, &mut buf) {
                continue;
            }
            match runs.last_mut() {
                Some((_, end)) if *end == x => *end = x + 1,
                _ => runs.push((x, x + 1)),
            }
        }
        Some(runs)
    }

    /// A row of the screen as the link finder reads it.
    fn row_text(&self, row: usize) -> Option<links::Row> {
        let y = self.screen_row(row)?;
        self.row_text_at(|x| self.grid_ref(x, y))
    }

    /// Where on screen something is written: the row of each stretch of it,
    /// its first column and the one after its last. Words a space or two
    /// apart are one stretch.
    pub fn words(&self) -> Vec<(u16, u16, u16)> {
        let rows = (0..self.grid.rows).filter_map(|y| Some((y, self.row_text(usize::from(y))?)));
        rows.flat_map(|(y, row)| {
            stretches(&row.cells)
                .into_iter()
                .map(move |(from, to)| (y, from, to))
        })
        .collect()
    }

    /// A row of everything the terminal holds, counted from the top of
    /// its scrollback, read the same way.
    fn kept_row_text(&self, row: usize) -> Option<links::Row> {
        self.row_text_at(|x| self.term.grid_ref(screen_point(x, row)).ok())
    }

    /// A row as the link finder reads it, `cell` giving each of its
    /// cells.
    fn row_text_at<'a>(&'a self, cell: impl Fn(u16) -> Option<GridRef<'a>>) -> Option<links::Row> {
        let mut cells = Vec::with_capacity(usize::from(self.grid.cols));
        let mut wrapped = false;
        for x in 0..self.grid.cols {
            let at = cell(x)?;
            if x == 0 {
                wrapped = at.row().and_then(|row| row.is_wrapped()).unwrap_or(false);
            }
            let cell = at.cell().ok()?;
            cells.push(match cell.wide() {
                Ok(CellWide::SpacerTail | CellWide::SpacerHead) => links::SPACER,
                _ if !cell.has_text().unwrap_or(false) || self.unseen(&at, cell) => ' ',
                // Several characters drawn as one: not what the first of
                // them alone would say, and nothing a URL is written with.
                _ if !matches!(cell.content_tag(), Ok(CellContentTag::Codepoint)) => '\u{fffd}',
                _ => cell
                    .codepoint()
                    .ok()
                    .and_then(char::from_u32)
                    .unwrap_or(' '),
            });
        }
        Some(links::Row { cells, wrapped })
    }

    /// The hyperlink a program declared on a cell, with all of its cells.
    /// One that goes somewhere links never go is not a link.
    fn hyperlink(&self, x: u16, y: u16) -> Option<Link> {
        let target = self.cell_target(x, y).filter(|t| links::valid_target(t))?;
        let spans = links::hyperlink_spans(usize::from(y), x, |row| self.target_runs(row, &target));
        let shown: String = spans
            .iter()
            .filter_map(|span| {
                let row = self.row_text(usize::from(span.row))?;
                let cells = row
                    .cells
                    .get(usize::from(span.start)..usize::from(span.end))?;
                Some(
                    cells
                        .iter()
                        .filter(|c| **c != links::SPACER)
                        .collect::<String>(),
                )
            })
            .collect();
        // A link with nothing to read is nothing anyone means to click.
        (!shown.trim().is_empty()).then_some(Link {
            target,
            spans,
            shown,
        })
    }

    /// The link at a cell: one a program declared there, or else a URL
    /// written out in the text, or else the path of a file there is.
    #[cfg(test)]
    fn find_link(&self, x: u16, y: u16) -> Option<Link> {
        self.look_at(x, y).0
    }

    /// The same; and if there is a picture's path at the cell of which
    /// something may be missing, that: it is to be looked for (see
    /// `pictures::sought`). It is a link once its file has been found, and
    /// until then there is none there: not to a file that is called as some
    /// of it is.
    fn look_at(&self, x: u16, y: u16) -> (Option<Link>, Option<String>) {
        use crate::pictures::{Written, gaps};
        let link = self
            .hyperlink(x, y)
            .or_else(|| links::find(usize::from(y), usize::from(x), |row| self.row_text(row)));
        if link.is_some() {
            return (link, None);
        }
        match self.written(x, y) {
            Written::Marked(text) => {
                let cut_off = gaps::any(&text.path).then(|| text.path.clone());
                (self.picture_link(text), cut_off)
            }
            Written::Run(text) => (
                self.picture_link(text).or_else(|| self.file_link(x, y)),
                None,
            ),
            Written::Part => (None, None),
            Written::Nothing => (self.file_link(x, y), None),
        }
    }

    /// What is written at a cell, as far as pictures go. It is read in what
    /// the terminal has kept, not only in what is on screen: the end of a
    /// path at the top is not one by itself.
    fn written(&self, x: u16, y: u16) -> crate::pictures::Written {
        use crate::pictures::Written;
        let remote = matches!(self.backend, Backend::Remote(_));
        if !remote && self.file_bases.is_empty() {
            return Written::Nothing;
        }
        let (row, read) = self.kept_from(y);
        let above = row - usize::from(y);
        let mut found = crate::pictures::written(row, usize::from(x), read);
        if let Written::Marked(text) | Written::Run(text) = &mut found {
            text.spans.retain_mut(|span| {
                let shown = usize::from(span.row).checked_sub(above);
                span.row = shown.unwrap_or(0) as u16;
                shown.is_some_and(|row| row < usize::from(self.grid.rows))
            });
        }
        found
    }

    /// The link to the picture a path is: in a session on this Mac one there
    /// is, as with any file, and in one on another machine whatever is named
    /// as a picture, since what is there cannot be seen from here (it is
    /// asked for when it is clicked or pointed at, and no sooner).
    fn picture_link(&self, text: links::PathText) -> Option<Link> {
        let path = if matches!(self.backend, Backend::Remote(_)) {
            text.path
        } else if crate::pictures::gaps::any(&text.path) {
            let sought = self.sought.borrow();
            sought.known(&text.path)??.to_str()?.to_owned()
        } else {
            // (A file: a folder named as a picture is shown in the
            // Finder like any other, by the link a path is.)
            let (found, file) = self.on_disk(&text.path)?;
            file.then(|| found.to_str().map(str::to_owned))??
        };
        Some(Link {
            target: crate::pictures::to_target_at(&path, text.line),
            spans: text.spans,
            shown: text.shown,
        })
    }

    /// The paths of the pictures written near the pointer, in what is on
    /// screen and in what has scrolled off it: those there are to step
    /// to from the one under the pointer. As written, for a session on
    /// another machine; for one on this Mac, where each was found (none
    /// that was not, and each file once, however many ways it is
    /// written). `clicked` is the path of the one under the pointer, as
    /// its link has it: that picture is there by that path.
    pub fn pictures_near_pointer(&self, clicked: &str) -> Vec<String> {
        let Some((_, y)) = self.pointer_cell else {
            return Vec::new();
        };
        let (top, _) = viewport(&self.term);
        let row = top + usize::from(y);
        let near = crate::pictures::near(row, crate::pictures::NEAR_ROWS, |row| {
            self.kept_row_text(row)
        });
        if matches!(self.backend, Backend::Remote(_)) {
            return near;
        }
        let home = crate::dirs::home();
        let found = near.iter().filter_map(|path| {
            if crate::pictures::gaps::any(path) {
                // (One that has not been looked for is, when it is stepped
                // to: see `workspace::viewer`.)
                let sought = self.sought.borrow();
                let known = sought.known(path);
                return known.map_or_else(|| Some(PathBuf::from(path)), |found| found.cloned());
            }
            links::path_candidates(path, home.as_deref(), &self.file_bases)
                .into_iter()
                .find(|path| path.is_file())
        });
        crate::pictures::each_once(found, clicked)
    }

    /// The last so many rows of what the terminal holds, down to the
    /// lowest on screen, as text: rows it wrapped are the one line they
    /// are. For the names in it (see `dictation::names`).
    pub fn text_near_end(&self, rows: usize) -> String {
        let (top, shown) = viewport(&self.term);
        let end = top + shown;
        let mut text = String::new();
        for row in end.saturating_sub(rows)..end {
            let Some(row) = self.kept_row_text(row) else {
                continue;
            };
            let mut line: String = row.cells.iter().filter(|c| **c != links::SPACER).collect();
            if !row.wrapped {
                line.truncate(line.trim_end().len());
                line.push('\n');
            }
            text.push_str(&line);
        }
        text
    }

    /// What the screen shows at its end, if it is Claude Code's (whatever
    /// part of the past is scrolled to).
    pub fn shown(&self) -> Shown {
        let Ok(bar) = self.term.scrollbar() else {
            return Shown::Neither;
        };
        if self.mode(Mode::SYNC_OUTPUT) {
            return Shown::Drawing;
        }
        shown_in(&self.rows_at_end(bar.total as usize, bar.len as usize))
    }

    fn end_rows(&self) -> Vec<String> {
        let bar = self.term.scrollbar();
        bar.map_or(Vec::new(), |bar| {
            self.rows_at_end(bar.total as usize, bar.len as usize)
        })
    }

    fn rows_at_end(&self, end: usize, shown: usize) -> Vec<String> {
        let rows = (end.saturating_sub(shown)..end).filter_map(|row| self.kept_row_text(row));
        rows.map(|row| row.cells.iter().collect()).collect()
    }

    /// The cell some text begins at, where it is written on screen: its
    /// column and row. Rows the terminal wrapped are read as the one line
    /// they are. For the offscreen steps that point at something by what
    /// it says.
    pub fn text_cell(&self, text: &str) -> Option<(u16, u16)> {
        let wanted: Vec<char> = text.chars().collect();
        if wanted.is_empty() {
            return None;
        }
        // Every character on screen with its cell; a line break where a
        // row ends that was not wrapped.
        let mut shown: Vec<(char, u16, u16)> = Vec::new();
        for y in 0..self.grid.rows {
            let row = self.row_text(usize::from(y))?;
            let cells = row.cells.iter().enumerate();
            shown.extend(
                cells
                    .filter(|(_, c)| **c != links::SPACER)
                    .map(|(x, c)| (*c, x as u16, y)),
            );
            if !row.wrapped {
                shown.push(('\n', 0, y));
            }
        }
        let at = shown
            .windows(wanted.len())
            .position(|window| window.iter().map(|(c, _, _)| c).eq(wanted.iter()))?;
        let (_, x, y) = shown[at];
        Some((x, y))
    }

    /// Fetch a picture from the machine the session is on. One on this
    /// Mac has no machine to ask: it is told so, and its files are read
    /// where they are.
    pub fn fetch_picture(&self, ask: crate::remote::fetch::Ask) {
        match &self.backend {
            Backend::Remote(link) => link.picture(ask),
            Backend::Local(_) => ask.reply.end(crate::remote::fetch::News::Not(
                crate::pictures::Refusal::Offline,
            )),
        }
    }

    /// Say which folders a path written in this terminal may be in; none,
    /// for a terminal whose files are not on this Mac.
    pub fn set_file_bases(&mut self, bases: Vec<PathBuf>) {
        if bases != self.file_bases {
            self.file_bases = bases;
            self.file_seen.borrow_mut().clear();
            self.sought.get_mut().forget();
        }
    }

    /// What there is on this Mac for a path written in the terminal, if
    /// there is anything, and whether it is a file. (Remembered for a
    /// moment: see `file_seen`.)
    fn on_disk(&self, written: &str) -> Option<(PathBuf, bool)> {
        let mut seen = self.file_seen.borrow_mut();
        seen.retain(|(_, at, _)| at.elapsed() < FILE_SEEN_FOR);
        if let Some((_, _, found)) = seen.iter().find(|(path, _, _)| path == written) {
            return found.clone();
        }
        let home = crate::dirs::home();
        let found = links::path_candidates(written, home.as_deref(), &self.file_bases)
            .into_iter()
            .find(|path| path.exists())
            .map(|path| {
                let file = path.is_file();
                (path, file)
            });
        // (A few, not one: the words at one cell are looked for as a
        // picture's path and as a file's, and are not always the same
        // words to both.)
        if seen.len() >= FILE_SEEN_MOST {
            seen.remove(0);
        }
        seen.push((written.to_owned(), Instant::now(), found.clone()));
        found
    }

    /// Look for the file of the path the pointer is on, if something may be
    /// missing of it and the pointer has rested there. Returns when to come
    /// again for that, if at any time.
    pub fn seek(&mut self, now: Instant) -> Option<Instant> {
        let waker = self.waker.as_ref()?;
        let sought = self.sought.get_mut();
        if !sought.is_wanted() {
            return None;
        }
        let bases = self.file_bases.clone();
        let find: crate::pictures::sought::Find = Arc::new(move |path, wanted| {
            let home = crate::dirs::home();
            crate::pictures::gaps::find(path, home.as_deref(), &bases, wanted).ok()
        });
        sought.seek(now, &find, waker)
    }

    /// The button is going down on that path: it is looked for at once, and
    /// for a moment waited for, as the press is on a link if it is one.
    pub fn seek_at_press(&mut self) {
        const MOMENT: Duration = Duration::from_millis(40);
        // (The whole window waits for it.)
        const { assert!(MOMENT.as_millis() <= 50) };
        let until = Instant::now() + MOMENT;
        self.sought.get_mut().press(Instant::now());
        self.seek(Instant::now());
        while self.sought.get_mut().is_wanted() && self.sought.get_mut().wait(until) {
            self.refresh_link(false);
            self.seek(Instant::now());
        }
    }

    /// Whether the pointer is on such a path, and nothing is known of it yet.
    pub fn is_seeking(&self) -> bool {
        self.waker.is_some() && self.sought.borrow().is_wanted()
    }

    /// Since when the pointer has rested on the path it is on, for one that
    /// had to be looked for.
    pub fn pointed_since(&self) -> Option<Instant> {
        self.sought.borrow().rested()
    }

    /// The file a path written at a cell names, if the words there are the
    /// path of something that exists.
    fn file_link(&self, x: u16, y: u16) -> Option<Link> {
        if self.file_bases.is_empty() {
            return None;
        }
        let text = links::find_path(usize::from(y), usize::from(x), |row| self.row_text(row))?;
        let (path, _) = self.on_disk(&text.path)?;
        let target = links::FileTarget {
            path,
            line: text.line,
            column: text.column,
        }
        .to_target()?;
        Some(Link {
            target,
            spans: text.spans,
            shown: text.shown,
        })
    }

    /// The path of a file that a program declared where the pointer is, whatever
    /// words are there.
    pub fn declared_path(&self) -> Option<String> {
        let (x, y) = self.pointer_cell?;
        links::declared_path(&self.cell_target(x, y)?)
    }

    /// What is written where the pointer is that can be copied though it is no link:
    /// the path of a file on another machine, say, or of none. As it is written; but
    /// where there is such a file on this Mac, its whole path.
    pub fn written_there(&self) -> Option<links::Copying> {
        use crate::pictures::Written;
        let (x, y) = self.pointer_cell?;
        let (row, read) = self.kept_from(y);
        match crate::pictures::written(row, usize::from(x), read) {
            Written::Part => return Some(links::Copying::CutOff),
            Written::Marked(text) => {
                return links::copied(&crate::pictures::to_target(&text.path));
            }
            Written::Run(_) | Written::Nothing => {}
        }
        let (row, read) = self.kept_from(y);
        let links::Copying::Text(text) = links::find_written(row, usize::from(x), read)? else {
            return Some(links::Copying::CutOff);
        };
        let here = (!self.file_bases.is_empty())
            .then(|| self.on_disk(&text))
            .flatten();
        let whole = here.and_then(|(path, _)| links::tidy(&path));
        Some(links::Copying::Text(whole.unwrap_or(text)))
    }

    /// The rows the terminal has kept, from some way above the screen on, and which
    /// of those a row of the screen is.
    fn kept_from(&self, y: u16) -> (usize, impl Fn(usize) -> Option<links::Row>) {
        let (top, _) = viewport(&self.term);
        let above = top.min(crate::pictures::ROWS_BACK);
        let read = move |row: usize| self.kept_row_text(top - above + row);
        (above + usize::from(y), read)
    }

    /// Look again for the link under the pointer. Returns whether it is
    /// another than before, in which case the terminal is redrawn.
    /// `came`: the pointer has moved, and it is not the text that has.
    fn refresh_link(&mut self, came: bool) -> bool {
        let (link, cut_off) = (self.pointer_cell).map_or((None, None), |(x, y)| self.look_at(x, y));
        self.sought
            .get_mut()
            .point(cut_off.as_deref(), came, Instant::now());
        if link == self.pointer_link {
            return false;
        }
        self.pointer_link = link;
        self.needs_frame = true;
        self.force_full = true;
        true
    }

    /// Say where the pointer is, in the terminal's texture, or that it is
    /// nowhere a link could be clicked. The link under it is looked for
    /// when it reaches another cell (or anyway, if `fresh`). Returns
    /// whether the link under it changed.
    pub fn point_at(&mut self, at: Option<(f32, f32)>, fresh: bool) -> bool {
        let cell = at.and_then(|(x, y)| self.cell_under(x, y));
        if cell == self.pointer_cell && !(fresh && cell.is_some()) {
            return false;
        }
        let came = cell != self.pointer_cell;
        self.pointer_cell = cell;
        self.refresh_link(came)
    }

    /// The link under the pointer.
    pub fn pointer_link(&self) -> Option<&Link> {
        self.pointer_link.as_ref()
    }

    /// Whether the running program asked for mouse events.
    pub fn wants_mouse(&self) -> bool {
        self.term.is_mouse_tracking().unwrap_or(false)
    }

    /// Forward a mouse event. Returns false if the program is not tracking
    /// the mouse, in which case the event is ours to interpret; and so it
    /// is with no leave to send the program anything.
    pub fn mouse(&mut self, input: MouseInput, leave: Option<Leave>) -> bool {
        // A release always ends a press, even if the program stopped
        // tracking the mouse in between, or is no longer to be told.
        if input.action == MouseAction::Release {
            self.buttons_down = self.buttons_down.saturating_sub(1);
        }
        if !self.wants_mouse() || leave.is_none() {
            return false;
        }
        if input.action == MouseAction::Press {
            self.buttons_down = self.buttons_down.saturating_add(1);
        }
        self.encode_mouse(input);
        true
    }

    /// Scroll sideways by whole steps; positive is towards the right. Only a
    /// program that follows the mouse can be: it is told of the wheel's two
    /// buttons for that. (Shift is not said to be held: held with a wheel it
    /// is what makes the wheel go sideways.)
    pub fn scroll_aside(&mut self, steps: i32, x: f32, y: f32, mods: Mods, leave: Option<Leave>) {
        if leave.is_none() || !self.wants_mouse() {
            return;
        }
        let button = if steps < 0 {
            MouseButton::Six
        } else {
            MouseButton::Seven
        };
        for _ in 0..steps.unsigned_abs().min(20) {
            self.encode_mouse(MouseInput {
                action: MouseAction::Press,
                button: Some(button),
                mods: mods - Mods::SHIFT,
                x,
                y,
            });
        }
    }

    /// Scroll by whole lines; positive is towards the bottom. A program
    /// that follows the mouse, or fills the screen, does the scrolling
    /// itself and is told of the wheel. With no leave to send it anything
    /// it is told nothing, and only what the terminal itself keeps of the
    /// past is scrolled.
    pub fn scroll(&mut self, lines: i32, x: f32, y: f32, mods: Mods, leave: Option<Leave>) {
        if lines == 0 {
            return;
        }
        if leave.is_none() {
            self.term
                .scroll_viewport(ScrollViewport::Delta(lines as isize));
            self.needs_frame = true;
        } else if self.wants_mouse() {
            let button = if lines < 0 {
                MouseButton::Four
            } else {
                MouseButton::Five
            };
            for _ in 0..lines.unsigned_abs().min(20) {
                self.encode_mouse(MouseInput {
                    action: MouseAction::Press,
                    button: Some(button),
                    mods,
                    x,
                    y,
                });
            }
        } else if self
            .term
            .active_screen()
            .is_ok_and(|s| s == Screen::Alternate)
            && self.mode(Mode::ALT_SCROLL)
        {
            // Full-screen programs without mouse support get arrow keys.
            let seq: &[u8] = match (lines < 0, self.mode(Mode::DECCKM)) {
                (true, false) => b"\x1b[A",
                (true, true) => b"\x1bOA",
                (false, false) => b"\x1b[B",
                (false, true) => b"\x1bOB",
            };
            for _ in 0..lines.unsigned_abs().min(20) {
                self.backend.write(seq);
            }
        } else {
            self.term
                .scroll_viewport(ScrollViewport::Delta(lines as isize));
            self.needs_frame = true;
        }
    }
}

/// The stretches of a row that something is written in, those no more than
/// two cells apart as one: the first column of each, and the one after its
/// last.
fn stretches(cells: &[char]) -> Vec<(u16, u16)> {
    let mut found: Vec<(u16, u16)> = Vec::new();
    for (x, _) in cells.iter().enumerate().filter(|(_, c)| **c != ' ') {
        let x = x as u16;
        match found.last_mut() {
            Some((_, to)) if x <= *to + 2 => *to = x + 1,
            _ => found.push((x, x + 1)),
        }
    }
    found
}

// ---- find ---------------------------------------------------------------

fn screen_point(x: u16, row: usize) -> Point {
    Point::Screen(PointCoordinate { x, y: row as u32 })
}

/// The row at the top of what is on screen, counted from the top of
/// scrollback, and how many rows are on screen.
fn viewport(term: &Terminal<'_, '_>) -> (usize, usize) {
    term.scrollbar()
        .map_or((0, 0), |bar| (bar.offset as usize, bar.len as usize))
}

fn wrapped_at(term: &Terminal<'_, '_>, row: usize) -> bool {
    term.grid_ref(screen_point(0, row))
        .and_then(|at| at.row())
        .and_then(|row| row.is_wrapped())
        .unwrap_or(false)
}

/// Whether a cell holds nothing at all: no text, and no part of a wide
/// character either.
fn blank_at(term: &Terminal<'_, '_>, x: u16, row: usize) -> bool {
    term.grid_ref(screen_point(x, row))
        .and_then(|at| at.cell())
        .is_ok_and(|cell| {
            !cell.has_text().unwrap_or(false)
                && !matches!(
                    cell.wide(),
                    Ok(CellWide::SpacerTail | CellWide::SpacerHead | CellWide::Wide)
                )
        })
}

/// A row of the screen that is up (counted from the top of its
/// scrollback) as the highlighter reads it, cell by cell. None if there is
/// no such row.
fn read_row(term: &Terminal<'_, '_>, cols: u16, row: usize) -> Option<ViewRow> {
    let mut view = ViewRow::default();
    let mut buf = ['\0'; 16];
    for x in 0..cols {
        let at = term.grid_ref(screen_point(x, row)).ok()?;
        if x == 0 {
            view.wrapped = at.row().and_then(|row| row.is_wrapped()).unwrap_or(false);
        }
        let cell = at.cell().ok()?;
        let width = match cell.wide() {
            Ok(CellWide::SpacerTail | CellWide::SpacerHead) => continue,
            Ok(CellWide::Wide) => 2,
            _ => 1,
        };
        if !cell.has_text().unwrap_or(false) {
            view.push(' ', x, 1);
            continue;
        }
        match at.graphemes(&mut buf) {
            Ok(len) => buf[..len].iter().for_each(|c| view.push(*c, x, width)),
            // More characters in one cell than there was room for.
            Err(libghostty_vt::Error::OutOfSpace { required }) => {
                let mut more = vec!['\0'; required];
                let len = at.graphemes(&mut more).unwrap_or(0);
                more[..len].iter().for_each(|c| view.push(*c, x, width));
            }
            Err(_) => view.push('\u{fffd}', x, width),
        }
    }
    Some(view)
}

/// Everything the screen that is up holds, scrollback and all, read in
/// one go: reading it cell by cell would take a quarter of a second.
#[derive(Default)]
struct Pages {
    /// The text of every row, a line break after each but the last, ASCII
    /// letters lowered for searching.
    text: String,
    /// Where each row's text is in it. (The terminal leaves blank rows at
    /// the end out: there may be fewer of these than rows.)
    lines: Vec<std::ops::Range<usize>>,
    /// Whether each row is wrapped onto the next.
    wrapped: Vec<bool>,
}

impl Pages {
    fn read(term: &Terminal<'_, '_>, cols: u16) -> Self {
        let total = term.total_rows().unwrap_or(0);
        if total == 0 || cols == 0 {
            return Self::default();
        }
        let ends = term
            .grid_ref(screen_point(0, 0))
            .and_then(|first| Ok((first, term.grid_ref(screen_point(cols - 1, total - 1))?)));
        let bytes = ends.and_then(|(first, last)| {
            let all = Selection::new(first, last, false);
            let options = selection::FormatOptions::new()
                .with_emit_format(fmt::Format::Plain)
                .with_unwrap(false)
                .with_trim(false)
                .with_selection(&all);
            let bytes = term.format_selection_alloc(None, options)?;
            Ok(bytes.map(|bytes| String::from_utf8_lossy(&bytes).into_owned()))
        });
        let mut text = match bytes {
            Ok(text) => text.unwrap_or_default(),
            Err(e) => {
                log::warn!("could not read the terminal's text: {e}");
                String::new()
            }
        };
        search::fold(&mut text);
        let mut lines = Vec::new();
        let mut start = 0;
        for (at, byte) in text.bytes().enumerate() {
            if byte == b'\n' {
                lines.push(start..at);
                start = at + 1;
            }
        }
        lines.push(start..text.len());
        lines.resize(total, 0..0);
        let wrapped: Vec<bool> = (0..total).map(|row| wrapped_at(term, row)).collect();
        // The terminal leaves the blank cells at the end of a row out,
        // and in a row that is wrapped onto the next they count: they lie
        // between its text and the next row's. (A row is wrapped when it
        // was written to the end, as a rule; this is one whose end was
        // rubbed out afterwards, or a window that got narrower.) Such a
        // row is read cell by cell, as the highlighter reads it.
        for row in (0..total).filter(|row| wrapped[*row]) {
            if blank_at(term, cols - 1, row)
                && let Some(view) = read_row(term, cols, row)
            {
                let start = text.len();
                text.push_str(&view.text);
                search::fold(&mut text[start..]);
                lines[row] = start..text.len();
            }
        }
        Self {
            text,
            lines,
            wrapped,
        }
    }

    fn rows(&self) -> impl Iterator<Item = (&str, bool)> {
        self.wrapped.iter().enumerate().map(|(row, wrapped)| {
            let text = self
                .lines
                .get(row)
                .map_or("", |line| &self.text[line.clone()]);
            (text.trim_end_matches('\r'), *wrapped)
        })
    }
}

/// What is being looked for in a terminal, and what was found.
///
/// There are two parts to it. Every match in everything the terminal
/// holds, for the count and for going from one to the next, comes from
/// the terminal's whole text, read again when it has changed (and then no
/// oftener than [`SEARCH_SETTLE`]). The highlights come from the cells on
/// screen, read with each frame, so they are never a frame behind.
struct Search {
    needle: Needle,
    pages: Pages,
    /// What the text was read from: the session's content as it then
    /// was, on this screen, at this time.
    stamp: u64,
    screen: Screen,
    read_at: Instant,
    /// Every match, oldest first; at most the newest [`search::MAX_MATCHES`]
    /// of them, and whether there were more.
    matches: Vec<Match>,
    more: bool,
    /// The one Enter last went to, and the cell it starts in: the
    /// terminal keeps that up to date as text scrolls, is reflowed, or
    /// falls out of scrollback.
    current: Option<usize>,
    anchor: Option<TrackedGridRef>,
    /// The highlights on screen: the cells to draw over each row that has
    /// any, whether they are still to be handed over for drawing, and the
    /// stretches they make, the current match's marked.
    marks: Vec<(u16, Vec<Cell>)>,
    marks_dirty: bool,
    shown: Vec<(Span, bool)>,
}

impl Search {
    fn new(needle: Needle, now: Instant) -> Self {
        Self {
            needle,
            pages: Pages::default(),
            stamp: 0,
            screen: Screen::Primary,
            read_at: now,
            matches: Vec::new(),
            more: false,
            current: None,
            anchor: None,
            marks: Vec::new(),
            marks_dirty: true,
            shown: Vec::new(),
        }
    }

    /// Whether the text it has is not the text the terminal now holds.
    fn stale(&self, term: &Terminal<'_, '_>, stamp: u64) -> bool {
        self.stamp != stamp || term.active_screen().is_ok_and(|up| up != self.screen)
    }

    /// Find the matches again, in text read again if `reread`, and keep
    /// the current one current.
    fn refresh(
        &mut self,
        term: &mut Terminal<'_, '_>,
        cols: u16,
        stamp: u64,
        reread: bool,
        now: Instant,
    ) {
        let screen = term.active_screen().unwrap_or(Screen::Primary);
        if screen != self.screen {
            // A full-screen program came or went: this is other text
            // altogether, and the search starts again in it.
            self.screen = screen;
            self.forget_current();
        }
        if reread {
            self.pages = Pages::read(term, cols);
            self.stamp = stamp;
            self.read_at = now;
        }
        let was = self.was(term, cols);
        let mut matches = search::find(&self.needle, self.pages.rows());
        self.more = matches.len() > search::MAX_MATCHES;
        if self.more {
            matches.drain(..matches.len() - search::MAX_MATCHES);
        }
        self.matches = matches;
        self.current = search::replace(&self.matches, was);
        self.anchor_current(term, cols);
    }

    fn forget_current(&mut self) {
        self.current = None;
        self.anchor = None;
    }

    /// Where the current match is now, by the cell it started in: None
    /// if there was none, or that cell has gone (scrolled out of what
    /// the terminal keeps).
    fn was(&self, term: &Terminal<'_, '_>, cols: u16) -> Option<Match> {
        self.current?;
        let at = self.anchor.as_ref()?.point(PointSpace::Screen).ok()??;
        let start = read_row(term, cols, at.y as usize)?.offset_of(at.x);
        Some(Match { row: at.y, start })
    }

    /// Have the terminal keep track of the cell the current match starts
    /// in. If that cannot be done there is no current match.
    fn anchor_current(&mut self, term: &mut Terminal<'_, '_>, cols: u16) {
        let point = self
            .current
            .and_then(|current| self.matches.get(current))
            .and_then(|found| {
                let row = found.row as usize;
                let col = read_row(term, cols, row)?.col_of(found.start)?;
                Some(screen_point(col, row))
            });
        let kept = match (point, &mut self.anchor) {
            (None, _) => false,
            (Some(point), Some(anchor)) => anchor.set(term, point).is_ok(),
            (Some(point), anchor @ None) => {
                *anchor = term.track_grid_ref(point).ok();
                anchor.is_some()
            }
        };
        if !kept {
            self.forget_current();
        }
    }

    /// Go to the next older match, or the next newer one, and bring it
    /// on screen if it is not there. The first step goes to the nearest
    /// match that way from what is on screen. `covered` is the part of
    /// the screen something lies over (the find bar): that many rows at
    /// the top, from that column on. A match under it is not on screen.
    fn step(
        &mut self,
        term: &mut Terminal<'_, '_>,
        cols: u16,
        older: bool,
        covered: Option<(u16, u16)>,
    ) {
        let (top, len) = viewport(term);
        let next = match self.current {
            Some(current) if current < self.matches.len() => {
                Some(search::next_step(self.matches.len(), current, older))
            }
            _ => search::first_step(&self.matches, top as u32, (top + len) as u32, older),
        };
        let Some(next) = next else { return };
        self.current = Some(next);
        self.anchor_current(term, cols);
        let row = self.matches[next].row as usize;
        if self.current.is_none() {
            return;
        }
        let hidden = covered.is_some_and(|(rows, from)| {
            let end = self
                .anchor
                .as_ref()
                .and_then(|anchor| anchor.point(PointSpace::Screen).ok().flatten())
                .map_or(cols, |at| at.x.saturating_add(self.needle.cells()));
            row < top + usize::from(rows) && end > from
        });
        if hidden || !(top..top + len).contains(&row) {
            // A third of the way down, with what led up to it above.
            term.scroll_viewport(ScrollViewport::Row(row.saturating_sub(len / 3)));
        }
    }

    /// Work out the highlights for what is on screen now. A cell that is
    /// selected, or under the cursor, is left as it is.
    fn mark(
        &mut self,
        term: &Terminal<'_, '_>,
        grid: Grid,
        cursor: Option<(u16, u16)>,
        selected: &[Option<(u16, u16)>],
        linked: &[Span],
    ) {
        let height = usize::from(grid.rows);
        let (top, _) = viewport(term);
        let total = term.total_rows().unwrap_or(0);
        // The line the top row is part of may have started above it, and
        // matches are counted from where a line starts.
        let mut first = top;
        while first > 0 && top - first < SEARCH_ROWS_ABOVE && wrapped_at(term, first - 1) {
            first -= 1;
        }
        let mut rows: Vec<ViewRow> = (first..(top + height).min(total))
            .map_while(|row| read_row(term, grid.cols, row))
            .collect();
        // A match that starts on the bottom row may end below it.
        for _ in 0..SEARCH_ROWS_BELOW {
            if !rows.last().is_some_and(|row| row.wrapped) {
                break;
            }
            match read_row(term, grid.cols, first + rows.len()) {
                Some(row) => rows.push(row),
                None => break,
            }
        }
        let folded: Vec<String> = rows
            .iter()
            .map(|row| {
                let mut text = row.text.clone();
                search::fold(&mut text);
                text
            })
            .collect();
        let found = search::find(
            &self.needle,
            folded
                .iter()
                .zip(&rows)
                .map(|(text, row)| (text.as_str(), row.wrapped)),
        );
        // The current match is the one that starts in the cell kept track
        // of, if that cell is on the screen that is up.
        let current = self
            .current
            .and(self.anchor.as_ref())
            .filter(|_| term.active_screen().is_ok_and(|up| up == self.screen))
            .and_then(|anchor| anchor.point(PointSpace::Screen).ok().flatten());
        let mut shown = Vec::new();
        let mut marks: Vec<Vec<Cell>> = vec![Vec::new(); height];
        for found in found {
            let spans = search::spans(&rows, found, self.needle.chars());
            let is_current = spans.first().zip(current).is_some_and(|(head, at)| {
                at.x == head.start && at.y as usize == first + usize::from(head.row)
            });
            let bg = if is_current {
                search::CURRENT_BG
            } else {
                search::MATCH_BG
            };
            for span in spans {
                let view = &rows[usize::from(span.row)];
                let Some(y) = (first + usize::from(span.row))
                    .checked_sub(top)
                    .filter(|y| *y < height)
                else {
                    continue;
                };
                let y = y as u16;
                shown.push((Span { row: y, ..span }, is_current));
                let chosen = selected.get(usize::from(y)).copied().flatten();
                let mut at = view.offset_of(span.start) as usize;
                while let Some(&(x, width)) = view.cells.get(at).filter(|cell| cell.0 < span.end) {
                    // Everything the cell holds: one character as a rule.
                    let end = at
                        + view.cells[at..]
                            .iter()
                            .take_while(|cell| cell.0 == x)
                            .count();
                    let text: String = view.text.chars().skip(at).take(end - at).collect();
                    at = end;
                    let in_selection = chosen.is_some_and(|(from, to)| (from..to).contains(&x));
                    if in_selection || cursor == Some((x, y)) {
                        continue;
                    }
                    let mut chars = text.chars();
                    let text = match (chars.next(), chars.next()) {
                        (Some(' '), None) | (None, _) => CellText::None,
                        (Some(c), None) => CellText::Char(c),
                        _ => CellText::Cluster(text.as_str().into()),
                    };
                    let underline = if linked.iter().any(|link| link.contains(y, x)) {
                        UnderlineStyle::Single
                    } else {
                        UnderlineStyle::None
                    };
                    marks[usize::from(y)].push(Cell {
                        x,
                        text,
                        fg: search::MATCH_FG,
                        bg: Some(bg),
                        flags: if width == 2 { cell_flags::WIDE } else { 0 },
                        underline,
                        underline_color: search::MATCH_FG,
                    });
                }
            }
        }
        let marks: Vec<(u16, Vec<Cell>)> = marks
            .into_iter()
            .enumerate()
            .filter(|(_, cells)| !cells.is_empty())
            .map(|(y, cells)| (y as u16, cells))
            .collect();
        self.shown = shown;
        if marks != self.marks {
            self.marks = marks;
            self.marks_dirty = true;
        }
    }

    /// The current match, counted from the newest (which is 1).
    fn current_number(&self) -> Option<usize> {
        self.current.map(|current| self.matches.len() - current)
    }
}

/// What a search has found so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    /// How many matches there are, and whether there are more than that.
    pub total: usize,
    pub more: bool,
    /// The current one, the newest being 1.
    pub current: Option<usize>,
}

impl Session {
    /// Look for something in the terminal, or for something else, or
    /// (`None`) stop looking. Looking for something else starts again
    /// with no match the current one.
    pub fn search_set(&mut self, needle: Option<Needle>) {
        let now = Instant::now();
        let cols = self.grid.cols;
        match (needle, &mut self.search) {
            (None, None) => return,
            (None, search) => *search = None,
            (Some(needle), Some(search)) => {
                if search.needle == needle {
                    return;
                }
                search.needle = needle;
                search.forget_current();
                // What was lit was lit for something else. (The frame
                // that lights the new may be a while coming: a program
                // can hold the screen while it draws.)
                search.marks.clear();
                search.shown.clear();
                search.marks_dirty = true;
                let reread = search.stale(&self.term, self.content);
                search.refresh(&mut self.term, cols, self.content, reread, now);
            }
            (Some(needle), search @ None) => {
                let mut new = Search::new(needle, now);
                new.refresh(&mut self.term, cols, self.content, true, now);
                *search = Some(new);
            }
        }
        self.needs_frame = true;
    }

    /// Bring the search up to date with what the program has printed
    /// since, if it is time to. Returns when to ask again, if the text
    /// has changed and it is not yet time.
    pub fn search_tick(&mut self, now: Instant) -> Option<Instant> {
        let search = self.search.as_mut()?;
        if !search.stale(&self.term, self.content) {
            return None;
        }
        // Another screen is not waited for: nothing found is on it.
        let switched = self
            .term
            .active_screen()
            .is_ok_and(|up| up != search.screen);
        let due = search.read_at + SEARCH_SETTLE;
        if !switched && now < due {
            return Some(due);
        }
        search.refresh(&mut self.term, self.grid.cols, self.content, true, now);
        self.needs_frame = true;
        None
    }

    /// Go to the next older match, or the next newer one. `covered`: the
    /// rows at the top of the terminal, and the column from which, that
    /// something lies over.
    pub fn search_step(&mut self, older: bool, covered: Option<(u16, u16)>) {
        let Some(search) = &mut self.search else {
            return;
        };
        let cols = self.grid.cols;
        // Stepping goes by what is there now, not by what was a moment ago.
        if search.stale(&self.term, self.content) {
            search.refresh(&mut self.term, cols, self.content, true, Instant::now());
        }
        search.step(&mut self.term, cols, older, covered);
        self.needs_frame = true;
    }

    /// What the search has found, if something is being looked for.
    pub fn search_found(&self) -> Option<Found> {
        self.search.as_ref().map(|search| Found {
            total: search.matches.len(),
            more: search.more,
            current: search.current_number(),
        })
    }

    /// Whether a full-screen program has the terminal: then there is only
    /// what is on screen, and no scrollback to search.
    pub fn full_screen(&self) -> bool {
        self.term
            .active_screen()
            .is_ok_and(|up| up == Screen::Alternate)
    }

    /// The highlights to draw over the terminal, if they have changed
    /// since they were last taken: a frame of their own, every row that
    /// has any in it. They are not part of the terminal's own picture, so
    /// that the preview in the stack, which is that picture, stays clean.
    pub fn take_marks(&mut self) -> Option<Frame> {
        let search = self.search.as_mut().filter(|search| search.marks_dirty)?;
        search.marks_dirty = false;
        Some(Frame {
            rows: self.grid.rows,
            full: true,
            changed: search.marks.clone(),
            bg: self.theme.background,
            cursor: None,
            composing: None,
        })
    }

    /// Have the highlights handed over again (their picture was lost).
    pub fn invalidate_marks(&mut self) {
        if let Some(search) = &mut self.search {
            search.marks_dirty = true;
        }
    }

    /// The search, for diagnostics: what is looked for, where, how many
    /// there are, the current one (counted from the newest, and its row
    /// and column from the top of scrollback), the rows on screen, and
    /// the cells highlighted there (`row:from-to`, the current one's
    /// starred).
    pub fn search_describe(&self) -> Option<String> {
        let search = self.search.as_ref()?;
        let (top, len) = viewport(&self.term);
        let scope = if self.full_screen() {
            "screen"
        } else {
            "scrollback"
        };
        let total = format!(
            "{}{}",
            search.matches.len(),
            if search.more { "+" } else { "" }
        );
        let current = search.current_number().map_or("none".to_owned(), |number| {
            let at = search
                .anchor
                .as_ref()
                .and_then(|anchor| anchor.point(PointSpace::Screen).ok().flatten())
                .map_or("?".to_owned(), |at| format!("{}:{}", at.y, at.x));
            format!("{number}/{total} at={at}")
        });
        // The first few, and the current one's wherever they are.
        const LISTED: usize = 12;
        let shown: Vec<String> = search
            .shown
            .iter()
            .enumerate()
            .filter(|(at, (_, current))| *at < LISTED || *current)
            .map(|(_, (span, current))| {
                let star = if *current { "*" } else { "" };
                format!("{}:{}-{}{star}", span.row, span.start, span.end)
            })
            .collect();
        Some(format!(
            "query={:?} scope={scope} matches={total} current={current} viewport={top}..{} \
             shown={} [{}]",
            search.needle.text(),
            (top + len).saturating_sub(1),
            search.shown.len(),
            shown.join(","),
        ))
    }
}

#[cfg(test)]
mod picture_lines;

#[cfg(test)]
mod tests {
    use super::*;

    fn terminal(cols: u16, rows: u16) -> Terminal<'static, 'static> {
        let mut term = Terminal::new(TerminalOptions {
            cols,
            rows,
            max_scrollback: 1 << 20,
        })
        .unwrap();
        term.resize(cols, rows, 8, 16).unwrap();
        term
    }

    #[test]
    fn words_near_each_other_are_one_stretch_and_those_far_apart_are_not() {
        let row = |text: &str| stretches(&text.chars().collect::<Vec<char>>());
        assert_eq!(row(""), []);
        assert_eq!(row("      "), []);
        assert_eq!(row("one word and another"), [(0, 20)]);
        // Two spaces are between words still; three are a gap.
        assert_eq!(row("  one  two   three  "), [(2, 10), (13, 18)]);
        assert_eq!(row("a         b"), [(0, 1), (10, 11)]);
        let apart = format!("left{}right", " ".repeat(30));
        assert_eq!(row(&apart), [(0, 4), (34, 39)]);
    }

    #[test]
    fn what_a_key_types_is_known_to_end_in_a_space_or_not() {
        let key = |key: Key, text: Option<&str>| KeyInput {
            key,
            mods: Mods::empty(),
            action: KeyAction::Press,
            text: text.map(str::to_owned),
            unshifted: None,
            consumed_mods: Mods::empty(),
        };
        assert!(key_types_up_to(&key(Key::A, Some("a"))));
        assert!(key_types_up_to(&key(Key::A, Some("\u{e9}"))));
        // One that types nothing is no word: it may have been for a menu.
        for other in [Key::ArrowLeft, Key::ArrowDown, Key::Backspace, Key::Tab] {
            assert!(!key_types_up_to(&key(other, None)));
        }
        for shortcut in [Mods::CTRL, Mods::SUPER] {
            let input = KeyInput {
                mods: shortcut,
                ..key(Key::A, Some("a"))
            };
            assert!(!key_types_up_to(&input));
        }
        for control in ["\u{1b}", "\u{7f}", "\t", ""] {
            assert!(!key_types_up_to(&key(Key::A, Some(control))));
        }
        for (blank, text) in [
            (Key::Space, Some(" ")),
            (Key::Enter, Some("\r")),
            (Key::Enter, None),
            (Key::NumpadEnter, None),
        ] {
            assert!(!key_types_up_to(&key(blank, text)));
        }
    }

    #[test]
    fn a_prompt_is_typed_only_into_a_box_with_lines_over_and_under_it() {
        let of = |rows: &str| {
            let rows: Vec<String> = rows.split('|').map(str::to_owned).collect();
            box_in(&rows).map(|text| !text.is_empty())
        };
        const LINE: &str = "\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}";
        let boxed = |text: &str| format!("Hello|{LINE}|\u{276f} {text}|{LINE}|  ? for shortcuts");
        assert_eq!(of(&boxed("")), Some(false));
        assert_eq!(of(&boxed("fix it")), Some(true));
        assert_eq!(of(&boxed("|  second line")), Some(true));
        assert_eq!(of(&boxed("a|  > quoted|  b")), Some(true));
        let rows: Vec<String> = boxed("a|  b").split('|').map(str::to_owned).collect();
        assert_eq!(box_in(&rows).as_deref(), Some("a\nb"));
        // As it was drawn before, with sides.
        let sides = "\u{256d}\u{2500}\u{2500}\u{256e}|\u{2502} >    \u{2502}|\u{2570}\u{2500}\u{2500}\u{256f}";
        assert_eq!(of(sides), Some(false));
        // Another line under it, as a panel there has.
        assert_eq!(of(&format!("{}|{LINE}|  usage", boxed("x"))), Some(true));
        for not in [
            String::new(),
            "\u{276f} ".to_owned(),
            format!("{LINE}|\u{276f} "),
            format!("\u{276f} |{LINE}"),
            format!("{LINE}|Choose a theme|\u{276f} Dark|  Light"),
            format!("{LINE}|Choose a theme|\u{276f} Dark|  Light|{LINE}"),
            format!("{LINE}|{LINE}"),
            format!("{LINE}|  \u{2026} thinking|{LINE}"),
        ] {
            assert_eq!(of(&not), None, "{not}");
        }
    }

    #[test]
    fn a_list_to_choose_from_is_known_from_where_a_prompt_is_typed() {
        let of = |rows: &str| {
            let rows: Vec<String> = rows.split('|').map(str::to_owned).collect();
            shown_in(&rows)
        };
        const LINE: &str = "\u{2500}\u{2500}\u{2500}\u{2500}";
        for rows in [
            " May I?|| \u{276f} 1. Yes|   2. No|| Esc to cancel",
            " \u{276f} 1. Yes, and more|   that wraps||   2. No",
            "   1. Yes|   2. Always| \u{276f} 3. No, and say what to do||",
            "\u{2502} \u{276f} 1. [ ] One \u{2502}|\u{2502}   2. [x] Two \u{2502}",
            "> 1. Yes|  2. No",
            // (One that goes on under a line.)
            &format!("  1. One|  2. Two|{LINE}|\u{276f} 3. Say something else"),
        ] {
            assert_eq!(of(rows), Shown::Choices, "{rows:?}");
        }
        for rows in ["", "  1. Yes|  2. No"] {
            assert_eq!(of(rows), Shown::Neither, "{rows:?}");
        }
        for rows in [
            // Where a prompt is typed, under a list that is done with, and
            // with something in it.
            "\u{276f} 1. a prompt with|  2. a list in it||\u{276f} ",
            "Three things:|1. one|2. two||\u{276f} Try \"fix lint errors\"",
            "Three things:|1. one|2. two||\u{276f} 1. do the first|  ? for shortcuts",
            "\u{276f} 12 apples|  13. no",
            "\u{276f} . and a stop|  1. no",
            // With a list in it, as it is written: right under a line, or in
            // a box.
            &format!("Done.|{LINE}|\u{276f} 1. do this|  2. and that|{LINE}"),
            &format!("7. seven|{LINE}|\u{276f} 2. do this|  3. and that|{LINE}"),
            "\u{256d}\u{2500}\u{2500}\u{256e}|\u{2502} > 1. this \u{2502}|\u{2502}   2. that \u{2502}",
        ] {
            assert_eq!(of(rows), Shown::Prompt, "{rows:?}");
        }
        let mut session = quiet_session(theme::named(None));
        let mut shows = |text: &str| {
            session.term.vt_write(text.as_bytes());
            session.shown()
        };
        assert_eq!(shows(""), Shown::Neither);
        let done = "\u{276f} 1. a prompt with\r\n  2. a list in it\r\n\r\n\u{276f} ";
        assert_eq!(shows(done), Shown::Prompt);
        let asks = "\x1b[2J\x1b[HMay I?\r\n\r\n\u{276f} 1. Yes\r\n  2. No\r\n\r\nEsc to cancel";
        assert_eq!(shows(asks), Shown::Choices);
        // While it draws, what is there is neither what was nor what will be.
        assert_eq!(shows("\x1b[?2026h\x1b[2J\x1b[H\u{276f} "), Shown::Drawing);
        assert!(Shown::Drawing.may_ask() && Shown::Choices.may_ask());
        assert_eq!(shows("\x1b[?2026l"), Shown::Prompt);
        assert!(!Shown::Prompt.may_ask() && !Shown::Neither.may_ask());
        // Whatever part of the past the user looks at meanwhile.
        let last = format!("{}\u{276f} 1. Yes\r\n  2. No", "line\r\n".repeat(200));
        assert_eq!(shows(&last), Shown::Choices);
        session.term.scroll_viewport(ScrollViewport::Top);
        assert_eq!(session.shown(), Shown::Choices);
        session.term.vt_write("\x1b[2J\x1b[H\u{276f} ".as_bytes());
        assert_eq!(session.shown(), Shown::Prompt);
    }

    #[test]
    fn rows_kept_clear_above_a_terminal_come_off_its_grid_and_not_its_size() {
        let whole = Grid::fit(1000, 500, 8, 16, 6);
        assert_eq!((whole.cols, whole.rows, whole.top), (123, 30, 0));
        let size = whole.pixel_size();
        assert_eq!(size, (123 * 8 + 12, 30 * 16 + 12));
        // A row or two given up: as many fewer, in a texture just as
        // large, and the first row that much lower.
        for clear in [1u16, 2] {
            let less = whole.with_clear_rows(clear);
            assert_eq!(less.rows, 30 - clear);
            assert_eq!(less.top, u32::from(clear) * 16);
            assert_eq!(less.pixel_size(), size);
            assert_eq!(
                (less.cols, less.cell_w, less.cell_h, less.pad),
                (123, 8, 16, 6)
            );
            // A point is in the row it was in, counted from the new first.
            let y = 6.0 + 16.0 * 5.0 + 3.0;
            assert_eq!(whole.cell_of(30.0, y), (3.0, 5.0));
            assert_eq!(less.cell_of(30.0, y), (3.0, 5.0 - f32::from(clear)));
            // What is kept clear is no row of the terminal's, and nor is
            // the border.
            assert!(less.cell_of(30.0, 6.0 + 1.0).1 < 0.0);
            assert_eq!(less.cell_of(30.0, 6.0 + f32::from(clear) * 16.0).1, 0.0);
            assert!(less.cell_of(2.0, y).0 < 0.0);
            assert_eq!(less.pty_size().rows, 30 - clear);
        }
        assert_eq!(whole.with_clear_rows(0), whole);
        // However many are asked for, a row is left.
        let least = whole.with_clear_rows(500);
        assert_eq!((least.rows, least.pixel_size()), (1, size));
        let one = Grid::fit(100, 20, 8, 16, 0);
        assert_eq!(one.with_clear_rows(1), one);
    }

    fn grid(cols: u16, rows: u16) -> Grid {
        Grid {
            cols,
            rows,
            cell_w: 8,
            cell_h: 16,
            pad: 0,
            top: 0,
        }
    }

    /// A terminal that keeps what its program asks to have copied, as a
    /// session's does, and what it keeps it in.
    fn copying() -> (Terminal<'static, 'static>, Rc<Shared>) {
        let shared = Rc::new(Shared {
            replies: RefCell::new(Vec::new()),
            title_changed: StdCell::new(false),
            bell: StdCell::new(false),
            size: StdCell::new(size_report(grid(40, 4))),
            clipboard: RefCell::new(None),
            light: StdCell::new(false),
        });
        let mut term = terminal(40, 4);
        watch_clipboard(&mut term, &shared).unwrap();
        (term, shared)
    }

    /// What a program writes to have `text` copied (OSC 52), to the
    /// clipboard `to` (`c` is the system's).
    fn osc52(to: char, text: &[u8]) -> Vec<u8> {
        const DIGITS: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = format!("\x1b]52;{to};").into_bytes();
        for group in text.chunks(3) {
            let n = group
                .iter()
                .fold(0u32, |n, byte| (n << 8) | u32::from(*byte))
                << (8 * (3 - group.len()));
            for i in 0..4 {
                out.push(if i <= group.len() {
                    DIGITS[(n >> (18 - 6 * i)) as usize & 63]
                } else {
                    b'='
                });
            }
        }
        out.push(0x07);
        out
    }

    fn chunk(data: Vec<u8>, replay: bool) -> Chunk {
        Chunk { data, replay }
    }

    #[test]
    fn what_a_program_copied_before_the_app_was_there_is_not_copied_again() {
        let (mut term, shared) = copying();
        // As it happens, what a program asks to have copied is copied.
        let live = chunk(osc52('c', b"now"), false);
        assert_eq!(take_in(&mut term, &shared, &live).as_deref(), Some("now"));
        assert_eq!(
            take_in(&mut term, &shared, &chunk(b"text".to_vec(), false)),
            None
        );
        // In output replayed on joining the session again, it is what was
        // copied back then, and is left there: now, and by whatever comes
        // next.
        let replayed = chunk(osc52('c', b"hours ago"), true);
        assert_eq!(take_in(&mut term, &shared, &replayed), None);
        assert_eq!(*shared.clipboard.borrow(), None);
        assert_eq!(
            take_in(&mut term, &shared, &chunk(b"more".to_vec(), false)),
            None
        );
        // (And so are the answers to what it asked the terminal then.)
        shared.replies.borrow_mut().extend_from_slice(b"answer");
        assert_eq!(
            take_in(&mut term, &shared, &chunk(b"x".to_vec(), true)),
            None
        );
        assert!(shared.replies.borrow().is_empty());
        // What is copied once the replay is over is copied as ever.
        let live = chunk(osc52('c', "caf\u{e9} \u{1f600}".as_bytes()), false);
        assert_eq!(
            take_in(&mut term, &shared, &live).as_deref(),
            Some("caf\u{e9} \u{1f600}")
        );
        // Only the system's clipboard was ever written to this way.
        assert_eq!(
            take_in(&mut term, &shared, &chunk(osc52('p', b"primary"), false)),
            None
        );
    }

    #[test]
    fn a_program_may_copy_so_much_at_once_and_no_more() {
        let (mut term, shared) = copying();
        let most = vec![b'x'; protocol::CLIPBOARD_MAX];
        let copied = take_in(&mut term, &shared, &chunk(osc52('c', &most), false));
        assert_eq!(copied.map(|text| text.len()), Some(most.len()));
        // Too much is not cut down to what is allowed: none of it is
        // copied, and nor is nothing at all.
        let too_much = vec![b'x'; protocol::CLIPBOARD_MAX + 1];
        assert_eq!(
            take_in(&mut term, &shared, &chunk(osc52('c', &too_much), false)),
            None
        );
        assert_eq!(
            take_in(&mut term, &shared, &chunk(osc52('c', b""), false)),
            None
        );
        // What a chunk asked for before asking too much still stands.
        let mut both = osc52('c', b"kept");
        both.extend(osc52('c', &too_much));
        assert_eq!(
            take_in(&mut term, &shared, &chunk(both, false)).as_deref(),
            Some("kept")
        );
    }

    fn looking(term: &mut Terminal<'_, '_>, cols: u16, text: &str) -> Search {
        let now = Instant::now();
        let mut search = Search::new(Needle::new(text).unwrap(), now);
        search.refresh(term, cols, 1, true, now);
        search
    }

    /// The match Enter last went to: its row and column from the top of
    /// scrollback.
    fn current(search: &Search) -> Option<(u32, u16)> {
        search.current?;
        let at = search.anchor.as_ref()?.point(PointSpace::Screen).ok()??;
        Some((at.y, at.x))
    }

    fn marked(search: &mut Search, term: &Terminal<'_, '_>, cols: u16, rows: u16) -> Vec<String> {
        search.mark(term, grid(cols, rows), None, &[], &[]);
        search
            .shown
            .iter()
            .map(|(span, current)| {
                let star = if *current { "*" } else { "" };
                format!("{}:{}-{}{star}", span.row, span.start, span.end)
            })
            .collect()
    }

    #[test]
    fn the_text_read_in_one_go_is_the_text_in_the_cells() {
        let mut term = terminal(20, 6);
        term.vt_write(b"plain\r\n");
        term.vt_write("a line long enough to be wrapped onto the next row\r\n".as_bytes());
        term.vt_write("wide 日本語 and e\u{301} and 👍🏽 and 🇯🇵 here\r\n".as_bytes());
        // A wrapped row whose end was rubbed out afterwards.
        term.vt_write(b"0123456789012345678901234\x1b[A\x1b[10G\x1b[K\x1b[B\r\n");
        term.vt_write(b"\ttabbed\tover\r\n\r\n\r\nlast");
        for n in 0..40 {
            term.vt_write(format!("row {n} of the scrollback Needle\r\n").as_bytes());
        }
        let pages = Pages::read(&term, 20);
        let total = term.total_rows().unwrap();
        assert_eq!(pages.wrapped.len(), total);
        assert!(total > 40);
        assert!(agree(&term, 20) >= 3);
    }

    /// Check that every row reads the same in one go as cell by cell (a
    /// row wrapped onto the next to the last cell, any other but for the
    /// blanks at its end), and say how many rows are wrapped.
    fn agree(term: &Terminal<'_, '_>, cols: u16) -> usize {
        let pages = Pages::read(term, cols);
        assert_eq!(pages.wrapped.len(), term.total_rows().unwrap());
        let mut wrapped = 0;
        for (row, (text, wraps)) in pages.rows().enumerate() {
            let view = read_row(term, cols, row).unwrap();
            let mut cells = view.text.clone();
            search::fold(&mut cells);
            assert_eq!(wraps, view.wrapped, "row {row}");
            if wraps {
                assert_eq!(text, cells, "row {row}");
            } else {
                assert_eq!(text.trim_end(), cells.trim_end(), "row {row}");
            }
            wrapped += usize::from(wraps);
        }
        wrapped
    }

    #[test]
    fn a_wrapped_row_with_its_end_rubbed_out_is_read_as_it_is_lit() {
        let mut term = terminal(20, 6);
        // Written to the end and on, then the first row erased and
        // written shorter: it is still wrapped onto the second.
        term.vt_write(b"01234567890123456789bar tail\x1b[A\r\x1b[2Kfoo\r\n\n");
        assert_eq!(agree(&term, 20), 1);
        let mut search = looking(&mut term, 20, "foobar");
        assert!(search.matches.is_empty());
        assert!(marked(&mut search, &term, 20, 6).is_empty());
        let mut search = looking(&mut term, 20, "foo ");
        assert_eq!(search.matches, [Match { row: 0, start: 0 }]);
        assert_eq!(marked(&mut search, &term, 20, 6), ["0:0-4"]);
        // Erased in a colour, and then the window made narrower.
        let mut term = terminal(20, 30);
        term.vt_write(b"left side\x1b[44m\x1b[K\x1b[0m\r\nnext\r\n");
        term.vt_write(b"a\x1b[15Cb and more\r\n");
        for cols in [7, 12, 5, 20] {
            term.resize(cols, 30, 8, 16).unwrap();
            agree(&term, cols);
            let mut search = looking(&mut term, cols, "side ");
            let lit = marked(&mut search, &term, cols, 30);
            assert_eq!(search.matches.is_empty(), lit.is_empty(), "{cols}: {lit:?}");
        }
    }

    #[test]
    fn a_match_under_the_bar_is_brought_out_from_under_it() {
        let mut term = terminal(20, 6);
        for n in 0..30 {
            term.vt_write(format!("{n} needle\r\n").as_bytes());
        }
        // The bar lies over the top two rows from column 5 on.
        let covered = Some((2, 5));
        let mut search = looking(&mut term, 20, "needle");
        assert_eq!(viewport(&term), (25, 6));
        for _ in 0..4 {
            search.step(&mut term, 20, true, covered);
        }
        // Rows 29 down to 27 are in the open; row 26 is under the bar.
        assert_eq!(current(&search), Some((26, 3)));
        assert_eq!(viewport(&term), (24, 6));
        // One that ends before the bar begins is in the open.
        let mut search = looking(&mut term, 20, "2");
        term.scroll_viewport(ScrollViewport::Row(20));
        search.step(&mut term, 20, false, covered);
        assert_eq!(current(&search), Some((20, 0)));
        assert_eq!(viewport(&term), (20, 6));
    }

    #[test]
    fn a_match_is_found_across_a_wrap_and_lit_on_both_rows() {
        let mut term = terminal(10, 4);
        term.vt_write(b"abcdefgNEEDLE xyz\r\nneedle");
        let mut search = looking(&mut term, 10, "needle");
        assert_eq!(
            search.matches,
            [Match { row: 0, start: 7 }, Match { row: 2, start: 0 }]
        );
        assert_eq!(
            marked(&mut search, &term, 10, 4),
            ["0:7-10", "1:0-3", "2:0-6"]
        );
        // The highlights are cells of their own, in black on the colour.
        let (y, cells) = &search.marks[0];
        assert_eq!((*y, cells.len()), (0, 3));
        assert_eq!(cells[0].x, 7);
        assert_eq!(cells[0].text, CellText::Char('N'));
        assert_eq!(cells[0].bg, Some(search::MATCH_BG));
        assert_eq!(cells[0].fg, search::MATCH_FG);
    }

    #[test]
    fn a_match_that_starts_above_what_is_on_screen_is_lit_where_it_shows() {
        let mut term = terminal(10, 3);
        term.vt_write(b"abcdefgNEEDLE\r\n1\r\n2\r\n3");
        // The first row has gone into scrollback; the rest of the word is
        // at the top of what is on screen.
        let mut search = looking(&mut term, 10, "needle");
        assert_eq!(viewport(&term), (2, 3));
        term.scroll_viewport(ScrollViewport::Delta(-1));
        assert_eq!(marked(&mut search, &term, 10, 3), ["0:0-3"]);
        term.scroll_viewport(ScrollViewport::Top);
        assert_eq!(marked(&mut search, &term, 10, 3), ["0:7-10", "1:0-3"]);
    }

    #[test]
    fn wide_and_joined_characters_are_lit_by_the_cell() {
        let mut term = terminal(30, 3);
        term.vt_write("日本語 cafe\u{301} 👍🏽 ok".as_bytes());
        let mut search = looking(&mut term, 30, "本語");
        assert_eq!(marked(&mut search, &term, 30, 3), ["0:2-6"]);
        let (_, cells) = &search.marks[0];
        assert_eq!(cells.len(), 2);
        assert_eq!(cells[0].flags & cell_flags::WIDE, cell_flags::WIDE);
        assert_eq!(cells[0].text, CellText::Char('本'));
        // The accent is part of the cell its letter is in.
        let mut search = looking(&mut term, 30, "CAFE\u{301}");
        assert_eq!(marked(&mut search, &term, 30, 3), ["0:7-11"]);
        let (_, cells) = &search.marks[0];
        assert_eq!(cells[3].text, CellText::Cluster("e\u{301}".into()));
        let mut search = looking(&mut term, 30, "ok");
        assert_eq!(search.matches.len(), 1);
        let shown = marked(&mut search, &term, 30, 3);
        assert_eq!(shown.len(), 1);
        // Found by the cells in the same place as by the text read whole.
        let col = read_row(&term, 30, 0)
            .unwrap()
            .col_of(search.matches[0].start)
            .unwrap();
        assert_eq!(shown[0], format!("0:{col}-{}", col + 2));
    }

    #[test]
    fn what_is_selected_or_under_the_cursor_is_not_lit() {
        let mut term = terminal(20, 2);
        term.vt_write(b"needle needle");
        let mut search = looking(&mut term, 20, "needle");
        search.mark(&term, grid(20, 2), Some((8, 0)), &[Some((0, 3)), None], &[]);
        let (_, cells) = &search.marks[0];
        let lit: Vec<u16> = cells.iter().map(|cell| cell.x).collect();
        assert_eq!(lit, [3, 4, 5, 7, 9, 10, 11, 12]);
    }

    #[test]
    fn stepping_goes_from_the_newest_back_and_round() {
        let mut term = terminal(20, 4);
        for n in 0..30 {
            term.vt_write(format!("{n} needle\r\n").as_bytes());
        }
        let mut search = looking(&mut term, 20, "needle");
        assert_eq!(search.matches.len(), 30);
        assert_eq!(search.current_number(), None);
        // Thirty rows and an empty one: rows 27 to 30 are on screen.
        assert_eq!(viewport(&term), (27, 4));
        search.step(&mut term, 20, true, None);
        assert_eq!(search.current_number(), Some(1));
        assert_eq!(current(&search), Some((29, 3)));
        assert_eq!(viewport(&term), (27, 4));
        assert_eq!(
            marked(&mut search, &term, 20, 4),
            ["0:3-9", "1:3-9", "2:3-9*"]
        );
        for _ in 0..3 {
            search.step(&mut term, 20, true, None);
        }
        // Out of sight: brought to a third of the way down.
        assert_eq!(search.current_number(), Some(4));
        assert_eq!(current(&search), Some((26, 3)));
        assert_eq!(viewport(&term), (25, 4));
        // And newer again, round past the newest to the oldest.
        for _ in 0..4 {
            search.step(&mut term, 20, false, None);
        }
        assert_eq!(search.current_number(), Some(30));
        assert_eq!(current(&search), Some((0, 2)));
        assert_eq!(viewport(&term), (0, 4));
        search.step(&mut term, 20, true, None);
        assert_eq!(search.current_number(), Some(1));
    }

    #[test]
    fn the_first_step_goes_from_what_is_on_screen() {
        let mut term = terminal(20, 4);
        for n in 0..30 {
            term.vt_write(format!("{n} needle\r\n").as_bytes());
        }
        term.scroll_viewport(ScrollViewport::Row(10));
        let mut search = looking(&mut term, 20, "needle");
        search.step(&mut term, 20, true, None);
        // The newest of those on screen, which stays where it is.
        assert_eq!(current(&search).map(|at| at.0), Some(13));
        assert_eq!(viewport(&term), (10, 4));
        let mut search = looking(&mut term, 20, "needle");
        search.step(&mut term, 20, false, None);
        assert_eq!(current(&search).map(|at| at.0), Some(10));
    }

    #[test]
    fn the_current_match_stays_the_same_one_as_more_is_printed() {
        let mut term = terminal(20, 4);
        for n in 0..10 {
            term.vt_write(format!("{n} needle\r\n").as_bytes());
        }
        let mut search = looking(&mut term, 20, "needle");
        search.step(&mut term, 20, true, None);
        search.step(&mut term, 20, true, None);
        assert_eq!(
            (search.current_number(), current(&search)),
            (Some(2), Some((8, 2)))
        );
        for n in 0..5 {
            term.vt_write(format!("more {n} needle\r\n").as_bytes());
        }
        search.refresh(&mut term, 20, 2, true, Instant::now());
        assert_eq!(search.matches.len(), 15);
        assert_eq!(
            (search.current_number(), current(&search)),
            (Some(7), Some((8, 2)))
        );
    }

    #[test]
    fn the_current_match_stays_the_same_one_when_the_window_is_another_width() {
        let mut term = terminal(20, 4);
        for n in 0..10 {
            term.vt_write(format!("row {n} has a needle in it\r\n").as_bytes());
        }
        let mut search = looking(&mut term, 20, "needle");
        for _ in 0..3 {
            search.step(&mut term, 20, true, None);
        }
        assert_eq!(search.current_number(), Some(3));
        let before = search.matches.len();
        term.resize(9, 4, 8, 16).unwrap();
        search.refresh(&mut term, 9, 2, true, Instant::now());
        assert_eq!(search.matches.len(), before);
        assert_eq!(search.current_number(), Some(3));
        // It is where the terminal put the cell it started in.
        let at = current(&search).unwrap();
        let found = search.matches[search.current.unwrap()];
        assert_eq!(found.row, at.0);
        assert_eq!(
            read_row(&term, 9, at.0 as usize)
                .unwrap()
                .col_of(found.start),
            Some(at.1)
        );
        term.resize(40, 4, 8, 16).unwrap();
        search.refresh(&mut term, 40, 3, true, Instant::now());
        assert_eq!(
            (search.matches.len(), search.current_number()),
            (before, Some(3))
        );
    }

    #[test]
    fn a_full_screen_program_is_searched_by_itself() {
        let mut term = terminal(20, 4);
        for n in 0..10 {
            term.vt_write(format!("{n} needle\r\n").as_bytes());
        }
        let mut search = looking(&mut term, 20, "needle");
        search.step(&mut term, 20, true, None);
        assert_eq!(search.matches.len(), 10);
        term.vt_write(b"\x1b[?1049h\x1b[2J\x1b[Hone needle here");
        assert!(search.stale(&term, 1));
        search.refresh(&mut term, 20, 2, true, Instant::now());
        assert_eq!(search.matches, [Match { row: 0, start: 4 }]);
        assert_eq!(search.current_number(), None);
        assert_eq!(marked(&mut search, &term, 20, 4), ["0:4-10"]);
        search.step(&mut term, 20, true, None);
        assert_eq!(current(&search), Some((0, 4)));
        // And when it has gone, what was there before is searched again.
        term.vt_write(b"\x1b[?1049l");
        assert!(search.stale(&term, 2));
        search.refresh(&mut term, 20, 3, true, Instant::now());
        assert_eq!(search.matches.len(), 10);
        assert_eq!(search.current_number(), None);
        assert!(
            marked(&mut search, &term, 20, 4)
                .iter()
                .all(|span| !span.ends_with('*'))
        );
    }

    #[test]
    fn when_the_text_is_cleared_away_nothing_is_current() {
        let mut term = terminal(20, 4);
        for n in 0..10 {
            term.vt_write(format!("{n} needle\r\n").as_bytes());
        }
        let mut search = looking(&mut term, 20, "needle");
        search.step(&mut term, 20, true, None);
        term.vt_write(b"\x1b[2J\x1b[3J\x1b[H");
        search.refresh(&mut term, 20, 2, true, Instant::now());
        assert!(search.matches.is_empty());
        assert_eq!(search.current_number(), None);
        assert!(marked(&mut search, &term, 20, 4).is_empty());
        assert!(search.marks.is_empty());
        // And stepping with nothing to step to does nothing.
        search.step(&mut term, 20, true, None);
        assert_eq!(search.current_number(), None);
        // What is printed after that was never gone to.
        let mut search = looking(&mut term, 20, "needle");
        search.step(&mut term, 20, true, None);
        assert_eq!(search.current_number(), None);
        term.vt_write(b"a needle\r\n");
        search.refresh(&mut term, 20, 3, true, Instant::now());
        search.step(&mut term, 20, true, None);
        assert_eq!(search.current_number(), Some(1));
        term.vt_write(b"\x1b[2J\x1b[3J\x1b[Hmore needle\r\nand a needle\r\n");
        search.refresh(&mut term, 20, 4, true, Instant::now());
        assert_eq!(search.matches.len(), 2);
        assert_eq!(search.current_number(), None);
        // Nor after the terminal was set back to how it started.
        search.step(&mut term, 20, true, None);
        term.vt_write(b"\x1bcfresh needle\r\n");
        search.refresh(&mut term, 20, 5, true, Instant::now());
        assert_eq!((search.matches.len(), search.current_number()), (1, None));
    }

    #[test]
    fn rows_that_fall_out_of_scrollback_take_their_matches_with_them() {
        let mut term = Terminal::new(TerminalOptions {
            cols: 20,
            rows: 4,
            max_scrollback: 4096,
        })
        .unwrap();
        term.resize(20, 4, 8, 16).unwrap();
        term.vt_write(b"first needle\r\n");
        let mut search = looking(&mut term, 20, "needle");
        search.step(&mut term, 20, true, None);
        assert_eq!(search.current_number(), Some(1));
        let mut stamp = 1;
        // Until the first row is gone.
        while read_row(&term, 20, 0).is_some_and(|row| row.text.starts_with("first")) {
            for n in 0..200 {
                term.vt_write(format!("filler {n}\r\n").as_bytes());
            }
            stamp += 1;
            search.refresh(&mut term, 20, stamp, true, Instant::now());
            assert!(stamp < 2000, "the scrollback never filled");
        }
        assert!(search.matches.is_empty());
        assert_eq!(search.current_number(), None);
    }

    /// What a terminal answers its program with, gathered.
    fn answers(term: &mut Terminal<'static, 'static>) -> Rc<RefCell<Vec<u8>>> {
        let said = Rc::new(RefCell::new(Vec::new()));
        let s = said.clone();
        term.on_pty_write(move |_t, data| s.borrow_mut().extend_from_slice(data))
            .unwrap();
        said
    }

    #[test]
    fn a_theme_reaches_the_terminal_and_hexcode_leaves_it_as_it_always_was() {
        let nord = theme::find("Nord").unwrap();
        let mut term = terminal(20, 4);
        let core = term.default_color_palette().unwrap();
        paint(&mut term, nord).unwrap();
        assert_eq!(
            term.default_bg_color().unwrap(),
            Some(theme::color(nord.background))
        );
        assert_eq!(
            term.default_fg_color().unwrap(),
            Some(theme::color(nord.foreground))
        );
        assert_eq!(
            term.default_cursor_color().unwrap(),
            nord.cursor.map(theme::color)
        );
        let palette = term.color_palette().unwrap();
        for i in 0..16 {
            assert_eq!(palette.0[i], theme::color(nord.palette[i]), "{i}");
        }
        // The rest of the 256 are the usual ones.
        assert_eq!(palette.0[16..], core.0[16..]);

        // A program asking for the colours hears the theme's.
        let said = answers(&mut term);
        term.vt_write(b"\x1b]11;?\x1b\\\x1b]10;?\x1b\\\x1b]4;1;?\x1b\\");
        let said = String::from_utf8(said.borrow().clone()).unwrap();
        let [r, g, b] = nord.background;
        assert!(
            said.contains(&format!(
                "11;rgb:{r:02x}{r:02x}/{g:02x}{g:02x}/{b:02x}{b:02x}"
            )),
            "{said:?}"
        );
        let [r, g, b] = nord.foreground;
        assert!(
            said.contains(&format!(
                "10;rgb:{r:02x}{r:02x}/{g:02x}{g:02x}/{b:02x}{b:02x}"
            )),
            "{said:?}"
        );
        let [r, g, b] = nord.palette[1];
        assert!(
            said.contains(&format!(
                "4;1;rgb:{r:02x}{r:02x}/{g:02x}{g:02x}/{b:02x}{b:02x}"
            )),
            "{said:?}"
        );

        // What a program set for itself stays when the theme changes.
        term.vt_write(b"\x1b]4;2;rgb:12/34/56\x1b\\");
        let hexcode = theme::named(None);
        paint(&mut term, hexcode).unwrap();
        let palette = term.color_palette().unwrap();
        assert_eq!(
            palette.0[2],
            RgbColor {
                r: 0x12,
                g: 0x34,
                b: 0x56
            }
        );
        // And HexCode is the colours there always were: Ghostty's
        // background, white, the core's own sixteen, no cursor colour.
        assert_eq!(palette.0[1], core.0[1]);
        assert_eq!(
            term.default_bg_color().unwrap(),
            Some(RgbColor {
                r: 0x28,
                g: 0x2c,
                b: 0x34
            })
        );
        assert_eq!(
            term.default_fg_color().unwrap(),
            Some(RgbColor {
                r: 0xff,
                g: 0xff,
                b: 0xff
            })
        );
        assert_eq!(term.default_cursor_color().unwrap(), None);
        assert_eq!(term.default_color_palette().unwrap().0, core.0);
    }

    #[test]
    fn colours_a_program_put_back_follow_the_next_theme_and_ones_it_set_do_not() {
        let nord = theme::find("Nord").unwrap();
        let mocha = theme::find("Catppuccin Mocha").unwrap();
        let shown = |term: &Terminal<'static, 'static>| {
            [term.bg_color(), term.fg_color(), term.cursor_color()].map(|c| c.unwrap())
        };
        let colours = |theme: &Theme| {
            [
                Some(theme::color(theme.background)),
                Some(theme::color(theme.foreground)),
                theme.cursor.map(theme::color),
            ]
        };
        // Each of the three put back on its own, under HexCode (which has
        // no cursor colour) and under a theme (which has).
        let resets: [&[u8]; 3] = [b"\x1b]111\x1b\\", b"\x1b]110\x1b\\", b"\x1b]112\x1b\\"];
        for (which, reset) in resets.iter().enumerate() {
            for first in [theme::named(None), mocha] {
                let mut term = terminal(20, 4);
                repaint(&mut term, first).unwrap();
                term.vt_write(reset);
                repaint(&mut term, nord).unwrap();
                assert_eq!(shown(&term), colours(nord), "{which} after {}", first.name);
                repaint(&mut term, mocha).unwrap();
                assert_eq!(shown(&term), colours(mocha), "{which}");
            }
        }
        // All three at once, as a program leaving does, and the
        // terminal's own colours are its own again.
        let mut term = terminal(20, 4);
        repaint(&mut term, nord).unwrap();
        term.vt_write(b"\x1b]110\x1b\\\x1b]111\x1b\\\x1b]112\x1b\\");
        repaint(&mut term, theme::named(None)).unwrap();
        assert_eq!(shown(&term), colours(theme::named(None)));
        assert_eq!(own_colours(&term), [true; 3]);

        // What a program set stays, through any number of themes; what it
        // did not set follows them.
        let mut term = terminal(20, 4);
        repaint(&mut term, nord).unwrap();
        term.vt_write(b"\x1b]11;rgb:12/34/56\x1b\\\x1b]12;rgb:65/43/21\x1b\\");
        for theme in [mocha, theme::named(None), nord] {
            repaint(&mut term, theme).unwrap();
            let [bg, fg, cursor] = shown(&term);
            assert_eq!(
                bg,
                Some(RgbColor {
                    r: 0x12,
                    g: 0x34,
                    b: 0x56
                })
            );
            assert_eq!(
                cursor,
                Some(RgbColor {
                    r: 0x65,
                    g: 0x43,
                    b: 0x21
                })
            );
            assert_eq!(fg, Some(theme::color(theme.foreground)));
        }
        // Until it puts them back.
        term.vt_write(b"\x1b]111\x1b\\\x1b]112\x1b\\");
        repaint(&mut term, mocha).unwrap();
        assert_eq!(shown(&term), colours(mocha));
    }

    /// A session whose program does nothing, for its terminal to be
    /// written to directly.
    fn quiet_session(theme: &Theme) -> Session {
        let spec = SpawnSpec {
            argv: vec!["/bin/sleep".into(), "30".into()],
            cwd: None,
            env: Vec::new(),
        };
        let grid = Grid::fit(8 * 40 + 12, 16 * 6 + 12, 8, 16, 6);
        Session::spawn(1, &spec, grid, false, theme, std::sync::Arc::new(|| {})).unwrap()
    }

    /// A folder a session works in, with `shots` in it, gone when the test is
    /// done.
    struct Works(std::path::PathBuf);

    impl Drop for Works {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    impl Works {
        /// The files in it, each three kilobytes; and a session there.
        fn on(name: &str, files: &[&str]) -> (Self, Session) {
            let name = format!("hexcode-works-{name}-{}", std::process::id());
            let dir = std::env::temp_dir().join(name);
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("shots")).unwrap();
            for file in files {
                std::fs::write(dir.join(file), [0; 3 * 1024]).unwrap();
            }
            let mut session = quiet_session(theme::named(None));
            session.set_file_bases(vec![dir.clone()]);
            (Self(dir), session)
        }

        fn picture(&self, file: &str) -> Option<String> {
            Some(crate::pictures::to_target(
                self.0.join(file).to_str().unwrap(),
            ))
        }
    }

    impl Session {
        /// Text on a screen that is empty but for it.
        fn shows(&mut self, text: &str) {
            let text = format!("\x1bc{}", text.replace('\n', "\r\n"));
            self.term.vt_write(text.as_bytes());
        }

        fn point(&mut self, x: u16, y: u16) {
            let cell = |at: u16, size: f32| f32::from(at) * size + 10.0;
            self.point_at(Some((cell(x, 8.0), cell(y, 16.0))), true);
        }

        fn pointed(&self) -> Option<String> {
            self.pointer_link().map(|link| link.target.clone())
        }

        /// The pointer has rested where it is, and what is looked for on that
        /// account has been.
        fn rests(&mut self) -> Option<String> {
            assert_eq!(
                self.seek(Instant::now() + crate::pictures::sought::REST),
                None
            );
            let began = Instant::now();
            while self.is_seeking() {
                assert!(began.elapsed() < Duration::from_secs(20), "no word of it");
                std::thread::sleep(Duration::from_millis(1));
                self.pump();
            }
            self.pointed()
        }
    }

    fn text(text: &str) -> Option<links::Copying> {
        Some(links::Copying::Text(text.to_owned()))
    }

    #[test]
    fn a_path_that_is_no_link_can_still_be_copied_as_it_is_written() {
        let (works, mut session) = Works::on("copied", &["shots/here.txt"]);
        let there = |session: &mut Session, shown: &str, x: u16| {
            session.shows(shown);
            session.point(x, 0);
            (session.pointed().is_some(), session.written_there())
        };
        let gone = "see shots/gone.txt:42, and more";
        assert_eq!(
            there(&mut session, gone, 8),
            (false, text("shots/gone.txt"))
        );
        // (On the number after it, too; and not on the words around it.)
        assert_eq!(
            there(&mut session, gone, 20),
            (false, text("shots/gone.txt"))
        );
        for x in [1, 21, 24, 40] {
            assert_eq!(there(&mut session, gone, x), (false, None), "{x}");
        }
        // One that is there is a link, but for brackets in it: its whole path.
        assert!(there(&mut session, "see shots/here.txt", 8).0);
        std::fs::create_dir_all(works.0.join("app/[id]")).unwrap();
        std::fs::write(works.0.join("app/[id]/page.tsx"), "").unwrap();
        let page = works.0.join("app/[id]/page.tsx");
        let page = text(page.to_str().unwrap());
        assert_eq!(
            there(&mut session, "./app/[id]/page.tsx", 14),
            (false, page)
        );
        // And where this Mac's folders say nothing (another Mac's terminal), none is.
        session.set_file_bases(Vec::new());
        let here = (false, text("shots/here.txt"));
        assert_eq!(there(&mut session, "see shots/here.txt", 8), here);
        // The pointer is nowhere.
        session.point_at(None, true);
        assert_eq!(session.written_there(), None);
    }

    #[test]
    fn a_path_a_program_declared_goes_before_its_words() {
        let (_works, mut session) = Works::on("declared", &["shots/here.txt"]);
        let link = "\x1b]8;;file://studio/work/a%20b.txt\x1b\\shots/here.txt\x1b]8;;\x1b\\ here";
        session.shows(link);
        session.point(5, 0);
        assert_eq!(session.declared_path().as_deref(), Some("/work/a b.txt"));
        session.point(16, 0);
        assert_eq!(session.declared_path(), None);
    }

    #[test]
    fn no_part_of_a_path_that_is_broken_over_rows_is_copied() {
        let (_works, mut session) = Works::on("copied-part", &["shots/here.png"]);
        // (Also where there are no folders to look for its file in.)
        for bases in [true, false] {
            if !bases {
                session.set_file_bases(Vec::new());
            }
            session.shows(CUT_OFF);
            for (x, y) in [(12, 0), (12, 1)] {
                session.point(x, y);
                let there = session.written_there();
                assert_eq!(there, Some(links::Copying::CutOff), "{x},{y}");
            }
        }
        // Of one whose beginning has gone up out of sight, all is copied still.
        let cols = usize::from(session.grid().cols);
        let long = format!("/work/{}after.txt", "deep/".repeat(cols / 5));
        let down = "\n".repeat(usize::from(session.grid().rows) - 1);
        session.shows(&format!("{long}{down}"));
        session.point(2, 0);
        assert_eq!(session.written_there(), text(&long));
    }

    const CUT_OFF: &str = "\u{203a} [image] shots/tag-under (3KB)\n          the-window.png\n";

    #[test]
    fn a_picture_whose_path_was_cut_off_is_a_link_once_its_file_has_been_found() {
        let (works, mut session) = Works::on("found", &["shots/tag-under-the-window.png"]);
        // (The last letter of the first row is under the size. It has gone
        // up out of sight, all but the end of it.)
        session.shows(&format!("{CUT_OFF}\n\n\n\n"));
        session.point(12, 0);
        // Not before the pointer has rested there, nor before it is known.
        assert!(session.pointed().is_none() && session.is_seeking());
        let now = Instant::now();
        assert!(session.seek(now).is_some_and(|due| due > now));
        assert!(!session.pump().pointed_out);
        assert_eq!(session.seek(now + crate::pictures::sought::REST), None);
        let began = Instant::now();
        while session.pointer_link().is_none() {
            assert!(began.elapsed() < Duration::from_secs(20), "no word of it");
            std::thread::sleep(Duration::from_millis(1));
            // (Said once, for a preview to begin with.)
            assert_eq!(session.pump().pointed_out, session.pointer_link().is_some());
        }
        assert!(!session.pump().pointed_out);
        assert!(session.pointed_since().is_some_and(|since| since <= began));
        let file = works.picture("shots/tag-under-the-window.png");
        assert_eq!(session.pointed(), file);
        // Only the row that is in sight is underlined.
        let link = session.pointer_link().unwrap().clone();
        assert_eq!(link.spans.len(), 1);
        assert_eq!((link.spans[0].row, link.spans[0].start), (0, 10));
        let path = crate::pictures::from_target(&link.target).unwrap();
        assert_eq!(session.pictures_near_pointer(path), [path]);
        // One there is no file for is none.
        session.shows(&CUT_OFF.replace("under", "over"));
        session.point(13, 1);
        assert_eq!(session.rests(), None);
    }

    #[test]
    fn a_markdown_files_path_is_a_link_to_it_in_the_app_with_the_line_after_it() {
        let files = [
            "notes.md",
            "shots/the plan.md",
            "shots/tag-under-the-window.md",
        ];
        let (works, mut session) = Works::on("texts", &files);
        std::fs::create_dir(works.0.join("folder.md")).unwrap();
        session.shows("notes.md:12 gone.md folder.md\n[file] shots/the plan.md (3KB)\n");
        session.point(3, 0);
        let link = session.pointer_link().expect("a link").clone();
        let path = crate::pictures::from_target(&link.target).expect("the app's own");
        let (path, line) = crate::pictures::placed(path);
        assert_eq!(
            (path, line),
            (works.0.join("notes.md").to_str().unwrap(), Some(12))
        );
        assert_eq!((link.shown.as_str(), link.masked()), ("notes.md:12", false));
        // It is one of those there are to step through, by its path alone.
        let near = session.pictures_near_pointer(path);
        assert_eq!(near[0], path);
        assert!(near.len() == 2 && near[1].ends_with("shots/the plan.md"));
        // The number after it is part of it; one that is not there is none; and
        // a folder is shown in the Finder.
        session.point(9, 0);
        assert_eq!(session.pointed().as_ref(), Some(&link.target));
        session.point(14, 0);
        assert_eq!(session.pointed(), None);
        session.point(23, 0);
        assert!(session.pointer_link().unwrap().file().is_some());
        // The line Claude Code writes, with a space in it; and broken over rows.
        session.point(17, 1);
        assert_eq!(session.pointed(), works.picture("shots/the plan.md"));
        session.shows("\u{203a} [file] shots/tag-under- (3KB)\n         the-window.md\n");
        session.point(12, 1);
        assert_eq!(
            session.rests(),
            works.picture("shots/tag-under-the-window.md")
        );
    }

    #[test]
    fn the_end_of_a_broken_path_is_no_link_to_a_file_that_is_called_so() {
        let ends = [
            "the-window.png",
            "the-window.pn",
            "ow.png",
            "shots/tag-under",
        ];
        let (_works, mut session) = Works::on("end", &ends);
        // The picture itself is not there; and a line of which no picture's
        // path comes, the ending being cut off as well.
        for text in [CUT_OFF, &CUT_OFF.replace("window.png", "window.pn")] {
            session.shows(text);
            for (x, y) in [(12, 1), (22, 1), (12, 0), (22, 0), (30, 0)] {
                session.point(x, y);
                assert_eq!(session.pointed(), None, "{x},{y}, at once");
                assert_eq!(session.rests(), None, "{x},{y}");
            }
        }
        // By itself, it is one.
        session.shows("see the-window.png");
        session.point(6, 0);
        assert!(
            session
                .pointed()
                .is_some_and(|link| link.ends_with("/the-window.png"))
        );
    }

    #[test]
    fn the_first_rows_there_are_have_their_links_though_one_ends_in_a_bracket() {
        let (_works, mut session) = Works::on("bracket", &["shots/make.rs", "shots/a.png"]);
        // (What is at the very top may be the rest of a broken line; but no
        // size ends in "below)".)
        for end in ["(see below)", "(12 files)", "(line 12)", "(a, b)", "below)"] {
            session.shows(&format!("shots/make.rs shows it {end}\nshots/a.png"));
            for (y, file) in [(0, "/shots/make.rs"), (1, "/shots/a.png")] {
                session.point(4, y);
                let link = session.rests();
                assert!(
                    link.as_ref().is_some_and(|link| link.ends_with(file)),
                    "{end} {y}: {link:?}"
                );
            }
        }
    }

    #[test]
    fn a_window_made_narrower_brings_no_end_of_a_path_back() {
        let whole = "shots/tag-under-the-wind-ow.png";
        let (works, mut session) = Works::on("narrow", &[whole, "ow.png", "d-ow.png"]);
        session.shows("\u{203a} [image] shots/tag-under-the-wind (3KB)\n          ow.png\n");
        let grid = |cols: u32| Grid::fit(8 * cols + 12, 16 * 6 + 12, 8, 16, 6);
        // (As it was written, narrower, narrower still, and wide again.)
        for (cols, x, y) in [(40, 11, 1), (36, 11, 2), (20, 11, 2), (60, 11, 1)] {
            session.resize(grid(cols));
            session.point_at(None, true);
            session.point(x, y);
            let text = (0..6).map(|y| {
                session
                    .row_text(y)
                    .unwrap()
                    .cells
                    .iter()
                    .collect::<String>()
            });
            let text: Vec<String> = text.collect();
            assert!(text[usize::from(y)].contains("ow.png"), "{cols}: {text:#?}");
            assert_eq!(session.rests(), works.picture(whole), "{cols}");
        }
    }

    #[test]
    fn what_was_found_in_the_folders_of_before_is_no_link_in_others() {
        let (works, mut session) = Works::on("folders", &["shots/tag-under-the-window.png"]);
        session.shows(CUT_OFF);
        session.point(12, 1);
        assert!(session.rests().is_some());
        session.set_file_bases(vec![works.0.join("shots")]);
        session.point(13, 1);
        assert_eq!(session.pointed(), None);
        assert_eq!(session.rests(), None);
        session.set_file_bases(vec![works.0.clone()]);
        session.point(12, 1);
        assert!(session.rests().is_some());
    }

    #[test]
    fn a_press_on_a_path_that_was_cut_off_does_not_wait_for_the_pointer_to_rest() {
        let (works, mut session) = Works::on("press", &["shots/tag-under-the-window.png"]);
        session.shows(CUT_OFF);
        session.point(12, 1);
        // (Within a moment, or else it goes on: the disk may be slow today.)
        let began = Instant::now();
        session.seek_at_press();
        while session.is_seeking() {
            assert!(began.elapsed() < Duration::from_secs(20), "no word of it");
            session.seek_at_press();
        }
        assert_eq!(
            session.pointed(),
            works.picture("shots/tag-under-the-window.png")
        );
        // Where the text has come under the pointer nothing is looked for,
        // but for a press.
        session.shows(&CUT_OFF.replace("under", "inder"));
        session.refresh_link(false);
        assert!(!session.is_seeking() && session.pointed().is_none());
    }

    fn cell_of(frame: &Frame, x: u16, y: u16) -> Option<&Cell> {
        frame
            .changed
            .iter()
            .find(|(row, _)| *row == y)
            .and_then(|(_, cells)| cells.iter().find(|cell| cell.x == x))
    }

    #[test]
    fn rows_already_shown_take_the_colours_a_program_sets_for_text_and_behind_it() {
        let mut session = quiet_session(theme::named(None));
        session.term.vt_write(b"plain\r\n\x1b[7mturned\x1b[0m\r\n");
        let frame = session.take_frame().unwrap().unwrap();
        assert_eq!(cell_of(&frame, 0, 0).unwrap().fg, [0xff; 3]);
        // Nothing new: nothing built again.
        let frame = session.take_frame().unwrap().unwrap();
        assert!(!frame.full && frame.changed.is_empty());

        // The program's own colour for text (OSC 10) is in every row at
        // once, not only in what it prints next.
        session.term.vt_write(b"\x1b]10;rgb:ff/40/40\x1b\\");
        let frame = session.take_frame().unwrap().unwrap();
        assert!(frame.full);
        assert_eq!(cell_of(&frame, 0, 0).unwrap().fg, [0xff, 0x40, 0x40]);
        assert_eq!(cell_of(&frame, 0, 1).unwrap().bg, Some([0xff, 0x40, 0x40]));
        // And then once only.
        assert!(!session.take_frame().unwrap().unwrap().full);

        // So is its colour behind the text (OSC 11), which turned text
        // shows in.
        session.term.vt_write(b"\x1b]11;rgb:10/20/40\x1b\\");
        let frame = session.take_frame().unwrap().unwrap();
        assert!(frame.full);
        assert_eq!(frame.bg, [0x10, 0x20, 0x40]);
        assert_eq!(cell_of(&frame, 0, 1).unwrap().fg, [0x10, 0x20, 0x40]);

        // And both put back (OSC 110 and 111).
        session.term.vt_write(b"\x1b]110\x1b\\\x1b]111\x1b\\");
        let frame = session.take_frame().unwrap().unwrap();
        assert!(frame.full);
        assert_eq!(cell_of(&frame, 0, 0).unwrap().fg, [0xff; 3]);
        assert_eq!(cell_of(&frame, 0, 1).unwrap().fg, [0x28, 0x2c, 0x34]);
        assert_eq!(cell_of(&frame, 0, 1).unwrap().bg, Some([0xff; 3]));

        // The screen turned about (CSI ?5h) has the two change places in
        // every row, and turned back (?5l) puts them back.
        session.term.vt_write(b"\x1b[?5h");
        let frame = session.take_frame().unwrap().unwrap();
        assert!(frame.full);
        assert_eq!(frame.bg, [0xff; 3]);
        assert_eq!(cell_of(&frame, 0, 0).unwrap().fg, [0x28, 0x2c, 0x34]);
        assert_eq!(cell_of(&frame, 0, 1).unwrap().fg, [0xff; 3]);
        assert_eq!(cell_of(&frame, 0, 1).unwrap().bg, Some([0x28, 0x2c, 0x34]));
        assert!(!session.take_frame().unwrap().unwrap().full);
        session.term.vt_write(b"\x1b[?5l");
        let frame = session.take_frame().unwrap().unwrap();
        assert!(frame.full);
        assert_eq!(frame.bg, [0x28, 0x2c, 0x34]);
        assert_eq!(cell_of(&frame, 0, 0).unwrap().fg, [0xff; 3]);
    }

    #[test]
    fn a_session_is_drawn_in_its_theme_and_in_another_from_the_next_frame() {
        let mut session = quiet_session(theme::named(None));
        session.term.vt_write(b"plain \x1b[31mred\x1b[0m");
        let frame = session.take_frame().unwrap().unwrap();
        assert_eq!(frame.bg, [0x28, 0x2c, 0x34]);
        assert_eq!(cell_of(&frame, 0, 0).unwrap().fg, [0xff; 3]);
        let core_red = theme::named(None).palette[1];
        assert_eq!(cell_of(&frame, 6, 0).unwrap().fg, core_red);
        let cursor = frame.cursor.unwrap();
        assert_eq!((cursor.color, cursor.text), ([0xff; 3], None));

        // Another theme: the whole picture again, in its colours.
        let nord = theme::find("Nord").unwrap();
        session.set_theme(nord);
        assert!(session.needs_frame());
        assert_eq!(session.theme().name, "Nord");
        let frame = session.take_frame().unwrap().unwrap();
        assert!(frame.full);
        assert_eq!(frame.bg, nord.background);
        assert_eq!(cell_of(&frame, 0, 0).unwrap().fg, nord.foreground);
        assert_eq!(cell_of(&frame, 6, 0).unwrap().fg, nord.palette[1]);
        let cursor = frame.cursor.unwrap();
        assert_eq!(cursor.color, nord.cursor.unwrap());
        assert_eq!(cursor.text, nord.cursor_text);
        // The same again asks for nothing, and nor do its colours under
        // another name.
        session.set_theme(nord);
        assert!(!session.needs_frame());
        let mut renamed = nord.clone();
        renamed.name = "Nord (custom)".into();
        session.set_theme(&renamed);
        assert!(!session.needs_frame());
        assert_eq!(session.theme().name, "Nord (custom)");

        // A cursor colour a program sets takes the theme's text colour
        // under it away: on another cursor it might not show.
        session.term.vt_write(b"\x1b]12;rgb:00/00/00\x1b\\");
        session.invalidate();
        let frame = session.take_frame().unwrap().unwrap();
        let cursor = frame.cursor.unwrap();
        assert_eq!((cursor.color, cursor.text), ([0; 3], None));
        session.term.vt_write(b"\x1b]112\x1b\\");
        session.invalidate();
        let cursor = session.take_frame().unwrap().unwrap().cursor.unwrap();
        assert_eq!(cursor.text, nord.cursor_text);

        // A selection is in the theme's colours for it.
        let (x, y) = (6.0 + 8.0 * 0.5, 6.0 + 8.0);
        // (To the right half of the fifth cell.)
        let end = 6.0 + 8.0 * 4.0 + 6.0;
        session.select_press(x, y);
        session.select_drag(end, y);
        session.select_release(end, y);
        assert_eq!(session.selection_text().as_deref(), Some("plain"));
        let frame = session.take_frame().unwrap().unwrap();
        let picked = cell_of(&frame, 1, 0).unwrap();
        assert_eq!(picked.bg, nord.selection);
        assert_eq!(Some(picked.fg), nord.selection_text);

        // HexCode turns a selection's colours about, as ever.
        session.set_theme(theme::named(None));
        let frame = session.take_frame().unwrap().unwrap();
        let picked = cell_of(&frame, 1, 0).unwrap();
        assert_eq!(
            (picked.bg, picked.fg),
            (Some([0xff; 3]), [0x28, 0x2c, 0x34])
        );
    }

    /// Whether a session's program was sent that, as its terminal's line
    /// gives back what it is sent, within a while.
    fn echoed(session: &Session, sent: &[u8]) -> bool {
        let until = Instant::now() + Duration::from_secs(5);
        let mut seen = Vec::new();
        while Instant::now() < until {
            while let Some(chunk) = session.backend.try_read() {
                seen.extend(chunk.data);
            }
            if seen.windows(sent.len()).any(|said| said == sent) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    #[test]
    fn a_light_theme_is_said_to_be_light_and_a_program_that_asked_is_told_when_it_turns() {
        let spec = SpawnSpec {
            argv: vec!["/bin/cat".into()],
            cwd: None,
            env: Vec::new(),
        };
        let grid = Grid::fit(8 * 40 + 12, 16 * 6 + 12, 8, 16, 6);
        let hexcode = theme::named(None);
        let mut session =
            Session::spawn(1, &spec, grid, false, hexcode, std::sync::Arc::new(|| {})).unwrap();
        let asked = |session: &mut Session| {
            session.shared.replies.borrow_mut().clear();
            session.term.vt_write(b"\x1b[?996n");
            std::mem::take(&mut *session.shared.replies.borrow_mut())
        };
        assert_eq!(asked(&mut session), b"\x1b[?997;1n");
        // A theme of one's own on paper.
        let mut all = theme::custom::colours(theme::find("Nord").unwrap());
        all[0] = Some([0xf4, 0xf1, 0xe8]);
        all[1] = Some([0x22; 3]);
        let paper = theme::custom::theme_of("Paper", &all).unwrap();
        assert!(paper.is_light() && !hexcode.is_light());
        session.set_theme(&paper);
        assert_eq!(asked(&mut session), b"\x1b[?997;2n");
        session.set_theme(hexcode);
        assert_eq!(asked(&mut session), b"\x1b[?997;1n");
        // A program that asks to be told of a change (mode 2031) is told
        // each time it turns, light and dark.
        session.term.vt_write(b"\x1b[?2031h");
        session.set_theme(&paper);
        assert!(echoed(&session, b"[?997;2n"));
        session.set_theme(hexcode);
        assert!(echoed(&session, b"[?997;1n"));
        // From one dark theme to another, nothing is said. A mark sent
        // after it ends the line `cat` gives back whole: on it are the two
        // said before, and nothing more.
        session.set_theme(theme::find("Nord").unwrap());
        session.backend.answer(b"mark\n");
        let count = |seen: &[u8], what: &[u8]| {
            seen.windows(what.len())
                .filter(|said| *said == what)
                .count()
        };
        let until = Instant::now() + Duration::from_secs(5);
        let mut seen = Vec::new();
        // (Once as the line gives it back as it is sent, once from cat.)
        while count(&seen, b"mark") < 2 && Instant::now() < until {
            while let Some(chunk) = session.backend.try_read() {
                seen.extend(chunk.data);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(count(&seen, b"mark"), 2, "{seen:?}");
        assert_eq!(count(&seen, b"?997"), 2, "{seen:?}");
    }
}
